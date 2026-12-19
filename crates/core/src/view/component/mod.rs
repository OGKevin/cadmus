//! Components are typed view nodes: a [`Component`] holds state and handles
//! events, and a `#[derive(Component)]` struct with `#[child]` and `#[rect]`
//! fields implements [`Children`], which visits and dispatches its children.
//! `#[component(message = M)]` also implements [`Component`] with message type
//! `M`; a `#[style]` field supplies [`Component::style`] by cloning it. Children
//! of another message type are boxed as a [`DynComponent`], or wrapped in an
//! [`Element`], which lets a reusable container hold children of any concrete
//! type that share its message type.
//!
//! [`LegacyAdapter`] embeds a component tree in the legacy [`View`] tree. It
//! solves the layout with taffy and routes events by hit-testing.
//!
//! # Who writes a rectangle
//!
//! Taffy owns placement. `Layout::compute` is the only writer: it walks the
//! solved tree and calls [`AnyComponent::place`] with a [`Placement`], a token
//! only the layout module can build. Components and views only read rectangles
//! ([`Children::rect`], [`LaidOut::get`]) and ask for a relayout:
//! [`Ctx::mark_layout_dirty`], `LegacyAdapter::relayout` or
//! `LegacyAdapter::resize`, or a [`Component::laid_out`] that returns true.
//!
//! Why: a rectangle written by hand would be overwritten by the next relayout,
//! and it would desync a child from its parent, whose position taffy derives
//! from the parent's style.
//!
//! How it is enforced: [`Placement`] has a private field, so only the layout
//! module can construct one, and [`LaidOut`] sets its rectangle only through
//! a `Placement`. The `#[rect]` field of a derived component is a `LaidOut`,
//! so a stray write is a compile error.
//!
//! The legacy exception: `View::rect_mut` stays on legacy views until the new
//! top-level View type replaces the legacy trait.
//! A view that owns a [`LegacyAdapter`] returns its footprint, the area it
//! draws, from both `rect` and `rect_mut`, and moves through `resize`, never by
//! writing a component's rectangle.
//!
//! [`View`]: crate::view::View

use std::pin::Pin;

use taffy::{AvailableSpace, Size, Style};

use crate::device::AppContext;
use crate::framebuffer::UpdateMode;
use crate::geom::{Point, Rectangle};
use crate::view::{Bus, Event};

pub use cadmus_macros::Component;

mod button;
mod element;
mod frame;
mod icon;
mod label;
mod layout;
mod legacy_adapter;
mod paged;
mod preset;
mod slider;
mod spacer;
mod stack;
mod title_bar;

pub use button::{Button, Content};
pub use element::Element;
pub use frame::Frame;
pub use icon::Icon;
pub use label::Label;
pub use layout::{LaidOut, Placement};
pub use legacy_adapter::LegacyAdapter;
pub use paged::Paged;
pub use preset::{Preset, PresetsList, PresetsMessage};
pub use slider::{Changed, Slider};
pub use slider::{SliderWithButtons, SliderWithButtonsMessage};
pub use spacer::Spacer;
pub use stack::Stack;
pub use title_bar::TitleBar;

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
/// # Messages and events
///
/// A [`Component::Message`] is private to one parent and its children. A child
/// emits it with [`Ctx::emit`]. The framework delivers it to the *parent's*
/// [`Component::update`], and to nobody else: it never reaches the legacy bus,
/// the hub or a sibling. Use a message when the information only matters to
/// the component that owns the child: a slider's plus and minus buttons, or
/// closing an overlay the parent owns.
///
/// A global [`Event`] is for what the rest of the application has to see:
/// input from the device, a gesture, a setting that changed, a request to open
/// another screen. Components do not add variants for private messages. The two
/// meet only at the [`LegacyAdapter`] boundary, where a mapper turns the root
/// component's outgoing messages into events, or where the legacy view that owns
/// the adapter handles the messages itself.
///
/// Two kinds of children exist:
///
/// - A leaf widget is generic over the parent's message type, such as
///   `Button<M>`. It emits the `M` it was given, and the parent's `update`
///   receives it as is.
/// - A composite child has its own `Message`. Mark it with
///   `#[child(map = Parent::Variant)]` and the derive maps each message it emits
///   into the parent's `Message` before calling the parent's `update`. A
///   mapping that does not type-check is a compile error.
///
/// A message that `update` emits with [`Ctx::emit`] goes one level up, to the
/// parent of this component, or to the adapter's mapper at the root.
pub trait Component {
    /// Messages that the component emits to its parent or to the application,
    /// and that its children's messages are mapped into.
    type Message;

    /// Handles an event. Returns `true` when the event is consumed.
    ///
    /// Defaults to `false`, so a component that ignores events does not
    /// override it.
    fn handle_event(
        &mut self,
        _evt: &Event,
        _ctx: &mut Ctx<Self::Message>,
    ) -> impl Future<Output = bool> {
        std::future::ready(false)
    }

    /// Handles a message that a child emitted, after the child handled the event.
    ///
    /// Messages emitted through `ctx` go to this component's own parent.
    ///
    /// Defaults to forwarding the message upward with `ctx.emit(msg)`. A
    /// container that only places its children, such as a stack or a frame,
    /// does not override it, so the messages of its children reach the component
    /// that interprets them instead of being dropped on the way. A component that
    /// consumes a message, or converts it into a message of its own, overrides
    /// this.
    fn update(&mut self, msg: Self::Message, ctx: &mut Ctx<Self::Message>) {
        ctx.emit(msg);
    }

    /// Renders the component inside its own rectangle, the one the layout pass
    /// last wrote into its `#[rect]` field. Draws only itself. The framework
    /// renders the children after it, in declaration order. Defaults to drawing
    /// nothing, for a component that only lays out children or routes messages.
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

/// Dispatch state that crosses a [`DynComponent`] and an [`Element`] boundary
/// with the event. [`Ctx::child`] moves it into a child's context and
/// [`Ctx::absorb`] moves it back, so one `Pass` accumulates over the whole
/// dispatch of one event.
#[derive(Default)]
pub struct Pass {
    /// Whether a component already claimed the positional event. Set by
    /// [`dispatch`] when the children of a component declined a positional event
    /// and the component is about to handle it itself. Every node dispatched
    /// afterwards reads it and skips the positional event.
    claimed: bool,
    /// Whether some component of the tree holds the pointer, see
    /// [`Component::captures_pointer`]. Written once per event by
    /// `LegacyAdapter::dispatch`, before the dispatch starts; read by
    /// [`dispatch`] and [`Element::dispatch`] to let a finger motion or release
    /// pass the hit test.
    captured: bool,
    /// Whether a component changed its style or children. Written by
    /// [`Ctx::mark_layout_dirty`]; read by `LegacyAdapter::dispatch`, which
    /// relayouts after the dispatch.
    layout_dirty: bool,
    /// The repaints requested during the dispatch. Written by
    /// [`Ctx::request_paint`]; read by `LegacyAdapter::dispatch`, which queues
    /// them as render data.
    paints: Vec<Paint>,
    /// The rectangles of interactive repaints, to flash once input goes quiet.
    /// Written by [`Ctx::request_paint`] for an interactive component; read by
    /// `LegacyAdapter::dispatch`, which schedules the flash.
    flashes: Vec<Rectangle>,
}

/// Per-event context. Collects messages, events, paint requests and layout
/// dirtiness for one dispatch.
///
/// Each component gets its own `Ctx` for the messages it emits, but the dispatch
/// state in [`Pass`] is shared through the whole dispatch: the parent hands it to
/// the child's context with [`Ctx::child`] and takes it back with [`Ctx::absorb`].
pub struct Ctx<M> {
    /// The messages emitted during this dispatch, in order. Written by
    /// [`Ctx::emit`]; read by the parent that routes them into its `update`, or at
    /// the root by `LegacyAdapter`, which maps them to events.
    messages: Vec<M>,
    /// The events for the rest of the application. Filled by [`Ctx::absorb`] and
    /// by a [`DynComponent`] child that flushes through
    /// [`Ctx::pass_and_events_mut`]; read by [`Ctx::finish`] and [`Ctx::flush`],
    /// which move them onto the bus.
    events: Bus,
    /// The dispatch state shared with every child context, see [`Pass`].
    pass: Pass,
    /// The rectangle that [`Ctx::request_paint`] repaints: the component that is
    /// handling the event, or the parent whose `update` runs. Written by
    /// [`dispatch`] and [`Ctx::child`]; read by [`Ctx::request_paint`]. `None`
    /// outside a dispatch.
    owner: Option<Rectangle>,
    /// Whether the component that owns this context repaints interactively, see
    /// [`Refresh::Interactive`]. Written by [`dispatch`] from the component's
    /// refresh and copied by [`Ctx::child`]; read by [`Ctx::request_paint`].
    interactive: bool,
}

impl<M> Ctx<M> {
    pub fn new() -> Self {
        Self::with_pass(Pass::default())
    }

    fn with_pass(pass: Pass) -> Self {
        Self {
            messages: Vec::new(),
            events: Bus::new(),
            pass,
            owner: None,
            interactive: false,
        }
    }

    pub fn emit(&mut self, message: M) {
        self.messages.push(message);
    }

    /// Requests a repaint of the component that is handling the event, and holds
    /// the redraw back until any unfinished e-ink refresh that overlaps the
    /// component's rectangle has completed. A component declared
    /// [`Refresh::Interactive`] repaints without waiting instead, in
    /// `UpdateMode::FastMono`, and its flash follows once input goes quiet; the
    /// requested mode is then not used. Outside a dispatch there is no component
    /// rectangle to paint, so the request is dropped.
    pub fn request_paint(&mut self, mode: UpdateMode) {
        if let Some(rect) = self.owner {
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

    /// Marks the component tree's layout as stale. The adapter relayouts after dispatch.
    pub fn mark_layout_dirty(&mut self) {
        self.pass.layout_dirty = true;
    }

    /// Splits the context for a [`DynComponent`] that dispatches its own subtree.
    pub fn pass_and_events_mut(&mut self) -> (&mut Pass, &mut Bus) {
        (&mut self.pass, &mut self.events)
    }

    /// A context for a typed child. The child shares this context's dispatch
    /// state, while its messages stay separate. `owner` is the rectangle that
    /// paint requests from the parent's `update` target. Give the context back to
    /// [`Ctx::absorb`].
    #[doc(hidden)]
    pub fn child<N>(&mut self, owner: Rectangle) -> Ctx<N> {
        Ctx {
            messages: Vec::new(),
            events: Bus::new(),
            pass: std::mem::take(&mut self.pass),
            owner: Some(owner),
            interactive: self.interactive,
        }
    }

    /// Takes back the dispatch state and events of a child context and returns
    /// the messages the child emitted.
    #[doc(hidden)]
    pub fn absorb<N>(&mut self, child: Ctx<N>) -> Vec<N> {
        self.pass = child.pass;
        self.events.extend(child.events);
        child.messages
    }

    fn flush<F>(self, bus: &mut Bus, mapper: F) -> Pass
    where
        F: Fn(M) -> Option<Event>,
    {
        for message in self.messages {
            if let Some(event) = mapper(message) {
                bus.push_back(event);
            }
        }
        bus.extend(self.events);
        self.pass
    }

    /// Pushes this context's events onto `bus` and returns the messages that
    /// were emitted, unmapped, together with the dispatch state.
    fn finish(self, bus: &mut Bus) -> (Vec<M>, Pass) {
        bus.extend(self.events);
        (self.messages, self.pass)
    }
}

impl<M> Default for Ctx<M> {
    fn default() -> Self {
        Self::new()
    }
}

/// Visits and dispatches the child components of a component.
pub trait Children<M> {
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

    fn for_each_child(&mut self, f: &mut dyn FnMut(&mut dyn AnyComponent));

    fn for_each_child_ref(&self, f: &mut dyn FnMut(&dyn AnyComponent));

    fn dispatch_children(&mut self, evt: &Event, ctx: &mut Ctx<M>) -> impl Future<Output = bool>;

    /// The refresh declared with `#[component(interactive)]`. Defaults to [`Refresh::Static`].
    fn declared_refresh(&self) -> Refresh {
        Refresh::Static
    }
}

/// A dyn-compatible view of a component for the layout pass.
pub trait AnyComponent {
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

    fn for_each_child_ref(&self, f: &mut dyn FnMut(&dyn AnyComponent));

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
    C: Component + Children<<C as Component>::Message>,
{
    fn for_each_child(&mut self, f: &mut dyn FnMut(&mut dyn AnyComponent)) {
        <C as Children<<C as Component>::Message>>::for_each_child(self, f);
    }

    fn rect(&self) -> &Rectangle {
        <C as Children<<C as Component>::Message>>::rect(self)
    }

    fn place(&mut self, rect: Rectangle, placement: Placement) {
        <C as Children<<C as Component>::Message>>::place(self, rect, placement);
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

    fn for_each_child_ref(&self, f: &mut dyn FnMut(&dyn AnyComponent)) {
        <C as Children<<C as Component>::Message>>::for_each_child_ref(self, f);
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
    C: Component + Children<<C as Component>::Message>,
{
    let declared = <C as Children<<C as Component>::Message>>::declared_refresh(component);
    let own = <C as Component>::refresh(component);
    if declared == Refresh::Interactive || own == Refresh::Interactive {
        Refresh::Interactive
    } else {
        Refresh::Static
    }
}

/// A child whose messages are mapped to app-level events. Built with [`boxed`].
pub trait DynComponent: AnyComponent {
    fn handle_event_dyn<'a>(
        &'a mut self,
        evt: &'a Event,
        pass: &'a mut Pass,
        events: &'a mut Bus,
    ) -> Pin<Box<dyn Future<Output = bool> + 'a>>;
}

struct Boxed<C, F> {
    component: C,
    mapper: F,
}

impl<C, F> AnyComponent for Boxed<C, F>
where
    C: Component + Children<<C as Component>::Message>,
{
    fn for_each_child(&mut self, f: &mut dyn FnMut(&mut dyn AnyComponent)) {
        <C as Children<<C as Component>::Message>>::for_each_child(&mut self.component, f);
    }

    fn for_each_child_ref(&self, f: &mut dyn FnMut(&dyn AnyComponent)) {
        <C as Children<<C as Component>::Message>>::for_each_child_ref(&self.component, f);
    }

    fn rect(&self) -> &Rectangle {
        <C as Children<<C as Component>::Message>>::rect(&self.component)
    }

    fn place(&mut self, rect: Rectangle, placement: Placement) {
        <C as Children<<C as Component>::Message>>::place(&mut self.component, rect, placement);
    }

    fn style(&self) -> Style {
        <C as Component>::style(&self.component)
    }

    fn measure(
        &self,
        context: &mut AppContext,
        known: Size<Option<f32>>,
        available: Size<AvailableSpace>,
    ) -> Option<Size<f32>> {
        <C as Component>::measure(&self.component, context, known, available)
    }

    fn render(&self, context: &mut AppContext) {
        <C as Component>::render(&self.component, context);
    }

    fn captures_pointer(&self) -> bool {
        <C as Component>::captures_pointer(&self.component)
    }

    fn refresh(&self) -> Refresh {
        refresh_of(&self.component)
    }

    fn laid_out(&mut self, context: &mut AppContext) -> bool {
        <C as Component>::laid_out(&mut self.component, context)
    }

    fn opaque(&self) -> bool {
        <C as Component>::opaque(&self.component)
    }
}

impl<C, F> DynComponent for Boxed<C, F>
where
    C: Component + Children<<C as Component>::Message> + 'static,
    F: Fn(<C as Component>::Message) -> Option<Event> + 'static,
{
    fn handle_event_dyn<'a>(
        &'a mut self,
        evt: &'a Event,
        pass: &'a mut Pass,
        events: &'a mut Bus,
    ) -> Pin<Box<dyn Future<Output = bool> + 'a>> {
        Box::pin(async move {
            let mut ctx = Ctx::with_pass(std::mem::take(pass));
            let handled = dispatch(&mut self.component, evt, &mut ctx).await;
            *pass = ctx.flush(events, &self.mapper);
            handled
        })
    }
}

/// Boxes a component as a child whose messages become app-level events.
/// `mapper` returns `None` for messages that need no event.
pub fn boxed<C, F>(component: C, mapper: F) -> Box<dyn DynComponent>
where
    C: Component + Children<<C as Component>::Message> + 'static,
    F: Fn(<C as Component>::Message) -> Option<Event> + 'static,
{
    Box::new(Boxed { component, mapper })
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
/// siblings after it. Other events are offered to every node in turn.
#[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(event = ?evt), ret))]
pub async fn dispatch<C>(
    component: &mut C,
    evt: &Event,
    ctx: &mut Ctx<<C as Component>::Message>,
) -> bool
where
    C: Component + Children<<C as Component>::Message>,
{
    let position = position(evt);
    let captured_drag = ctx.pass.captured && is_drag(evt);
    let rect = *<C as Children<<C as Component>::Message>>::rect(component);
    if !reaches(&rect, position, captured_drag, ctx.pass.claimed) {
        return false;
    }
    let interactive = matches!(refresh_of(component), Refresh::Interactive);
    ctx.interactive = interactive;
    if component.dispatch_children(evt, ctx).await {
        return true;
    }
    if position.is_some() && !captured_drag {
        ctx.pass.claimed = true;
    }
    ctx.owner = Some(rect);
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
/// may lie outside its parent's rectangle. Framebuffer drawing is clipped to
/// `clip` while the subtree renders and the previous clip is restored
/// afterwards.
///
/// Rendering starts at the last component, in paint order, that is
/// [`Component::opaque`] and contains `clip`: whatever is painted before it is
/// covered inside `clip`. A slider drag therefore repaints the slider and what
/// lies on top of it, not the panel behind it.
#[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all, fields(rect = ?node.rect(), clip = ?clip)))]
pub fn render_tree(node: &dyn AnyComponent, context: &mut AppContext, clip: &Rectangle) {
    let mut index = 0;
    let mut first = 0;
    find_cover(node, clip, &mut index, &mut first);
    let previous = context.framebuffer_with_dpi().0.clip();
    context.framebuffer_with_dpi().0.set_clip(Some(*clip));
    render_from(node, context, clip, &mut 0, first);
    context.framebuffer_with_dpi().0.set_clip(previous);
}

/// Records in `first` the paint-order index of the last opaque component whose
/// rectangle contains `clip`.
fn find_cover(node: &dyn AnyComponent, clip: &Rectangle, index: &mut usize, first: &mut usize) {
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
    if *index >= first && node.rect().overlaps(clip) {
        node.render(context);
    }
    *index += 1;
    node.for_each_child_ref(&mut |child| render_from(child, context, clip, index, first));
}

/// Whether a component or one of its descendants keeps the pointer during a drag.
fn pointer_captured(node: &dyn AnyComponent) -> bool {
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
    use super::*;
    use crate::color::{BLACK, WHITE};
    use crate::context::test_helpers::create_test_context;
    use crate::device::DeviceHardware as _;

    struct Painter {
        rect: LaidOut,
    }

    impl Component for Painter {
        type Message = ();

        async fn handle_event(&mut self, _evt: &Event, ctx: &mut Ctx<()>) -> bool {
            ctx.request_paint(UpdateMode::Gui);
            false
        }

        fn render(&self, context: &mut AppContext) {
            let (fb, _) = context.framebuffer_with_dpi();
            fb.draw_rectangle(&self.rect, BLACK);
        }
    }

    impl Children<()> for Painter {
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
    #[component(interactive, message = ())]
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
        type Message = ();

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
        assert_eq!(boxed(dial, |()| None).refresh(), Refresh::Interactive);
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
        type Message = ();

        fn laid_out(&mut self, _context: &mut AppContext) -> bool {
            true
        }
    }

    #[tokio::test]
    async fn laid_out_is_forwarded_by_the_blanket_impl_and_by_boxed() {
        let mut context = crate::context::test_helpers::create_test_context().await;
        let mut hooked = Hooked {
            rect: LaidOut::at(sample_rect()),
        };
        let mut boxed_hooked = boxed(
            Hooked {
                rect: LaidOut::at(sample_rect()),
            },
            |()| None,
        );
        let mut quiet = Painter {
            rect: LaidOut::at(sample_rect()),
        };

        assert!(<Hooked as AnyComponent>::laid_out(
            &mut hooked,
            &mut context
        ));
        assert!(AnyComponent::laid_out(&mut *boxed_hooked, &mut context));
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

    #[derive(Component)]
    struct Layer {
        #[rect]
        rect: LaidOut,
        name: &'static str,
        opaque: bool,
        log: std::rc::Rc<std::cell::RefCell<Vec<&'static str>>>,
        #[child]
        children: Vec<Element<()>>,
    }

    impl Component for Layer {
        type Message = ();

        fn render(&self, _context: &mut AppContext) {
            self.log.borrow_mut().push(self.name);
        }

        fn opaque(&self) -> bool {
            self.opaque
        }
    }

    #[tokio::test]
    async fn a_repaint_inside_an_opaque_component_skips_what_it_covers() {
        let mut context = create_test_context().await;
        let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let layer = |name, rect, opaque, children: Vec<Layer>| Layer {
            rect: LaidOut::at(rect),
            name,
            opaque,
            log: log.clone(),
            children: children.into_iter().map(Element::new).collect(),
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
}
