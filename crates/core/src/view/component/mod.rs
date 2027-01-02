//! Components are typed view nodes: a [`Component`] holds state, handles
//! events and reports an output to the owner that declared it. A
//! `#[derive(Component)]` struct with `#[child]` and `#[rect]` fields
//! implements [`Children`], which visits and dispatches typed children.
//! `#[component(output = O)]` also implements [`Component`] with output `O`;
//! a `#[style]` field supplies [`Component::style`] by cloning it. The owner
//! names an async handler per child in `#[child(on = Self::on_x)]`.
//!
//! [`Component::layout`] returns a [`Node`] that borrows the component's
//! children. [`node()`], [`hidden`], [`Stack`], [`spacer`] and [`Frame::around`]
//! describe where they go. [`Children::for_each_child`] still visits the fields
//! in declaration order, so painting and input do not depend on the layout.
//!
//! [`LegacyAdapter`] embeds a component tree in the legacy [`View`] tree. It
//! solves the layout with taffy and routes events by hit-testing.
//!
//! # Who writes a rectangle
//!
//! Taffy owns placement. `Layout::compute` builds the taffy tree from those
//! borrowed nodes, solves it, collects absolute rectangles and drops the
//! borrows. It then walks the fields mutably and calls [`AnyComponent::place`]
//! with a [`Placement`], a token only the layout module can build. Components
//! and views only read rectangles ([`Children::rect`], [`LaidOut::get`]) and
//! ask for a relayout: [`Ctx::mark_contents_dirty`], [`Ctx::mark_layout_dirty`],
//! `LegacyAdapter::relayout` or `LegacyAdapter::resize`, or a
//! [`Component::laid_out`] that returns true.
//!
//! Why: a rectangle written by hand would be overwritten by the next relayout,
//! and it would desync a child from its parent, whose position taffy derives
//! from the parent's style.
//!
//! How it is enforced: [`Placement`] has a private field, so only the layout
//! module can construct one, and [`LaidOut`] takes a chosen rectangle only
//! through a `Placement`. The `#[rect]` field of a derived component is a
//! `LaidOut`, which cannot be copied from one component to another. A component
//! can still reset its own field to [`LaidOut::default`], because constructors
//! need that value; the next layout writes it again.
//!
//! The legacy exception: `View::rect_mut` stays on legacy views until the new
//! top-level View type replaces the legacy trait.
//! A view that owns a [`LegacyAdapter`] returns its footprint, the area it
//! draws, from both `rect` and `rect_mut`, and moves through `resize`, never by
//! writing a component's rectangle.
//!
//! # How much is laid out again
//!
//! [`Ctx::mark_contents_dirty`] lays out one component's children inside the
//! rectangle the component already has. [`Ctx::mark_layout_dirty`] lays out the
//! whole tree. Use the first whenever the change cannot alter the component's own
//! size, above all in a handler that runs for every finger motion.
//!
//! [`View`]: crate::view::View

use std::any::TypeId;

use taffy::{AvailableSpace, Size, Style};

use crate::device::AppContext;
use crate::framebuffer::UpdateMode;
use crate::geom::{Point, Rectangle};
use crate::view::Event;

pub use cadmus_macros::Component;

mod button;
mod dots;
mod frame;
mod icon;
mod label;
mod layout;
mod legacy_adapter;
mod node;
mod paged;
mod preset;
mod progress_bar;
mod slider;
mod stack;
mod tag;
mod text;
mod title_bar;

pub use button::{Button, Content, Tapped};
pub use dots::Dots;
pub use frame::Frame;
pub use icon::Icon;
pub use label::Label;
pub use layout::{LaidOut, Placement};
pub use legacy_adapter::LegacyAdapter;
pub use node::{Node, hidden, node, spacer};
pub use paged::{Paged, PagedOutput};
pub use preset::{PresetsList, PresetsOutput};
pub use progress_bar::ProgressBar;
pub use slider::{Changed, Slider, SliderWithButtons};
pub use stack::Stack;
pub use tag::Tag;
pub use text::Text;
pub use title_bar::{Closed, TitleBar};

/// The identity of one component in a layout: its type and its address.
///
/// The type is needed because a struct and its first field can share an
/// address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ComponentKey {
    type_id: TypeId,
    address: usize,
}

impl ComponentKey {
    fn new(type_id: TypeId, address: usize) -> Self {
        Self { type_id, address }
    }
}

/// How a component's repaints are drawn. See [`Component::refresh`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refresh {
    /// Repaints use the update mode and wait that the paint asks for.
    Static,
    /// Repaints are fast and do not wait for the panel to finish.
    Interactive,
}

/// A node with local state that handles events and renders itself.
///
/// Components live in the single-threaded view tree, like the legacy
/// [`View`](crate::view::View), so neither the component nor its futures need to
/// be `Send`. A component may hold `Rc`, `RefCell` or a borrow of the
/// [`AppContext`] across an await point.
///
/// # Outputs and events
///
/// A [`Component::Output`] is what a component reports to the owner that
/// declared it. A child reports with [`Ctx::emit`]; the derive delivers each
/// output to the owner's handler method after the child's dispatch ends. The
/// handler takes `&mut self`, the child's output and the owner's own
/// `Ctx<Self::Output>`. It can emit any number of outputs for its own owner.
/// A component that never reports uses `std::convert::Infallible`.
///
/// A global [`Event`] is for what the rest of the application has to see:
/// input from the device, a gesture, a setting that changed, a request to open
/// another screen. Components do not add variants for private reports. The two
/// meet at the [`LegacyAdapter`] boundary, where an adapter maps root outputs
/// onto events, or where the legacy view that owns the adapter handles them.
///
/// A `Vec<T>` child passes its item index to the handler first. A handler of a
/// `Vec` child may only remove items at or after its own index during a
/// broadcast; removing an earlier item shifts later items and offers the event
/// to one item twice. A `T` or `Option<T>` child passes no index. An unwired
/// `#[child]` must report `Infallible`, so a label or icon needs no handler.
///
/// A layout is not another parent: [`Component::layout`] only borrows children
/// to place them. Painting and input follow the fields, not the layout nodes.
pub trait Component {
    /// The value this component reports to the owner that declared it.
    ///
    /// A component that never reports uses [`Infallible`](std::convert::Infallible),
    /// the standard library's enum without variants. No value of it can exist,
    /// so the compiler knows there is no output, and the owner needs no handler.
    type Output;

    /// Handles an event. Returns `true` when the event is consumed.
    ///
    /// Defaults to `false`, so a component that ignores events does not
    /// override it.
    fn handle_event(
        &mut self,
        _evt: &Event,
        _ctx: &mut Ctx<Self::Output>,
    ) -> impl Future<Output = bool> {
        std::future::ready(false)
    }

    /// Describes where this component's children go.
    ///
    /// The default [`Node::children`] lists every `#[child]` field in
    /// declaration order as a direct child of the component's taffy node.
    /// Override it for a nested stack, a frame around siblings, a different
    /// order, or a hidden child. The layout only borrows the children.
    fn layout(&self) -> Node<'_> {
        Node::children()
    }

    /// Renders the component inside its own rectangle, the one the layout pass
    /// last wrote into its `#[rect]` field. Draws only itself. The framework
    /// renders the children after it, in declaration order. Defaults to drawing
    /// nothing, for a component that only lays out children or routes outputs.
    fn render(&self, _context: &mut AppContext) {}

    /// The taffy style that places the component. Defaults to an unconstrained box.
    fn style(&self) -> Style {
        Style::default()
    }

    /// The size of a leaf component whose size depends on its content.
    /// Returns `None` to use the size taffy derives from the style.
    fn measure(
        &self,
        _context: &mut AppContext,
        _known: Size<Option<f32>>,
        _available: Size<AvailableSpace>,
    ) -> Option<Size<f32>> {
        None
    }

    /// Whether the component keeps the pointer during a drag that started on it.
    /// While it does, finger motion and release reach it wherever they are, not
    /// only inside its rectangle. Defaults to `false`.
    ///
    /// A slider sets a `dragging` flag in its own `handle_event`: a finger down on
    /// the knob sets it, and the release clears it. Its capture reports the flag:
    ///
    /// ```ignore
    /// fn captures_pointer(&self) -> bool {
    ///     self.dragging
    /// }
    /// ```
    ///
    /// The finger then moves outside the track, even past the slider's rectangle.
    /// Without capture each `Motion` fails the hit test, so the knob stops at the
    /// edge of the track. With capture the slider keeps receiving every `Motion`
    /// and the final `Up`, and the knob follows the finger until it lifts. The
    /// flag is read once before each dispatch, so the `Up` still reaches the
    /// slider, which clears the flag and stops capturing.
    fn captures_pointer(&self) -> bool {
        false
    }

    /// The refresh that this component's repaints get. Defaults to [`Refresh::Static`].
    fn refresh(&self) -> Refresh {
        Refresh::Static
    }

    /// Called on every component once the layout has written the rectangles of
    /// the whole tree, parents before their children. The component's own
    /// rectangle is already final when the hook runs.
    ///
    /// A component that has to change its children or their styles because of
    /// where it was placed does so here and returns `true`. The layout then runs
    /// again, in at most three passes in total; a tree that still changes after
    /// the last pass keeps that pass's rectangles. Defaults to `false`.
    fn laid_out(&mut self, _context: &mut AppContext) -> bool {
        false
    }

    /// Whether [`Component::render`] paints every pixel of the component's
    /// rectangle, such as a slider that first fills its rectangle with white.
    ///
    /// A repaint whose area lies inside an opaque component starts at that
    /// component: everything painted before it, its ancestors included, would be
    /// covered anyway, so [`render_tree`] skips it. Return `true` only when the
    /// whole rectangle is painted; rounded corners that let the parent show
    /// through are not opaque. Defaults to `false`.
    fn opaque(&self) -> bool {
        false
    }
}

/// Mode for every repaint of an interactive component. Its ghosting is cleared by
/// the flash the adapter schedules once input goes quiet.
///
/// The value comes from the `eink_update` benchmark
/// (`crates/core/benches/eink_update.rs`) on a Kobo Libra Colour. On small and
/// slider-sized regions, A2 with the pen flag finished in about 115 ms against
/// 208 ms for DU, 290 ms for GL16 and 360 ms for GC16, and the submitting call
/// took about 0.2 ms, so the main loop does not wait on the panel. Plain A2 is
/// equally fast; the pen flag is kept for its pure black-and-white output.
const INTERACTIVE_MODE: UpdateMode = UpdateMode::FastMono;

/// A repaint a component asked for during one dispatch.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Paint {
    rect: Rectangle,
    mode: UpdateMode,
    wait: bool,
}

/// Dispatch state shared by one event's contexts. [`Ctx::child`] moves it into
/// a child's context and [`Ctx::absorb`] moves it back, so the state accumulates
/// over one dispatch.
#[derive(Default)]
struct Pass {
    /// Whether a component already claimed the positional event. Set by
    /// [`dispatch`] when the children of a component declined a positional event
    /// and the component is about to handle it itself. Every node dispatched
    /// afterwards reads it and skips the positional event.
    claimed: bool,
    /// Whether some component of the tree holds the pointer, see
    /// [`Component::captures_pointer`]. Written once per event by
    /// `LegacyAdapter::dispatch`, before the dispatch starts; read by
    /// [`dispatch`] to let a finger motion or release pass the hit test.
    captured: bool,
    /// Whether a component changed its style or children. Written by
    /// [`Ctx::mark_layout_dirty`]; read by `LegacyAdapter::dispatch`, which
    /// relayouts after the dispatch.
    layout_dirty: bool,
    /// The components whose children moved while their own rectangle stayed.
    /// Written by [`Ctx::mark_contents_dirty`]; read by
    /// `LegacyAdapter::dispatch`, which lays out only those subtrees unless
    /// `layout_dirty` is set.
    dirty_contents: Vec<ComponentKey>,
    /// The repaints requested during the dispatch. Written by
    /// [`Ctx::request_paint`]; read by `LegacyAdapter::dispatch`, which queues
    /// them as render data.
    paints: Vec<Paint>,
    /// The rectangles of interactive repaints, to flash once input goes quiet.
    /// Written by [`Ctx::request_paint`] for an interactive component; read by
    /// `LegacyAdapter::dispatch`, which schedules the flash.
    flashes: Vec<Rectangle>,
}

/// The component whose handler is running: where it is and which one it is.
#[derive(Debug, Clone, Copy)]
struct Owner {
    rect: Rectangle,
    key: ComponentKey,
}

impl Owner {
    fn of<C: Children + 'static>(component: &C) -> Self {
        Self {
            rect: *Children::rect(component),
            key: AnyComponent::key(component),
        }
    }
}

/// Per-event context. Collects outputs, paint requests and layout dirtiness
/// for one dispatch.
///
/// Each component gets its own `Ctx` for the outputs it emits, but the dispatch
/// state in [`Pass`] is shared through the whole dispatch: the parent hands it
/// to a child's context with [`Ctx::child`] and takes it back with
/// [`Ctx::absorb`].
pub struct Ctx<O> {
    /// The outputs emitted during this dispatch, in order. Written by
    /// [`Ctx::emit`]; read by the derive, which delivers them to the owner's
    /// handler, or at the root by the view that owns the adapter.
    outputs: Vec<O>,
    /// The dispatch state shared with every child context, see [`Pass`].
    pass: Pass,
    /// The component whose handler is running, which [`Ctx::request_paint`]
    /// repaints and [`Ctx::mark_contents_dirty`] lays out. Written by [`dispatch`]
    /// before it dispatches children and again before the component handles the
    /// event itself. `None` outside a dispatch.
    owner: Option<Owner>,
    /// Whether the component that owns this context repaints interactively, see
    /// [`Refresh::Interactive`]. Written by [`dispatch`] from the component's
    /// refresh; read by [`Ctx::request_paint`].
    interactive: bool,
}

impl<O> Ctx<O> {
    pub fn new() -> Self {
        Self::with_pass(Pass::default())
    }

    fn with_pass(pass: Pass) -> Self {
        Self {
            outputs: Vec::new(),
            pass,
            owner: None,
            interactive: false,
        }
    }

    pub fn emit(&mut self, output: O) {
        self.outputs.push(output);
    }

    /// Requests a repaint of the component whose handler is running, and holds
    /// the redraw back until any unfinished e-ink refresh that overlaps the
    /// component's rectangle has completed. A component declared
    /// [`Refresh::Interactive`] repaints without waiting instead, in
    /// `UpdateMode::FastMono`, and its flash follows once input goes quiet; the
    /// requested mode is then not used. Outside a dispatch there is no component
    /// rectangle to paint, so the request is dropped.
    pub fn request_paint(&mut self, mode: UpdateMode) {
        if let Some(Owner { rect, .. }) = self.owner {
            if self.interactive {
                self.pass.paints.push(Paint {
                    rect,
                    mode: INTERACTIVE_MODE,
                    wait: false,
                });
                self.pass.flashes.push(rect);
            } else {
                self.pass.paints.push(Paint {
                    rect,
                    mode,
                    wait: true,
                });
            }
        }
    }

    /// Requests a repaint of `child` alone, as if the child had asked for it: over
    /// the child's rectangle and with the child's own [`Refresh`]. An owner that
    /// changes one child uses it to leave the others untouched. Outside a
    /// dispatch the request is dropped, like [`Ctx::request_paint`].
    pub fn request_child_paint<C: Children + 'static>(&mut self, child: &C, mode: UpdateMode) {
        if self.owner.is_none() {
            return;
        }
        let owner = self.owner.replace(Owner::of(child));
        let interactive = std::mem::replace(
            &mut self.interactive,
            refresh_of(child) == Refresh::Interactive,
        );
        self.request_paint(mode);
        self.owner = owner;
        self.interactive = interactive;
    }

    /// Marks the children of the component whose handler is running as stale. After
    /// the dispatch the adapter lays out that subtree alone, inside the rectangle
    /// the component already has.
    ///
    /// Use it when the change cannot alter the component's own size: a slider whose
    /// knob moved, or any component whose size comes from its parent or from a
    /// fixed style. When the size can change, such as a label that gets a longer
    /// text inside a container that fits its content, call
    /// [`Ctx::mark_layout_dirty`], because the siblings have to move too. The
    /// emulator and the tests compare the result with a full relayout and panic
    /// when they differ.
    ///
    /// Outside a dispatch the component is unknown, so the whole tree is marked.
    pub fn mark_contents_dirty(&mut self) {
        match self.owner {
            Some(Owner { key, .. }) => self.mark_dirty_contents_of(key),
            None => self.mark_layout_dirty(),
        }
    }

    /// Marks the children of `child` as stale, as if `child` had called
    /// [`Ctx::mark_contents_dirty`]. An owner that changes one child uses it to
    /// leave the others where they are.
    pub fn mark_child_contents_dirty<C: Children + 'static>(&mut self, child: &C) {
        self.mark_dirty_contents_of(AnyComponent::key(child));
    }

    fn mark_dirty_contents_of(&mut self, key: ComponentKey) {
        if !self.pass.dirty_contents.contains(&key) {
            self.pass.dirty_contents.push(key);
        }
    }

    /// Marks the whole component tree's layout as stale. The adapter relayouts
    /// after dispatch. Prefer [`Ctx::mark_contents_dirty`] when the component keeps
    /// its own size.
    pub fn mark_layout_dirty(&mut self) {
        self.pass.layout_dirty = true;
    }

    /// A context for a typed child. The child shares this context's dispatch
    /// state, while its outputs stay separate. Its owner is unset until
    /// [`dispatch`] sets the child's rectangle. Give the context back to
    /// [`Ctx::absorb`].
    #[doc(hidden)]
    pub fn child<N>(&mut self) -> Ctx<N> {
        Ctx {
            outputs: Vec::new(),
            pass: std::mem::take(&mut self.pass),
            owner: None,
            interactive: self.interactive,
        }
    }

    /// Takes back the dispatch state of a child context and returns the
    /// outputs the child emitted.
    #[doc(hidden)]
    pub fn absorb<N>(&mut self, child: Ctx<N>) -> Vec<N> {
        self.pass = child.pass;
        child.outputs
    }
}

impl<O> Default for Ctx<O> {
    fn default() -> Self {
        Self::new()
    }
}

/// Visits and dispatches the child components of a component.
pub trait Children: Component {
    /// The rectangle this component occupies, as last written by the layout pass.
    /// Read-only: nothing but the layout writes it, see [`Children::place`].
    fn rect(&self) -> &Rectangle;

    /// Stores the rectangle the layout pass computed. Only the layout can call
    /// this, since it needs the [`Placement`] that only `layout.rs` can build.
    ///
    /// Hand-written impls store the rectangle in their [`LaidOut`] field, the same
    /// way the derive does:
    ///
    /// ```ignore
    /// fn place(&mut self, rect: Rectangle, placement: Placement) {
    ///     self.rect.set(rect, placement);
    /// }
    /// ```
    fn place(&mut self, rect: Rectangle, placement: Placement);

    /// Whether the layout is keeping this component hidden. Its whole subtree
    /// is skipped by drawing, dispatch, pointer capture and the laid-out hook.
    fn is_hidden(&self) -> bool;

    fn for_each_child(&mut self, f: &mut dyn FnMut(&mut dyn AnyComponent));

    fn for_each_child_ref<'a>(&'a self, f: &mut dyn FnMut(&'a dyn AnyComponent));

    fn dispatch_children(
        &mut self,
        evt: &Event,
        ctx: &mut Ctx<Self::Output>,
    ) -> impl Future<Output = bool>;

    /// The refresh declared with `#[component(interactive)]`. Defaults to [`Refresh::Static`].
    fn declared_refresh(&self) -> Refresh {
        Refresh::Static
    }
}

/// A dyn-compatible view of a component for layout, drawing and input walks.
pub trait AnyComponent {
    /// The identity of this component. The type distinguishes a struct from
    /// its first field, which can share an address.
    fn key(&self) -> ComponentKey;

    /// The type name of this component, for layout mistake messages.
    fn kind(&self) -> &'static str;

    /// The layout of this component's own children.
    fn layout(&self) -> Node<'_>;

    /// Whether this component is hidden by its owner's layout.
    fn is_hidden(&self) -> bool;

    fn for_each_child(&mut self, f: &mut dyn FnMut(&mut dyn AnyComponent));

    fn rect(&self) -> &Rectangle;

    /// Stores the rectangle the layout pass computed. See [`Children::place`].
    fn place(&mut self, rect: Rectangle, placement: Placement);

    fn style(&self) -> Style;

    fn measure(
        &self,
        context: &mut AppContext,
        known: Size<Option<f32>>,
        available: Size<AvailableSpace>,
    ) -> Option<Size<f32>>;

    fn for_each_child_ref<'a>(&'a self, f: &mut dyn FnMut(&'a dyn AnyComponent));

    fn render(&self, context: &mut AppContext);

    fn captures_pointer(&self) -> bool;

    fn refresh(&self) -> Refresh;

    /// See [`Component::laid_out`].
    fn laid_out(&mut self, context: &mut AppContext) -> bool;

    /// See [`Component::opaque`].
    fn opaque(&self) -> bool;
}

impl<C> AnyComponent for C
where
    C: Children + 'static,
{
    fn key(&self) -> ComponentKey {
        ComponentKey::new(TypeId::of::<C>(), self as *const C as usize)
    }

    fn kind(&self) -> &'static str {
        std::any::type_name::<C>()
    }

    fn layout(&self) -> Node<'_> {
        <C as Component>::layout(self)
    }

    fn is_hidden(&self) -> bool {
        <C as Children>::is_hidden(self)
    }

    fn for_each_child(&mut self, f: &mut dyn FnMut(&mut dyn AnyComponent)) {
        <C as Children>::for_each_child(self, f);
    }

    fn rect(&self) -> &Rectangle {
        <C as Children>::rect(self)
    }

    fn place(&mut self, rect: Rectangle, placement: Placement) {
        <C as Children>::place(self, rect, placement);
    }

    fn style(&self) -> Style {
        <C as Component>::style(self)
    }

    fn measure(
        &self,
        context: &mut AppContext,
        known: Size<Option<f32>>,
        available: Size<AvailableSpace>,
    ) -> Option<Size<f32>> {
        <C as Component>::measure(self, context, known, available)
    }

    fn for_each_child_ref<'a>(&'a self, f: &mut dyn FnMut(&'a dyn AnyComponent)) {
        <C as Children>::for_each_child_ref(self, f);
    }

    fn render(&self, context: &mut AppContext) {
        <C as Component>::render(self, context);
    }

    fn captures_pointer(&self) -> bool {
        <C as Component>::captures_pointer(self)
    }

    fn refresh(&self) -> Refresh {
        refresh_of(self)
    }

    fn laid_out(&mut self, context: &mut AppContext) -> bool {
        <C as Component>::laid_out(self, context)
    }

    fn opaque(&self) -> bool {
        <C as Component>::opaque(self)
    }
}

/// The refresh a component gets from its own [`Component::refresh`] or from a
/// `#[component(interactive)]` attribute on it. Interactive when either says so.
fn refresh_of<C>(component: &C) -> Refresh
where
    C: Children,
{
    let declared = <C as Children>::declared_refresh(component);
    let own = <C as Component>::refresh(component);
    if declared == Refresh::Interactive || own == Refresh::Interactive {
        Refresh::Interactive
    } else {
        Refresh::Static
    }
}

/// The point an event is located at, or `None` if the event is not positional.
/// Positional events are routed by hit-testing. Others are broadcast to every node.
fn position(evt: &Event) -> Option<Point> {
    use crate::gesture::GestureEvent;
    use crate::input::DeviceEvent;

    match evt {
        Event::Device(DeviceEvent::Finger { position, .. }) => Some(*position),
        Event::Gesture(gesture) => match gesture {
            GestureEvent::Tap(point)
            | GestureEvent::Cross(point)
            | GestureEvent::Diamond(point)
            | GestureEvent::HoldFingerShort(point, _)
            | GestureEvent::HoldFingerLong(point, _) => Some(*point),
            GestureEvent::Pinch { center, .. }
            | GestureEvent::Spread { center, .. }
            | GestureEvent::Rotate { center, .. } => Some(*center),
            GestureEvent::Swipe { start, .. }
            | GestureEvent::SlantedSwipe { start, .. }
            | GestureEvent::Arrow { start, .. }
            | GestureEvent::Corner { start, .. } => Some(*start),
            _ => None,
        },
        _ => None,
    }
}

/// Whether the event is a finger motion or release, which a pointer-capturing
/// component receives wherever it is.
fn is_drag(evt: &Event) -> bool {
    use crate::input::{DeviceEvent, FingerStatus};

    matches!(
        evt,
        Event::Device(DeviceEvent::Finger {
            status: FingerStatus::Motion | FingerStatus::Up,
            ..
        })
    )
}

/// Whether an event reaches a component with rectangle `rect`. A positional
/// event is skipped once another component claimed it, and when it lies outside
/// `rect`, unless it is a drag that a pointer-capturing component receives
/// wherever it is.
fn reaches(rect: &Rectangle, position: Option<Point>, captured_drag: bool, claimed: bool) -> bool {
    match position {
        Some(point) => !claimed && (captured_drag || rect.includes(point)),
        None => true,
    }
}

/// Dispatches an event to a component's subtree, then to the component itself.
///
/// Positional events reach the topmost child (last declared) that contains the
/// point, then its ancestors. A child that already claimed the event stops the
/// siblings after it. Other events are offered to every node in turn. A hidden
/// component and its whole subtree are skipped, including broadcasts.
#[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(event = ?evt), ret))]
pub async fn dispatch<C>(component: &mut C, evt: &Event, ctx: &mut Ctx<C::Output>) -> bool
where
    C: Children + 'static,
{
    if component.is_hidden() {
        return false;
    }
    let position = position(evt);
    let captured_drag = ctx.pass.captured && is_drag(evt);
    let rect = *component.rect();
    if !reaches(&rect, position, captured_drag, ctx.pass.claimed) {
        return false;
    }
    let interactive = matches!(refresh_of(component), Refresh::Interactive);
    let owner = Owner::of(component);
    ctx.owner = Some(owner);
    ctx.interactive = interactive;
    if component.dispatch_children(evt, ctx).await {
        return true;
    }
    if position.is_some() && !captured_drag {
        ctx.pass.claimed = true;
    }
    ctx.owner = Some(owner);
    ctx.interactive = interactive;
    let handled = component.handle_event(evt, ctx).await;
    if captured_drag && handled {
        ctx.pass.claimed = true;
    }
    handled
}

/// Renders the components of a subtree that overlap `clip`, depth first in
/// declaration order.
///
/// Each component draws inside its own rectangle. A component that does not
/// overlap `clip` is skipped, but its children are still visited, since a child
/// may lie outside its parent's rectangle. Hidden components and their subtrees
/// are skipped too. Framebuffer drawing is clipped to `clip` while the subtree
/// renders and the previous clip is restored afterwards.
///
/// Rendering starts at the last component, in paint order, that is
/// [`Component::opaque`] and contains `clip`: whatever is painted before it is
/// covered inside `clip`. A slider drag therefore repaints the slider and what
/// lies on top of it, not the panel behind it.
#[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(rect = ?node.rect(), clip = ?clip)))]
pub fn render_tree(node: &dyn AnyComponent, context: &mut AppContext, clip: &Rectangle) {
    if node.is_hidden() {
        return;
    }
    let mut index = 0;
    let mut first = 0;
    find_cover(node, clip, &mut index, &mut first);
    let previous = context.framebuffer_with_dpi().0.clip();
    context.framebuffer_with_dpi().0.set_clip(Some(*clip));
    render_from(node, context, clip, &mut 0, first);
    context.framebuffer_with_dpi().0.set_clip(previous);
}

/// Records in `first` the paint-order index of the last opaque component whose
/// rectangle contains `clip`. Hidden nodes take no index, so the two walks agree.
fn find_cover(node: &dyn AnyComponent, clip: &Rectangle, index: &mut usize, first: &mut usize) {
    if node.is_hidden() {
        return;
    }
    if node.opaque() && node.rect().contains(clip) {
        *first = *index;
    }
    *index += 1;
    node.for_each_child_ref(&mut |child| find_cover(child, clip, index, first));
}

/// Renders, in paint order, the components from index `first` on that overlap `clip`.
fn render_from(
    node: &dyn AnyComponent,
    context: &mut AppContext,
    clip: &Rectangle,
    index: &mut usize,
    first: usize,
) {
    if node.is_hidden() {
        return;
    }
    if *index >= first && node.rect().overlaps(clip) {
        node.render(context);
    }
    *index += 1;
    node.for_each_child_ref(&mut |child| render_from(child, context, clip, index, first));
}

/// Whether a component or one of its descendants keeps the pointer during a drag.
/// Hidden components and their subtrees capture nothing.
fn pointer_captured(node: &dyn AnyComponent) -> bool {
    if node.is_hidden() {
        return false;
    }
    let mut captured = node.captures_pointer();
    node.for_each_child_ref(&mut |child| captured |= pointer_captured(child));
    captured
}

#[cfg(test)]
pub(super) const KOBO_SCREENS: [(i32, i32); 7] = [
    (758, 1024),
    (600, 800),
    (1080, 1440),
    (1072, 1448),
    (1404, 1872),
    (1440, 1920),
    (1264, 1680),
];

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use taffy::{Dimension, Size, Style};

    use super::*;
    use crate::color::{BLACK, WHITE};
    use crate::context::test_helpers::create_test_context;
    use crate::device::DeviceHardware as _;
    use crate::gesture::GestureEvent;

    type Log = std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>;

    #[derive(Component)]
    struct Painter {
        #[rect]
        rect: LaidOut,
    }

    impl Component for Painter {
        type Output = Infallible;

        async fn handle_event(&mut self, _evt: &Event, ctx: &mut Ctx<Infallible>) -> bool {
            ctx.request_paint(UpdateMode::Gui);
            false
        }

        fn render(&self, context: &mut AppContext) {
            let (fb, _) = context.framebuffer_with_dpi();
            fb.draw_rectangle(&self.rect, BLACK);
        }
    }

    #[tokio::test]
    async fn request_paint_records_the_owner_rectangle() {
        let rect = Rectangle::new(Point::new(10, 20), Point::new(110, 70));
        let mut painter = Painter {
            rect: LaidOut::at(rect),
        };
        let mut ctx = Ctx::new();

        dispatch(&mut painter, &Event::Focus(None), &mut ctx).await;

        assert_eq!(
            ctx.pass.paints,
            vec![Paint {
                rect,
                mode: UpdateMode::Gui,
                wait: true,
            }]
        );
    }

    #[derive(Component)]
    struct Trigger {
        #[rect]
        rect: LaidOut,
    }

    impl Component for Trigger {
        type Output = ();

        async fn handle_event(&mut self, _evt: &Event, ctx: &mut Ctx<()>) -> bool {
            ctx.emit(());
            false
        }
    }

    #[derive(Component)]
    #[component(output = ())]
    struct HandlerOwner {
        #[rect]
        rect: LaidOut,
        #[child(on = Self::on_child)]
        child: Trigger,
    }

    impl HandlerOwner {
        async fn on_child(&mut self, _: (), ctx: &mut Ctx<()>) {
            ctx.request_paint(UpdateMode::Gui);
        }
    }

    #[tokio::test]
    async fn request_paint_in_a_handler_records_the_owners_rectangle() {
        let owner_rect = Rectangle::new(Point::new(10, 20), Point::new(110, 70));
        let child_rect = Rectangle::new(Point::new(20, 30), Point::new(40, 50));
        let mut owner = HandlerOwner {
            rect: LaidOut::at(owner_rect),
            child: Trigger {
                rect: LaidOut::at(child_rect),
            },
        };
        let mut ctx = Ctx::new();

        dispatch(&mut owner, &Event::Focus(None), &mut ctx).await;

        assert_eq!(
            ctx.pass.paints,
            vec![Paint {
                rect: owner_rect,
                mode: UpdateMode::Gui,
                wait: true,
            }]
        );
    }

    #[derive(Component)]
    #[component(interactive, output = ())]
    struct Dial {
        #[rect]
        rect: LaidOut,
    }

    #[derive(Component)]
    struct Hand {
        #[rect]
        rect: LaidOut,
    }

    impl Component for Hand {
        type Output = ();

        fn refresh(&self) -> Refresh {
            Refresh::Interactive
        }
    }

    fn sample_rect() -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(10, 10))
    }

    #[test]
    fn derived_attribute_declares_interactive_refresh() {
        let dial = Dial {
            rect: LaidOut::at(sample_rect()),
        };
        assert_eq!(<Dial as AnyComponent>::refresh(&dial), Refresh::Interactive);
    }

    #[test]
    fn component_override_declares_interactive_refresh() {
        let hand = Hand {
            rect: LaidOut::at(sample_rect()),
        };
        assert_eq!(<Hand as AnyComponent>::refresh(&hand), Refresh::Interactive);
    }

    #[test]
    fn undeclared_component_keeps_the_static_refresh() {
        let painter = Painter {
            rect: LaidOut::at(sample_rect()),
        };
        assert_eq!(
            <Painter as AnyComponent>::refresh(&painter),
            Refresh::Static
        );
    }

    #[derive(Component)]
    struct Hooked {
        #[rect]
        rect: LaidOut,
    }

    impl Component for Hooked {
        type Output = ();

        fn laid_out(&mut self, _context: &mut AppContext) -> bool {
            true
        }
    }

    #[tokio::test]
    async fn laid_out_is_forwarded_by_the_blanket_impl() {
        let mut context = create_test_context().await;
        let mut hooked = Hooked {
            rect: LaidOut::at(sample_rect()),
        };
        let mut quiet = Painter {
            rect: LaidOut::at(sample_rect()),
        };

        assert!(<Hooked as AnyComponent>::laid_out(
            &mut hooked,
            &mut context
        ));
        assert!(!<Painter as AnyComponent>::laid_out(
            &mut quiet,
            &mut context
        ));
    }

    #[test]
    fn place_writes_the_rectangle_that_rect_reads() {
        let mut dial = Dial {
            rect: LaidOut::default(),
        };
        <Dial as AnyComponent>::place(&mut dial, sample_rect(), layout::placement());
        assert_eq!(*<Dial as AnyComponent>::rect(&dial), sample_rect());
    }

    #[tokio::test]
    async fn render_tree_under_a_small_clip_leaves_outside_pixels_untouched() {
        let mut context = create_test_context().await;
        let rect = Rectangle::new(Point::new(10, 10), Point::new(110, 90));
        let painter = Painter {
            rect: LaidOut::at(rect),
        };
        let clip = rect![20, 20, 60, 50];

        render_tree(&painter, &mut context, &clip);

        assert_eq!(context.framebuffer_with_dpi().0.clip(), None);
        assert_eq!(context.device.framebuffer().get_pixel(20, 20), BLACK);
        assert_eq!(context.device.framebuffer().get_pixel(59, 49), BLACK);
        assert_eq!(context.device.framebuffer().get_pixel(19, 20), WHITE);
        assert_eq!(context.device.framebuffer().get_pixel(60, 20), WHITE);
        assert_eq!(context.device.framebuffer().get_pixel(20, 19), WHITE);
        assert_eq!(context.device.framebuffer().get_pixel(20, 50), WHITE);
    }

    struct Layer {
        rect: LaidOut,
        name: &'static str,
        opaque: bool,
        log: Log,
        children: Vec<Layer>,
    }

    impl Component for Layer {
        type Output = Infallible;

        fn render(&self, _context: &mut AppContext) {
            self.log.borrow_mut().push(self.name);
        }

        fn opaque(&self) -> bool {
            self.opaque
        }
    }

    impl Children for Layer {
        fn rect(&self) -> &Rectangle {
            self.rect.get()
        }

        fn place(&mut self, rect: Rectangle, placement: Placement) {
            self.rect.set(rect, placement);
        }

        fn is_hidden(&self) -> bool {
            self.rect.is_hidden()
        }

        fn for_each_child(&mut self, f: &mut dyn FnMut(&mut dyn AnyComponent)) {
            for child in &mut self.children {
                f(child);
            }
        }

        fn for_each_child_ref<'a>(&'a self, f: &mut dyn FnMut(&'a dyn AnyComponent)) {
            for child in &self.children {
                f(child);
            }
        }

        async fn dispatch_children(&mut self, _evt: &Event, _ctx: &mut Ctx<Self::Output>) -> bool {
            false
        }
    }

    #[tokio::test]
    async fn a_repaint_inside_an_opaque_component_skips_what_it_covers() {
        let mut context = create_test_context().await;
        let log = Log::default();
        let layer = |name, rect, opaque, children: Vec<Layer>| Layer {
            rect: LaidOut::at(rect),
            name,
            opaque,
            log: log.clone(),
            children,
        };
        let slider = rect![0, 100, 300, 200];
        let panel = layer(
            "panel",
            rect![0, 0, 300, 400],
            false,
            vec![
                layer("title", rect![0, 0, 300, 50], false, Vec::new()),
                layer(
                    "slider",
                    slider,
                    true,
                    vec![layer("knob", rect![100, 120, 150, 170], false, Vec::new())],
                ),
                layer("overlay", rect![0, 150, 300, 250], false, Vec::new()),
            ],
        );

        render_tree(&panel, &mut context, &rect![50, 110, 250, 190]);
        assert_eq!(*log.borrow(), vec!["slider", "knob", "overlay"]);

        log.borrow_mut().clear();
        render_tree(&panel, &mut context, &rect![0, 0, 300, 400]);
        assert_eq!(
            *log.borrow(),
            vec!["panel", "title", "slider", "knob", "overlay"]
        );
    }

    #[derive(Component)]
    struct Mark {
        #[rect]
        rect: LaidOut,
        name: &'static str,
        events: Log,
        renders: Log,
    }

    impl Component for Mark {
        type Output = Infallible;

        fn render(&self, _context: &mut AppContext) {
            self.renders.borrow_mut().push(self.name);
        }

        async fn handle_event(&mut self, _evt: &Event, _ctx: &mut Ctx<Infallible>) -> bool {
            self.events.borrow_mut().push(self.name);
            false
        }
    }

    #[derive(Component)]
    struct Reversed {
        #[rect]
        rect: LaidOut,
        #[child]
        first: Mark,
        #[child]
        second: Mark,
    }

    impl Component for Reversed {
        type Output = Infallible;

        fn layout(&self) -> Node<'_> {
            Node::group([node(&self.second), node(&self.first)])
        }
    }

    #[tokio::test]
    async fn layout_order_does_not_change_paint_or_input_order() {
        let mut context = create_test_context().await;
        let events = Log::default();
        let renders = Log::default();
        let mark = |name| Mark {
            rect: LaidOut::at(rect![0, 0, 100, 100]),
            name,
            events: events.clone(),
            renders: renders.clone(),
        };
        let bounds = rect![0, 0, 100, 100];
        let mut root = Reversed {
            rect: LaidOut::at(bounds),
            first: mark("first"),
            second: mark("second"),
        };

        render_tree(&root, &mut context, &bounds);
        assert_eq!(*renders.borrow(), vec!["first", "second"]);

        dispatch(&mut root, &Event::Focus(None), &mut Ctx::new()).await;
        assert_eq!(*events.borrow(), vec!["second", "first"]);
    }

    #[derive(Component)]
    struct Probe {
        #[rect]
        rect: LaidOut,
        events: Log,
        hooks: Log,
        renders: Log,
    }

    impl Component for Probe {
        type Output = Infallible;

        fn style(&self) -> Style {
            Style {
                size: Size {
                    width: Dimension::length(20.0),
                    height: Dimension::length(10.0),
                },
                ..Style::default()
            }
        }

        fn captures_pointer(&self) -> bool {
            true
        }

        fn laid_out(&mut self, _context: &mut AppContext) -> bool {
            self.hooks.borrow_mut().push("probe");
            false
        }

        fn render(&self, _context: &mut AppContext) {
            self.renders.borrow_mut().push("probe");
        }

        async fn handle_event(&mut self, _evt: &Event, _ctx: &mut Ctx<Infallible>) -> bool {
            self.events.borrow_mut().push("probe");
            false
        }
    }

    #[derive(Component)]
    struct Branch {
        #[rect]
        rect: LaidOut,
        events: Log,
        hooks: Log,
        renders: Log,
        #[child]
        probe: Probe,
    }

    impl Component for Branch {
        type Output = Infallible;

        fn style(&self) -> Style {
            Style {
                size: Size {
                    width: Dimension::length(100.0),
                    height: Dimension::length(50.0),
                },
                ..Style::default()
            }
        }

        fn captures_pointer(&self) -> bool {
            true
        }

        fn laid_out(&mut self, _context: &mut AppContext) -> bool {
            self.hooks.borrow_mut().push("branch");
            false
        }

        fn render(&self, _context: &mut AppContext) {
            self.renders.borrow_mut().push("branch");
        }

        async fn handle_event(&mut self, _evt: &Event, _ctx: &mut Ctx<Infallible>) -> bool {
            self.events.borrow_mut().push("branch");
            false
        }
    }

    #[derive(Component)]
    struct Host {
        #[rect]
        rect: LaidOut,
        show: bool,
        #[child]
        branch: Branch,
        renders: Log,
    }

    impl Component for Host {
        type Output = Infallible;

        fn layout(&self) -> Node<'_> {
            if self.show {
                node(&self.branch)
            } else {
                hidden(&self.branch)
            }
        }

        fn render(&self, _context: &mut AppContext) {
            self.renders.borrow_mut().push("host");
        }
    }

    #[tokio::test]
    async fn hidden_subtrees_are_skipped_and_can_reappear() {
        let mut context = create_test_context().await;
        let events = Log::default();
        let hooks = Log::default();
        let renders = Log::default();
        let mut host = Host {
            rect: LaidOut::default(),
            show: true,
            branch: Branch {
                rect: LaidOut::default(),
                events: events.clone(),
                hooks: hooks.clone(),
                renders: renders.clone(),
                probe: Probe {
                    rect: LaidOut::default(),
                    events: events.clone(),
                    hooks: hooks.clone(),
                    renders: renders.clone(),
                },
            },
            renders,
        };
        let bounds = rect![0, 0, 600, 800];
        let broadcast = Event::Focus(None);

        layout::Layout::new()
            .compute(&mut host, bounds, &mut context)
            .expect("layout");

        assert!(!Children::is_hidden(&host.branch));
        assert!(Children::rect(&host.branch).width() > 0);
        assert!(!Children::is_hidden(&host.branch.probe));
        assert!(Children::rect(&host.branch.probe).width() > 0);
        assert!(pointer_captured(&host));
        assert_eq!(*hooks.borrow(), vec!["branch", "probe"]);

        render_tree(&host, &mut context, &bounds);
        assert_eq!(*host.renders.borrow(), vec!["host", "branch", "probe"]);
        dispatch(&mut host, &broadcast, &mut Ctx::new()).await;
        assert_eq!(*events.borrow(), vec!["probe", "branch"]);

        host.renders.borrow_mut().clear();
        events.borrow_mut().clear();
        hooks.borrow_mut().clear();
        host.show = false;
        layout::Layout::new()
            .compute(&mut host, bounds, &mut context)
            .expect("layout");

        assert!(Children::is_hidden(&host.branch));
        assert_eq!(*Children::rect(&host.branch), Rectangle::default());
        assert!(Children::is_hidden(&host.branch.probe));
        assert_eq!(*Children::rect(&host.branch.probe), Rectangle::default());
        assert!(!pointer_captured(&host));
        assert!(!dispatch(&mut host, &broadcast, &mut Ctx::new()).await);
        let tap = Event::Gesture(GestureEvent::Tap(Point::new(10, 10)));
        assert!(!dispatch(&mut host, &tap, &mut Ctx::new()).await);
        assert!(events.borrow().is_empty());
        assert!(hooks.borrow().is_empty());

        render_tree(&host, &mut context, &bounds);
        assert_eq!(*host.renders.borrow(), vec!["host"]);

        host.renders.borrow_mut().clear();
        events.borrow_mut().clear();
        hooks.borrow_mut().clear();
        host.show = true;
        layout::Layout::new()
            .compute(&mut host, bounds, &mut context)
            .expect("layout");

        assert!(!Children::is_hidden(&host.branch));
        assert!(Children::rect(&host.branch).width() > 0);
        assert!(!Children::is_hidden(&host.branch.probe));
        assert!(Children::rect(&host.branch.probe).width() > 0);
        assert!(pointer_captured(&host));
        assert_eq!(*hooks.borrow(), vec!["branch", "probe"]);

        dispatch(&mut host, &broadcast, &mut Ctx::new()).await;
        assert_eq!(*events.borrow(), vec!["probe", "branch"]);
        render_tree(&host, &mut context, &bounds);
        assert_eq!(*host.renders.borrow(), vec!["host", "branch", "probe"]);
    }
}
