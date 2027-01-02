//! Taffy-backed relayout of a component tree.
//!
//! [`Layout::compute`] walks each component's [`Component::layout`](super::Component::layout),
//! builds a taffy tree from the borrowed [`Node`]s, solves it,
//! collects absolute rectangles and drops the borrows. It then walks the fields
//! mutably and writes the rectangles through [`AnyComponent::place`].
//!
//! # Who writes a rectangle
//!
//! Taffy owns placement, and [`Layout::compute`] is the only writer. It writes
//! through [`AnyComponent::place`], which needs a [`Placement`] that only this
//! module can construct. Components and views read rectangles
//! ([`super::Children::rect`], [`LaidOut::get`]) and ask for a relayout instead
//! of writing: [`super::Ctx::mark_contents_dirty`],
//! [`super::Ctx::mark_layout_dirty`], `LegacyAdapter::relayout` or
//! `LegacyAdapter::resize`, or a [`super::Component::laid_out`] that returns
//! true.
//!
//! Why: a rectangle written by hand is overwritten by the next relayout, and it
//! desyncs a child from its parent, which taffy still places by style.
//!
//! How it is enforced: the field of [`Placement`] is private, and [`LaidOut`]
//! has no public way to take a chosen rectangle without one. It is not `Clone`
//! either, so a rectangle cannot be copied from one component to another.
//!
//! The legacy exception: `View::rect_mut` stays on legacy views until the new
//! top-level View type replaces the legacy trait.
//! A view that owns a [`super::LegacyAdapter`] returns the footprint, the area it
//! draws (for the frontlight window, the panel), from both `rect` and `rect_mut`.
//! It moves only through `resize`, which relayouts; a write through `rect_mut`
//! is replaced by the next layout.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use taffy::{AvailableSpace, Dimension, NodeId, Position, Size, Style, TaffyResult, TaffyTree};

use super::node::{Kind, Node};
use super::{AnyComponent, ComponentKey};
use crate::device::AppContext;
use crate::geom::{Point, Rectangle};

/// The most passes [`Layout::compute`] runs while [`AnyComponent::laid_out`]
/// keeps reporting changes. The rectangles of the last pass are kept either way.
const MAX_LAYOUT_PASSES: usize = 3;

/// How far apart, in pixels, an edge may be between a contents relayout and a
/// full one. Taffy rounds the component's rectangle, and a contents relayout starts
/// from the rounded one.
const CONTENTS_TOLERANCE: i32 = 1;

/// Which part of the tree a solve places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Extent {
    /// The whole tree, whose root fills the bounds.
    Tree,
    /// The children of one component, whose own rectangle is the bounds. The
    /// styles that its parent used to place it are ignored, because that
    /// rectangle already accounts for them.
    Contents,
}

/// Proof that the caller is the layout pass.
///
/// The field is private to this module, so no other code can build a
/// `Placement`. That is what makes [`LaidOut::set`] and
/// [`super::Children::place`] callable only from the layout. It is neither
/// `Clone` nor `Copy`, and `set` consumes it, so one token writes one
/// rectangle.
///
/// ```compile_fail
/// use cadmus_core::view::component::Placement;
///
/// let _forged = Placement { hidden: false };
/// ```
pub struct Placement {
    hidden: bool,
}

impl Placement {
    fn visible() -> Self {
        Self { hidden: false }
    }

    fn hidden() -> Self {
        Self { hidden: true }
    }
}

/// A component's rectangle, as last written by the layout pass.
///
/// Reading is free: it dereferences to [`Rectangle`], so `self.rect.width()`
/// works, and [`LaidOut::get`] returns a plain reference. Writing needs a
/// [`Placement`], which only the layout pass has, so a component cannot move
/// itself, or a sibling, by hand. To move something, change its style and ask
/// for a relayout.
///
/// Use it as the type of the `#[rect]` field of a `#[derive(Component)]` struct
/// and start it with [`LaidOut::default`]; the first layout fills it in.
///
/// ```ignore
/// #[derive(Component)]
/// struct Panel {
///     #[rect]
///     rect: LaidOut,
/// }
///
/// let panel = Panel { rect: LaidOut::default() };
/// let width = panel.rect.width();
/// ```
///
/// It is neither `Clone` nor `Copy`, so one component's rectangle cannot be
/// given to another:
///
/// ```compile_fail
/// use cadmus_core::view::component::LaidOut;
///
/// let owner = LaidOut::default();
/// let child = owner;
/// let sibling = owner;
/// ```
#[derive(Debug, Default, PartialEq, Eq)]
pub struct LaidOut {
    rect: Rectangle,
    hidden: bool,
}

impl LaidOut {
    /// The rectangle the layout last wrote.
    pub fn get(&self) -> &Rectangle {
        &self.rect
    }

    /// Whether the layout is keeping this component hidden. A component is not
    /// hidden before its first layout.
    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    /// Stores `rect` and whether the placement was for a hidden component.
    /// Only the layout pass holds the [`Placement`] this takes.
    pub fn set(&mut self, rect: Rectangle, placement: Placement) {
        let Placement { hidden } = placement;
        self.rect = rect;
        self.hidden = hidden;
    }
}

impl std::ops::Deref for LaidOut {
    type Target = Rectangle;

    fn deref(&self) -> &Rectangle {
        &self.rect
    }
}

#[cfg(test)]
impl LaidOut {
    /// A rectangle fixed for a test, bypassing the layout.
    pub(crate) fn at(rect: Rectangle) -> Self {
        Self {
            rect,
            hidden: false,
        }
    }
}

/// A [`Placement`] for tests that call `place` directly.
#[cfg(test)]
pub(crate) fn placement() -> Placement {
    Placement::visible()
}

/// A disagreement between a component's declared children and its layout.
#[derive(Debug, Clone, PartialEq, Eq)]
enum LayoutMistake {
    /// A declared child was not listed in the layout.
    Missing {
        owner: &'static str,
        child: &'static str,
    },
    /// A listed component appeared more than once.
    Duplicate {
        owner: &'static str,
        child: &'static str,
    },
    /// A listed component is not a declared child of this component.
    Foreign {
        owner: &'static str,
        child: &'static str,
    },
    /// A wrapper was declared after the content it surrounds.
    WrapperAfterContent {
        owner: &'static str,
        wrapper: &'static str,
        content: &'static str,
    },
}

impl LayoutMistake {
    fn advice(&self) -> &'static str {
        match self {
            Self::Missing { .. } => "list the child with node or hidden",
            Self::Duplicate { .. } => "list the child only once",
            Self::Foreign { .. } => "list only children declared by the owner",
            Self::WrapperAfterContent { .. } => "declare the wrapper before its content",
        }
    }
}

/// The taffy tree that places one component tree and the rectangles it solved.
pub(super) struct Layout {
    tree: TaffyTree<usize>,
    rects: HashMap<ComponentKey, Rectangle>,
}

impl Layout {
    pub(super) fn new() -> Self {
        Self {
            tree: TaffyTree::new(),
            rects: HashMap::new(),
        }
    }

    /// Solves the tree inside `bounds` and writes every component's rectangle.
    ///
    /// After each solve the `laid_out` hooks run over the visible tree, parents
    /// before children. A pass whose hooks report a change is followed by
    /// another pass, up to [`MAX_LAYOUT_PASSES`] in total.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, root, context), fields(bounds = ?bounds)))]
    pub(super) fn compute(
        &mut self,
        root: &mut dyn AnyComponent,
        bounds: Rectangle,
        context: &mut AppContext,
    ) -> TaffyResult<()> {
        self.run_passes(root, bounds, Extent::Tree, context)
    }

    /// Lays out the children of each component in `dirty` inside the rectangle that
    /// component already has, and leaves the rest of the tree alone.
    ///
    /// The whole tree is laid out instead when one of them is not in the visible
    /// tree any more. In tests and on the emulator the result is compared with a
    /// full layout, and a difference panics: some component marked only its
    /// contents dirty although its own size changed.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(bounds = ?bounds, dirty = dirty.len())))]
    pub(super) fn compute_contents(
        &mut self,
        root: &mut dyn AnyComponent,
        bounds: Rectangle,
        dirty: &[ComponentKey],
        context: &mut AppContext,
    ) -> TaffyResult<()> {
        for &key in dirty {
            let mut result = Ok(());
            let found = with_component(root, key, &mut |component| {
                let rect = *component.rect();
                result = self.run_passes(component, rect, Extent::Contents, context);
            });
            result?;
            if !found {
                return self.compute(root, bounds, context);
            }
        }
        if cfg!(any(test, feature = "emulator")) {
            self.solve_rects(root, bounds, Extent::Tree, context, true)?;
            assert_placed_like(root, &self.rects);
        }
        Ok(())
    }

    /// Solves and runs the `laid_out` hooks until they report no change, at most
    /// [`MAX_LAYOUT_PASSES`] times.
    fn run_passes(
        &mut self,
        root: &mut dyn AnyComponent,
        bounds: Rectangle,
        extent: Extent,
        context: &mut AppContext,
    ) -> TaffyResult<()> {
        let strict = cfg!(any(test, feature = "emulator", feature = "deviceless"));
        let start = Instant::now();
        for pass in 1..=MAX_LAYOUT_PASSES {
            self.solve(root, bounds, extent, context, strict)?;
            if !run_laid_out_hooks(root, context) {
                break;
            }
            if pass == MAX_LAYOUT_PASSES {
                tracing::warn!(passes = pass, "layout still changing after the last pass");
            }
        }
        tracing::debug!(elapsed = ?start.elapsed(), ?extent, "relayout");
        Ok(())
    }

    /// Solves the layout of `root` inside `bounds` and writes every rectangle back
    /// into the fields. `strict` decides whether layout mistakes panic or are
    /// logged.
    fn solve(
        &mut self,
        root: &mut dyn AnyComponent,
        bounds: Rectangle,
        extent: Extent,
        context: &mut AppContext,
        strict: bool,
    ) -> TaffyResult<()> {
        self.solve_rects(&*root, bounds, extent, context, strict)?;
        place_fields(root, &self.rects);
        Ok(())
    }

    /// Builds the taffy tree from borrowed layout nodes, solves it inside `bounds`
    /// and collects every rectangle in `self.rects`.
    fn solve_rects(
        &mut self,
        root: &dyn AnyComponent,
        bounds: Rectangle,
        extent: Extent,
        context: &mut AppContext,
        strict: bool,
    ) -> TaffyResult<()> {
        self.tree.clear();
        self.rects.clear();
        let mut components = Vec::new();
        let mut mistakes = Vec::new();
        let root_node = Builder {
            tree: &mut self.tree,
            components: &mut components,
            mistakes: &mut mistakes,
        }
        .build_component_node(root)?;

        let width = bounds.width() as f32;
        let height = bounds.height() as f32;
        let mut style = self.tree.style(root_node)?.clone();
        style.size = Size {
            width: Dimension::length(width),
            height: Dimension::length(height),
        };
        if extent == Extent::Contents {
            let unplaced: Style = Style::default();
            style.margin = unplaced.margin;
            style.inset = unplaced.inset;
            style.min_size = unplaced.min_size;
            style.max_size = unplaced.max_size;
            if matches!(style.position, Position::Absolute | Position::Fixed) {
                style.position = Position::Relative;
            }
        }
        self.tree.set_style(root_node, style)?;

        let available = Size {
            width: AvailableSpace::Definite(width),
            height: AvailableSpace::Definite(height),
        };
        self.tree.compute_layout_with_measure(
            root_node,
            available,
            |inputs, _node, index, style| {
                let target = index.copied();
                taffy::compute_leaf_layout(
                    inputs,
                    style,
                    |_, _| 0.0,
                    |known, available| {
                        target
                            .and_then(|target| components.get(target).copied())
                            .and_then(|component| component.measure(context, known, available))
                            .unwrap_or(Size::ZERO)
                    },
                )
            },
        )?;

        collect_rects(
            &self.tree,
            root_node,
            bounds.min,
            &components,
            &mut self.rects,
        )?;
        report_layout_mistakes(&mistakes, strict);
        Ok(())
    }
}

/// The borrowed components and layout mistakes collected while building one
/// taffy tree.
struct Builder<'a, 't> {
    tree: &'t mut TaffyTree<usize>,
    components: &'t mut Vec<&'a dyn AnyComponent>,
    mistakes: &'t mut Vec<LayoutMistake>,
}

impl<'a> Builder<'a, '_> {
    fn build_component_node(&mut self, component: &'a dyn AnyComponent) -> TaffyResult<NodeId> {
        let children = self.build_component_children(component)?;
        self.add_component(component, &children)
    }

    /// Creates the taffy node of `component` around nodes that are already
    /// built. The node's context is the component's index, which measuring and
    /// [`collect_rects`] use to find it again.
    fn add_component(
        &mut self,
        component: &'a dyn AnyComponent,
        children: &[NodeId],
    ) -> TaffyResult<NodeId> {
        let node = self.tree.new_with_children(component.style(), children)?;
        self.tree
            .set_node_context(node, Some(self.components.len()))?;
        self.components.push(component);
        Ok(node)
    }

    fn build_component_children(
        &mut self,
        component: &'a dyn AnyComponent,
    ) -> TaffyResult<Vec<NodeId>> {
        let layout = AnyComponent::layout(component);
        if matches!(layout.kind(), Kind::Children) {
            let mut children = Vec::new();
            let mut result = Ok(());
            component.for_each_child_ref(&mut |child: &'a dyn AnyComponent| {
                if result.is_ok() {
                    result = self
                        .build_component_node(child)
                        .map(|node| children.push(node));
                }
            });
            result?;
            return Ok(children);
        }

        let mut check = OwnerCheck::new(component);
        let mut children = Vec::new();
        self.build_node(component, &layout, &mut check, &mut children)?;
        check.finish(self.mistakes);
        Ok(children)
    }

    fn list_component(
        &mut self,
        child: &'a dyn AnyComponent,
        hidden: bool,
        check: &mut OwnerCheck,
        out: &mut Vec<NodeId>,
    ) -> TaffyResult<()> {
        if check.claim(child, self.mistakes).is_none() {
            return Ok(());
        }
        if !hidden {
            out.push(self.build_component_node(child)?);
        }
        Ok(())
    }

    /// Builds one layout node into the taffy children of its enclosing component
    /// or stack. Groups add their nodes at the same level; a wrapper adds its own
    /// layout children before the content it surrounds.
    fn build_node(
        &mut self,
        owner: &'a dyn AnyComponent,
        node: &Node<'a>,
        check: &mut OwnerCheck,
        out: &mut Vec<NodeId>,
    ) -> TaffyResult<()> {
        match node.kind() {
            Kind::Children => {
                let mut result = Ok(());
                owner.for_each_child_ref(&mut |child: &'a dyn AnyComponent| {
                    if result.is_ok() {
                        result = self.list_component(child, false, check, out);
                    }
                });
                result
            }
            Kind::Group(nodes) => {
                for child in nodes {
                    self.build_node(owner, child, check, out)?;
                }
                Ok(())
            }
            Kind::Component(component) => self.list_component(*component, false, check, out),
            Kind::Hidden(component) => self.list_component(*component, true, check, out),
            Kind::Wrap { component, content } => {
                let wrapper = *component;
                let Some(wrapper_index) = check.claim(wrapper, self.mistakes) else {
                    return self.build_node(owner, content.as_ref(), check, out);
                };
                let mark = check.claimed.len();
                let mut children = self.build_component_children(wrapper)?;
                self.build_node(owner, content.as_ref(), check, &mut children)?;
                if let Some(content_index) = check.claimed[mark..].iter().copied().min()
                    && content_index < wrapper_index
                {
                    self.mistakes.push(LayoutMistake::WrapperAfterContent {
                        owner: check.owner,
                        wrapper: wrapper.kind(),
                        content: check.declared[content_index].1,
                    });
                }
                out.push(self.add_component(wrapper, &children)?);
                Ok(())
            }
            Kind::Stack { style, children } => {
                let mut nodes = Vec::new();
                for child in children {
                    self.build_node(owner, child, check, &mut nodes)?;
                }
                out.push(self.tree.new_with_children((**style).clone(), &nodes)?);
                Ok(())
            }
            Kind::Spacer { grow } => {
                let style = Style {
                    flex_grow: *grow,
                    flex_shrink: 0.0,
                    flex_basis: Dimension::length(0.0),
                    ..Style::default()
                };
                out.push(self.tree.new_leaf(style)?);
                Ok(())
            }
        }
    }
}

/// Records the absolute rectangle of each component node, including nodes
/// nested in stacks and wrappers.
///
/// Taffy reports an in-flow node relative to its parent, but an absolutely
/// positioned one relative to the ancestor that positions it. Such a node is
/// therefore skipped under its parent and visited through that ancestor's
/// hoisted children.
fn collect_rects(
    tree: &TaffyTree<usize>,
    node: NodeId,
    origin: Point,
    components: &[&dyn AnyComponent],
    rects: &mut HashMap<ComponentKey, Rectangle>,
) -> TaffyResult<()> {
    let layout = tree.layout(node)?;
    let min = Point::new(
        origin.x + layout.location.x as i32,
        origin.y + layout.location.y as i32,
    );
    let max = Point::new(
        min.x + layout.size.width as i32,
        min.y + layout.size.height as i32,
    );
    if let Some(&index) = tree.get_node_context(node) {
        rects.insert(components[index].key(), Rectangle::new(min, max));
    }
    for child in tree.children(node)? {
        if !matches!(
            tree.style(child)?.position,
            Position::Absolute | Position::Fixed
        ) {
            collect_rects(tree, child, min, components, rects)?;
        }
    }
    for &child in tree.hoisted_children(node)? {
        collect_rects(tree, child, min, components, rects)?;
    }
    Ok(())
}

/// The declared children of one component, in field order, and the declared
/// index of each child its layout has listed.
struct OwnerCheck {
    owner: &'static str,
    declared: Vec<(ComponentKey, &'static str)>,
    order: HashMap<ComponentKey, usize>,
    listed: HashSet<ComponentKey>,
    claimed: Vec<usize>,
}

impl OwnerCheck {
    fn new(owner: &dyn AnyComponent) -> Self {
        let mut declared = Vec::new();
        owner.for_each_child_ref(&mut |child| {
            let key = child.key();
            declared.push((key, child.kind()));
        });
        let capacity = declared.len();
        let mut order = HashMap::with_capacity(capacity);
        for (index, (key, _)) in declared.iter().enumerate() {
            order.insert(*key, index);
        }
        Self {
            owner: owner.kind(),
            declared,
            order,
            listed: HashSet::with_capacity(capacity),
            claimed: Vec::with_capacity(capacity),
        }
    }

    fn claim(
        &mut self,
        component: &dyn AnyComponent,
        mistakes: &mut Vec<LayoutMistake>,
    ) -> Option<usize> {
        let key = component.key();
        let index = match self.order.get(&key) {
            Some(&index) => index,
            None => {
                mistakes.push(LayoutMistake::Foreign {
                    owner: self.owner,
                    child: component.kind(),
                });
                return None;
            }
        };
        if !self.listed.insert(key) {
            mistakes.push(LayoutMistake::Duplicate {
                owner: self.owner,
                child: component.kind(),
            });
            return None;
        }
        self.claimed.push(index);
        Some(index)
    }

    fn finish(self, mistakes: &mut Vec<LayoutMistake>) {
        for (key, kind) in self.declared {
            if !self.listed.contains(&key) {
                mistakes.push(LayoutMistake::Missing {
                    owner: self.owner,
                    child: kind,
                });
            }
        }
    }
}

/// Panics on the emulator, in tests and in deviceless integration tests, or
/// logs on a device. A missing child stays hidden after a logged mistake.
fn report_layout_mistakes(mistakes: &[LayoutMistake], strict: bool) {
    if mistakes.is_empty() {
        return;
    }
    if strict {
        let details: Vec<String> = mistakes
            .iter()
            .map(|mistake| format!("{mistake:?}: {}", mistake.advice()))
            .collect();
        panic!("layout mistakes: {}", details.join("; "));
    }
    for mistake in mistakes {
        tracing::error!(?mistake, advice = mistake.advice(), "layout mistake");
    }
}

/// Writes the rectangles after the borrowed layout nodes are gone. A component
/// without a rectangle is hidden, and every descendant has no rectangle too.
fn place_fields(component: &mut dyn AnyComponent, rects: &HashMap<ComponentKey, Rectangle>) {
    let rect = rects.get(&component.key()).copied();
    let (rect, placement) = match rect {
        Some(rect) => (rect, Placement::visible()),
        None => (Rectangle::default(), Placement::hidden()),
    };
    component.place(rect, placement);
    component.for_each_child(&mut |child| place_fields(child, rects));
}

/// Calls [`AnyComponent::laid_out`] on the visible subtree, parents before
/// children, and reports whether any of them asked for another pass. Every
/// visible hook runs even after one has asked for another pass.
fn run_laid_out_hooks(component: &mut dyn AnyComponent, context: &mut AppContext) -> bool {
    if component.is_hidden() {
        return false;
    }
    let mut changed = component.laid_out(context);
    component.for_each_child(&mut |child| changed |= run_laid_out_hooks(child, context));
    changed
}

/// Runs `f` on the visible component that `key` names and returns whether there
/// was one.
fn with_component(
    component: &mut dyn AnyComponent,
    key: ComponentKey,
    f: &mut dyn FnMut(&mut dyn AnyComponent),
) -> bool {
    if component.is_hidden() {
        return false;
    }
    if component.key() == key {
        f(component);
        return true;
    }
    let mut found = false;
    component.for_each_child(&mut |child| found = found || with_component(child, key, f));
    found
}

/// Panics when a component is not where a full layout, whose rectangles are
/// `expected`, would put it.
fn assert_placed_like(component: &dyn AnyComponent, expected: &HashMap<ComponentKey, Rectangle>) {
    let full = expected.get(&component.key());
    let placed = (!component.is_hidden()).then(|| component.rect());
    let same = match (placed, full) {
        (Some(placed), Some(full)) => [
            placed.min.x - full.min.x,
            placed.min.y - full.min.y,
            placed.max.x - full.max.x,
            placed.max.y - full.max.y,
        ]
        .iter()
        .all(|difference| difference.abs() <= CONTENTS_TOLERANCE),
        (None, None) => true,
        _ => false,
    };
    assert!(
        same,
        "a contents relayout left {} at {placed:?}, a full relayout puts it at {full:?}; \
         call mark_layout_dirty when the component's own size can change",
        component.kind(),
    );
    component.for_each_child_ref(&mut |child| assert_placed_like(child, expected));
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use taffy::{FlexDirection, LengthPercentageAuto, Rect};

    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::view::component::{Children, Component, Stack, node};

    #[derive(Component)]
    struct Leaf {
        #[rect]
        rect: LaidOut,
        height: f32,
    }

    impl Component for Leaf {
        type Output = Infallible;

        fn style(&self) -> Style {
            Style {
                size: Size {
                    width: Dimension::length(100.0),
                    height: Dimension::length(self.height),
                },
                ..Style::default()
            }
        }
    }

    /// A root whose hook grows its child to 200 high on the first call and
    /// reports a change for the first `changes` calls.
    #[derive(Component)]
    struct Root {
        #[rect]
        rect: LaidOut,
        #[child]
        child: Leaf,
        changes: usize,
        calls: usize,
    }

    impl Component for Root {
        type Output = Infallible;

        fn style(&self) -> Style {
            Style {
                flex_direction: FlexDirection::Column,
                ..Style::default()
            }
        }

        fn laid_out(&mut self, _context: &mut AppContext) -> bool {
            self.calls += 1;
            if self.calls == 1 {
                self.child.height = 200.0;
            }
            self.calls <= self.changes
        }
    }

    fn rect() -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(10, 10))
    }

    fn screen() -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(600, 800))
    }

    fn root_with_changes(changes: usize) -> Root {
        Root {
            rect: LaidOut::at(rect()),
            child: Leaf {
                rect: LaidOut::at(rect()),
                height: 50.0,
            },
            changes,
            calls: 0,
        }
    }

    #[tokio::test]
    async fn quiet_hooks_run_a_single_pass() {
        let mut root = root_with_changes(0);
        let mut context = create_test_context().await;

        Layout::new()
            .compute(&mut root, screen(), &mut context)
            .expect("layout");

        assert_eq!(root.calls, 1);
        assert_eq!(root.child.rect.height(), 50);
    }

    #[tokio::test]
    async fn change_reported_by_a_hook_runs_one_more_pass_with_the_new_style() {
        let mut root = root_with_changes(1);
        let mut context = create_test_context().await;

        Layout::new()
            .compute(&mut root, screen(), &mut context)
            .expect("layout");

        assert_eq!(root.calls, 2);
        assert_eq!(root.child.rect.height(), 200);
    }

    #[tokio::test]
    async fn hooks_that_always_change_stop_after_the_last_pass() {
        let mut root = root_with_changes(usize::MAX);
        let mut context = create_test_context().await;

        Layout::new()
            .compute(&mut root, screen(), &mut context)
            .expect("layout");

        assert_eq!(root.calls, MAX_LAYOUT_PASSES);
        assert_eq!(root.child.rect.height(), 200);
    }

    #[derive(Component)]
    struct Item {
        #[rect]
        rect: LaidOut,
        width: f32,
    }

    impl Component for Item {
        type Output = Infallible;

        fn style(&self) -> Style {
            Style {
                size: Size {
                    width: Dimension::length(self.width),
                    height: Dimension::length(10.0),
                },
                ..Style::default()
            }
        }
    }

    #[derive(Component)]
    #[component(output = Infallible)]
    struct Order {
        #[rect]
        rect: LaidOut,
        #[child]
        first: Item,
        #[child]
        second: Item,
        #[style]
        style: Style,
    }

    #[tokio::test]
    async fn default_layout_lists_children_in_field_order() {
        let mut context = create_test_context().await;
        let mut order = Order {
            rect: LaidOut::default(),
            first: Item {
                rect: LaidOut::default(),
                width: 10.0,
            },
            second: Item {
                rect: LaidOut::default(),
                width: 20.0,
            },
            style: Style {
                flex_direction: FlexDirection::Row,
                ..Style::default()
            },
        };

        Layout::new()
            .compute(&mut order, screen(), &mut context)
            .expect("layout");

        assert_eq!(order.first.rect.min, Point::new(0, 0));
        assert_eq!(order.first.rect.width(), 10);
        assert_eq!(order.second.rect.min, Point::new(10, 0));
        assert_eq!(order.second.rect.width(), 20);
    }

    #[derive(Clone, Copy)]
    enum Mode {
        Missing,
        Duplicate,
        Foreign,
    }

    #[derive(Component)]
    struct Bad {
        #[rect]
        rect: LaidOut,
        #[child]
        first: Item,
        #[child]
        second: Item,
        foreign: Item,
        mode: Mode,
    }

    impl Component for Bad {
        type Output = Infallible;

        fn layout(&self) -> Node<'_> {
            match self.mode {
                Mode::Missing => node(&self.first),
                Mode::Duplicate => {
                    Node::group([node(&self.first), node(&self.first), node(&self.second)])
                }
                Mode::Foreign => {
                    Node::group([node(&self.first), node(&self.foreign), node(&self.second)])
                }
            }
        }
    }

    fn bad(mode: Mode) -> Bad {
        Bad {
            rect: LaidOut::default(),
            first: Item {
                rect: LaidOut::default(),
                width: 10.0,
            },
            second: Item {
                rect: LaidOut::default(),
                width: 20.0,
            },
            foreign: Item {
                rect: LaidOut::default(),
                width: 30.0,
            },
            mode,
        }
    }

    fn mistakes_of(component: &dyn AnyComponent) -> Vec<LayoutMistake> {
        let mut tree = TaffyTree::new();
        let mut components = Vec::new();
        let mut mistakes = Vec::new();
        Builder {
            tree: &mut tree,
            components: &mut components,
            mistakes: &mut mistakes,
        }
        .build_component_node(component)
        .expect("build");
        mistakes
    }

    #[test]
    fn layout_mistakes_are_collected() {
        let missing = bad(Mode::Missing);
        assert_eq!(
            mistakes_of(&missing),
            vec![LayoutMistake::Missing {
                owner: AnyComponent::kind(&missing),
                child: AnyComponent::kind(&missing.second),
            }]
        );

        let duplicate = bad(Mode::Duplicate);
        assert_eq!(
            mistakes_of(&duplicate),
            vec![LayoutMistake::Duplicate {
                owner: AnyComponent::kind(&duplicate),
                child: AnyComponent::kind(&duplicate.first),
            }]
        );

        let foreign = bad(Mode::Foreign);
        assert_eq!(
            mistakes_of(&foreign),
            vec![LayoutMistake::Foreign {
                owner: AnyComponent::kind(&foreign),
                child: AnyComponent::kind(&foreign.foreign),
            }]
        );
    }

    #[tokio::test]
    async fn device_layout_mistake_hides_the_missing_child() {
        let mut context = create_test_context().await;
        let mut missing = bad(Mode::Missing);

        Layout::new()
            .solve(&mut missing, screen(), Extent::Tree, &mut context, false)
            .expect("layout");

        assert!(Children::is_hidden(&missing.second));
        assert_eq!(*Children::rect(&missing.second), Rectangle::default());
    }

    #[derive(Component)]
    #[component(output = Infallible)]
    struct Wrapper {
        #[rect]
        rect: LaidOut,
    }

    #[derive(Component)]
    struct WrappedLate {
        #[rect]
        rect: LaidOut,
        #[child]
        content: Item,
        #[child]
        wrapper: Wrapper,
    }

    impl Component for WrappedLate {
        type Output = Infallible;

        fn layout(&self) -> Node<'_> {
            Node::wrap(&self.wrapper, node(&self.content))
        }
    }

    #[test]
    fn wrapper_after_content_is_detected() {
        let late = WrappedLate {
            rect: LaidOut::default(),
            content: Item {
                rect: LaidOut::default(),
                width: 10.0,
            },
            wrapper: Wrapper {
                rect: LaidOut::default(),
            },
        };

        assert_eq!(
            mistakes_of(&late),
            vec![LayoutMistake::WrapperAfterContent {
                owner: AnyComponent::kind(&late),
                wrapper: AnyComponent::kind(&late.wrapper),
                content: AnyComponent::kind(&late.content),
            }]
        );
    }

    #[derive(Component)]
    struct DuplicateWrapper {
        #[rect]
        rect: LaidOut,
        #[child]
        wrapper: Wrapper,
        #[child]
        content: Item,
    }

    impl Component for DuplicateWrapper {
        type Output = Infallible;

        fn layout(&self) -> Node<'_> {
            Node::group([
                node(&self.wrapper),
                Node::wrap(&self.wrapper, node(&self.content)),
            ])
        }
    }

    #[tokio::test]
    async fn duplicate_wrapper_keeps_its_content() {
        let mut context = create_test_context().await;
        let mut root = DuplicateWrapper {
            rect: LaidOut::default(),
            wrapper: Wrapper {
                rect: LaidOut::default(),
            },
            content: Item {
                rect: LaidOut::default(),
                width: 10.0,
            },
        };

        Layout::new()
            .solve(&mut root, screen(), Extent::Tree, &mut context, false)
            .expect("layout");

        assert!(!Children::is_hidden(&root.content));
        assert!(Children::rect(&root.content).width() > 0);
    }

    /// A child pinned to the bottom right of whatever positions it.
    #[derive(Component)]
    #[component(output = Infallible)]
    struct Pinned {
        #[rect]
        rect: LaidOut,
        #[style]
        style: Style,
    }

    /// Owns a pinned child inside a 300 pixel stack that is 100 pixels away
    /// from the screen origin.
    #[derive(Component)]
    struct PinnedOwner {
        #[rect]
        rect: LaidOut,
        #[child]
        child: Pinned,
        stack: Position,
    }

    impl Component for PinnedOwner {
        type Output = Infallible;

        fn layout(&self) -> Node<'_> {
            let stack = Stack::row([node(&self.child)]).with_style(Style {
                position: self.stack,
                size: Size {
                    width: Dimension::length(300.0),
                    height: Dimension::length(300.0),
                },
                flex_shrink: 0.0,
                ..Style::default()
            });
            Stack::row([stack.into()]).padding(100.0).into()
        }
    }

    async fn pinned_rect(stack: Position) -> Rectangle {
        let mut context = create_test_context().await;
        let mut owner = PinnedOwner {
            rect: LaidOut::default(),
            child: Pinned {
                rect: LaidOut::default(),
                style: Style {
                    position: Position::Absolute,
                    inset: Rect {
                        left: LengthPercentageAuto::auto(),
                        right: LengthPercentageAuto::length(0.0),
                        top: LengthPercentageAuto::auto(),
                        bottom: LengthPercentageAuto::length(0.0),
                    },
                    size: Size {
                        width: Dimension::length(50.0),
                        height: Dimension::length(50.0),
                    },
                    ..Style::default()
                },
            },
            stack,
        };
        Layout::new()
            .compute(&mut owner, screen(), &mut context)
            .expect("layout");
        *owner.child.rect.get()
    }

    #[tokio::test]
    async fn absolute_child_is_placed_from_the_ancestor_that_positions_it() {
        assert_eq!(
            pinned_rect(Position::Relative).await,
            Rectangle::new(Point::new(350, 350), Point::new(400, 400))
        );
        assert_eq!(
            pinned_rect(Position::Static).await,
            Rectangle::new(Point::new(550, 750), Point::new(600, 800))
        );
    }

    #[tokio::test]
    #[should_panic(expected = "layout mistakes")]
    async fn a_layout_mistake_panics_in_tests() {
        let mut context = create_test_context().await;
        let mut missing = bad(Mode::Missing);

        Layout::new()
            .compute(&mut missing, screen(), &mut context)
            .expect("layout");
    }

    /// A column of a resizable header with a knob in it and a body below.
    #[derive(Component)]
    #[component(output = Infallible)]
    struct Column {
        #[rect]
        rect: LaidOut,
        #[child]
        header: Header,
        #[child]
        body: Leaf,
        #[style]
        style: Style,
    }

    /// Pushed away from the corner by its margin and inset, so that a contents
    /// relayout that applied them again would move it.
    #[derive(Component)]
    #[component(output = Infallible)]
    struct Header {
        #[rect]
        rect: LaidOut,
        #[child]
        knob: Pinned,
        #[style]
        style: Style,
    }

    fn header_style(height: f32, position: Position) -> Style {
        Style {
            position,
            size: Size {
                width: Dimension::percent(0.5),
                height: Dimension::length(height),
            },
            margin: Rect {
                left: LengthPercentageAuto::length(20.0),
                right: LengthPercentageAuto::length(0.0),
                top: LengthPercentageAuto::length(30.0),
                bottom: LengthPercentageAuto::length(0.0),
            },
            inset: Rect {
                left: LengthPercentageAuto::length(7.0),
                right: LengthPercentageAuto::auto(),
                top: LengthPercentageAuto::length(9.0),
                bottom: LengthPercentageAuto::auto(),
            },
            flex_shrink: 0.0,
            ..Style::default()
        }
    }

    fn knob_style(progress: f32) -> Style {
        Style {
            position: Position::Absolute,
            inset: Rect {
                left: LengthPercentageAuto::percent(progress),
                right: LengthPercentageAuto::auto(),
                top: LengthPercentageAuto::length(0.0),
                bottom: LengthPercentageAuto::auto(),
            },
            size: Size {
                width: Dimension::length(10.0),
                height: Dimension::length(10.0),
            },
            ..Style::default()
        }
    }

    async fn laid_out_column(position: Position) -> (Column, Layout, AppContext) {
        let mut context = create_test_context().await;
        let mut layout = Layout::new();
        let mut column = Column {
            rect: LaidOut::default(),
            header: Header {
                rect: LaidOut::default(),
                knob: Pinned {
                    rect: LaidOut::default(),
                    style: knob_style(0.0),
                },
                style: header_style(100.0, position),
            },
            body: Leaf {
                rect: LaidOut::default(),
                height: 50.0,
            },
            style: Style {
                flex_direction: FlexDirection::Column,
                ..Style::default()
            },
        };
        layout
            .compute(&mut column, screen(), &mut context)
            .expect("layout");
        (column, layout, context)
    }

    #[tokio::test]
    async fn contents_relayout_moves_the_children_and_nothing_else() {
        for position in [Position::Relative, Position::Absolute] {
            let (mut column, mut layout, mut context) = laid_out_column(position).await;
            let header = *column.header.rect;
            let body = *column.body.rect;
            let knob = *column.header.knob.rect;
            assert_eq!(header.min, Point::new(27, 39));

            column.header.knob.style = knob_style(0.5);
            let dirty = [AnyComponent::key(&column.header)];
            layout
                .compute_contents(&mut column, screen(), &dirty, &mut context)
                .expect("layout");

            assert_eq!(*column.header.rect, header);
            assert_eq!(*column.body.rect, body);
            assert_eq!(column.header.knob.rect.min.x, knob.min.x + 150);
            assert_eq!(column.header.knob.rect.min.y, knob.min.y);
        }
    }

    #[tokio::test]
    #[should_panic(expected = "call mark_layout_dirty")]
    async fn contents_relayout_of_a_component_that_resized_panics_in_tests() {
        let (mut column, mut layout, mut context) = laid_out_column(Position::Relative).await;

        column.header.style = header_style(200.0, Position::Relative);
        let dirty = [AnyComponent::key(&column.header)];
        let _ = layout.compute_contents(&mut column, screen(), &dirty, &mut context);
    }

    #[tokio::test]
    async fn contents_relayout_of_an_unknown_component_lays_out_the_whole_tree() {
        let (mut column, mut layout, mut context) = laid_out_column(Position::Relative).await;
        let other = Leaf {
            rect: LaidOut::default(),
            height: 1.0,
        };

        column.header.style = header_style(200.0, Position::Relative);
        layout
            .compute_contents(
                &mut column,
                screen(),
                &[AnyComponent::key(&other)],
                &mut context,
            )
            .expect("layout");

        assert_eq!(column.header.rect.height(), 200);
    }
}
