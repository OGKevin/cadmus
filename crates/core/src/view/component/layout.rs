//! Taffy-backed relayout of a component tree.
//!
//! Every component is a taffy node. Components without children are leaves and
//! are measured through [`AnyComponent::measure`]. After taffy solves the tree,
//! [`Layout::compute`] stores each component's absolute rectangle in its own
//! `#[rect]` field, a [`LaidOut`].
//!
//! # Who writes a rectangle
//!
//! Taffy owns placement, and [`Layout::compute`] is the only writer. It writes
//! through [`AnyComponent::place`], which needs a [`Placement`] that only this
//! module can construct. Components and views read rectangles
//! ([`super::Children::rect`], [`LaidOut::get`]) and ask for a relayout instead
//! of writing: [`super::Ctx::mark_layout_dirty`], `LegacyAdapter::relayout` or
//! `LegacyAdapter::resize`, or a [`super::Component::laid_out`] that returns
//! true.
//!
//! Why: a rectangle written by hand is overwritten by the next relayout, and it
//! desyncs a child from its parent, which taffy still places by style.
//!
//! How it is enforced: the field of [`Placement`] is private, and [`LaidOut`]
//! has no public way to set a rectangle without one, so a stray write is a
//! compile error.
//!
//! The legacy exception: `View::rect_mut` stays on legacy views until the new
//! top-level View type replaces the legacy trait.
//! A view that owns a [`super::LegacyAdapter`] returns its footprint, the area it
//! draws (for the frontlight window, the panel), from both `rect` and `rect_mut`.
//! It moves only through `resize`, which relayouts; a write through `rect_mut`
//! is replaced by the next layout.

use std::time::Instant;

use taffy::{AvailableSpace, Dimension, NodeId, Size, TaffyError, TaffyResult, TaffyTree};

use super::AnyComponent;
use crate::device::AppContext;
use crate::geom::{Point, Rectangle};

/// The most passes [`Layout::compute`] runs while [`AnyComponent::laid_out`]
/// keeps reporting changes. The rectangles of the last pass are kept either way.
const MAX_LAYOUT_PASSES: usize = 3;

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
/// let _forged = Placement(());
/// ```
pub struct Placement(());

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
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LaidOut(Rectangle);

impl LaidOut {
    /// The rectangle the layout last wrote.
    pub fn get(&self) -> &Rectangle {
        &self.0
    }

    /// Stores `rect`. Only the layout pass holds the [`Placement`] this takes.
    pub fn set(&mut self, rect: Rectangle, placement: Placement) {
        let Placement(()) = placement;
        self.0 = rect;
    }
}

impl std::ops::Deref for LaidOut {
    type Target = Rectangle;

    fn deref(&self) -> &Rectangle {
        &self.0
    }
}

#[cfg(test)]
impl LaidOut {
    /// A rectangle fixed for a test, bypassing the layout.
    pub(crate) fn at(rect: Rectangle) -> Self {
        Self(rect)
    }
}

/// A [`Placement`] for tests that call `place` directly.
#[cfg(test)]
pub(crate) fn placement() -> Placement {
    Placement(())
}

/// The taffy tree that places one component tree.
///
/// Leaves carry their preorder index as node context, so that taffy's measure
/// callback can find the component to measure.
pub(super) struct Layout {
    tree: TaffyTree<usize>,
}

impl Layout {
    pub(super) fn new() -> Self {
        Self {
            tree: TaffyTree::new(),
        }
    }

    /// Solves the tree inside `bounds` and writes every component's rectangle.
    ///
    /// After each solve the `laid_out` hooks run over the whole tree. A pass
    /// whose hooks report a change is followed by another pass, up to
    /// [`MAX_LAYOUT_PASSES`] in total.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, root, context), fields(bounds = ?bounds)))]
    pub(super) fn compute(
        &mut self,
        root: &mut dyn AnyComponent,
        bounds: Rectangle,
        context: &mut AppContext,
    ) -> TaffyResult<()> {
        let start = Instant::now();
        for pass in 1..=MAX_LAYOUT_PASSES {
            self.solve(root, bounds, context)?;
            if !run_laid_out_hooks(root, context) {
                break;
            }
            if pass == MAX_LAYOUT_PASSES {
                tracing::warn!(passes = pass, "layout still changing after the last pass");
            }
        }
        tracing::debug!(elapsed = ?start.elapsed(), "relayout");
        Ok(())
    }

    /// Builds the taffy tree for `root`, solves it inside `bounds` and writes
    /// every rectangle back into its component.
    fn solve(
        &mut self,
        root: &mut dyn AnyComponent,
        bounds: Rectangle,
        context: &mut AppContext,
    ) -> TaffyResult<()> {
        self.tree.clear();
        let mut next = 0;
        let root_node = build(&mut self.tree, root, &mut next)?;

        let width = bounds.width() as f32;
        let height = bounds.height() as f32;
        let mut style = self.tree.style(root_node)?.clone();
        style.size = Size {
            width: Dimension::length(width),
            height: Dimension::length(height),
        };
        self.tree.set_style(root_node, style)?;

        let available = Size {
            width: AvailableSpace::Definite(width),
            height: AvailableSpace::Definite(height),
        };
        self.tree.compute_layout_with_measure(
            root_node,
            available,
            |inputs, _node, index, style| {
                let target = index.map(|index| *index);
                taffy::compute_leaf_layout(
                    inputs,
                    style,
                    |_, _| 0.0,
                    |known, available| {
                        target
                            .and_then(|target| measure_at(root, context, target, known, available))
                            .unwrap_or(Size::ZERO)
                    },
                )
            },
        )?;

        write_back(&self.tree, root_node, root, bounds.min)
    }
}

/// Creates a taffy node for `component` and its subtree, in preorder.
#[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(index = *next)))]
fn build(
    tree: &mut TaffyTree<usize>,
    component: &mut dyn AnyComponent,
    next: &mut usize,
) -> TaffyResult<NodeId> {
    let index = *next;
    *next += 1;
    let style = component.style();

    let mut children = Vec::new();
    let mut result = Ok(());
    component.for_each_child(&mut |child| {
        if result.is_ok() {
            match build(tree, child, next) {
                Ok(node) => children.push(node),
                Err(error) => result = Err(error),
            }
        }
    });
    result?;

    if children.is_empty() {
        tree.new_leaf_with_context(style, index)
    } else {
        tree.new_with_children(style, &children)
    }
}

/// Measures the leaf with preorder index `target`, if it is reachable.
#[cfg_attr(
    feature = "tracing",
    tracing::instrument(level = "trace", skip(root, context), ret)
)]
fn measure_at(
    root: &mut dyn AnyComponent,
    context: &mut AppContext,
    target: usize,
    known: Size<Option<f32>>,
    available: Size<AvailableSpace>,
) -> Option<Size<f32>> {
    let mut measured = None;
    with_component(
        root,
        &mut 0,
        target,
        &mut |component: &mut dyn AnyComponent| {
            measured = component.measure(context, known, available);
        },
    );
    measured
}

/// Calls `f` on the component at preorder index `target`.
///
/// Walks the tree in the same order as [`build`], so the indices agree.
fn with_component(
    component: &mut dyn AnyComponent,
    next: &mut usize,
    target: usize,
    f: &mut dyn FnMut(&mut dyn AnyComponent),
) {
    let index = *next;
    *next += 1;
    if index == target {
        f(component);
        return;
    }
    component.for_each_child(&mut |child| with_component(child, next, target, f));
}

/// Writes each node's absolute rectangle back into its component.
///
/// This is the only production caller of [`AnyComponent::place`]: it builds one
/// [`Placement`] per node, and the token is consumed by the write.
#[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(origin = ?origin)))]
fn write_back(
    tree: &TaffyTree<usize>,
    node: NodeId,
    component: &mut dyn AnyComponent,
    origin: Point,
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
    component.place(Rectangle::new(min, max), Placement(()));

    let child_nodes = tree.children(node)?;
    let mut result = Ok(());
    let mut position = 0;
    component.for_each_child(&mut |child| {
        if result.is_ok() {
            match child_nodes.get(position) {
                Some(&child_node) => result = write_back(tree, child_node, child, min),
                None => result = Err(TaffyError::InvalidInputNode(node)),
            }
        }
        position += 1;
    });
    result
}

/// Calls [`AnyComponent::laid_out`] on every component of the subtree, parents
/// before children, and reports whether any of them asked for another pass.
/// Every hook runs even after one has asked for another pass.
fn run_laid_out_hooks(component: &mut dyn AnyComponent, context: &mut AppContext) -> bool {
    let mut changed = component.laid_out(context);
    component.for_each_child(&mut |child| changed |= run_laid_out_hooks(child, context));
    changed
}

#[cfg(test)]
mod tests {
    use taffy::{FlexDirection, Style};

    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::view::Event;
    use crate::view::component::{Children, Component, Ctx};

    struct Leaf {
        rect: LaidOut,
        height: f32,
    }

    impl Component for Leaf {
        type Message = ();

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

    impl Children<()> for Leaf {
        fn rect(&self) -> &Rectangle {
            self.rect.get()
        }

        fn place(&mut self, rect: Rectangle, placement: Placement) {
            self.rect.set(rect, placement);
        }

        fn for_each_child(&mut self, _f: &mut dyn FnMut(&mut dyn AnyComponent)) {}

        fn for_each_child_ref(&self, _f: &mut dyn FnMut(&dyn AnyComponent)) {}

        async fn dispatch_children(&mut self, _evt: &Event, _ctx: &mut Ctx<()>) -> bool {
            false
        }
    }

    /// A root whose hook grows its child to 200 high on the first call and
    /// reports a change for the first `changes` calls.
    struct Root {
        rect: LaidOut,
        child: Leaf,
        changes: usize,
        calls: usize,
    }

    impl Component for Root {
        type Message = ();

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

    impl Children<()> for Root {
        fn rect(&self) -> &Rectangle {
            self.rect.get()
        }

        fn place(&mut self, rect: Rectangle, placement: Placement) {
            self.rect.set(rect, placement);
        }

        fn for_each_child(&mut self, f: &mut dyn FnMut(&mut dyn AnyComponent)) {
            f(&mut self.child);
        }

        fn for_each_child_ref(&self, f: &mut dyn FnMut(&dyn AnyComponent)) {
            f(&self.child);
        }

        async fn dispatch_children(&mut self, _evt: &Event, _ctx: &mut Ctx<()>) -> bool {
            false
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
}
