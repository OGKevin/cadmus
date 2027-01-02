use std::time::{Duration, Instant};

use super::layout::Layout;
use super::{Children, ComponentKey, Ctx, Pass, dispatch, pointer_captured, render_tree};
use crate::device::AppContext;
use crate::framebuffer::UpdateMode;
use crate::geom::Rectangle;
use crate::runtime::Job;
use crate::view::{Bus, Event, Hub, ID_FEEDER, Id, RenderData, RenderQueue, View};

const FLASH_AFTER_QUIET: Duration = Duration::from_millis(400);

/// How many waiting `UpdateMode::Full` (GC16) refreshes run back to back over
/// each merged region once interactive input goes quiet.
///
/// Device testing on a Kobo Libra Colour showed that a single GC16 flash leaves
/// a faint ghost of the slider knob, and that two flashes remove it. An INIT
/// refresh was tested as a cleanup too and excluded. Each flash after the first
/// is queued by the follow-up [`Event::InteractiveSettle`] that the previous
/// flash's step sends, so the flashes never queue together. A later flash's
/// render waits on the earlier flash's framebuffer update while that update is
/// younger than
/// [`MAX_UPDATE_DELAY`](crate::view::MAX_UPDATE_DELAY).
const FLASH_COUNT: u8 = 2;

/// Embeds a component tree in the legacy [`View`] tree.
///
/// "Legacy adapter" is the glossary term for this bridge: a legacy `View` that
/// contains a component tree and speaks the legacy protocol on its behalf. To
/// its legacy parent it is an ordinary leaf `View` with no children. Inside, it
/// owns the root component and the [`Layout`] that places it, and translates
/// legacy calls into component calls.
///
/// Two ways out of the tree exist. An adapter placed in a legacy `children` list
/// maps each root output to a global [`Event`] with the mapper given to
/// [`LegacyAdapter::new`]. A legacy view that owns the adapter as a field calls
/// [`LegacyAdapter::dispatch`] instead and handles the returned outputs itself.
///
/// Resizing relayouts the tree. Dispatch relayouts the whole tree only when a
/// component marked the layout dirty, and only the marked subtrees when components
/// marked their contents dirty. It turns recorded paint requests into
/// [`RenderData`].
pub struct LegacyAdapter<C>
where
    C: Children + 'static,
{
    id: Id,
    rect: Rectangle,
    children: Vec<Box<dyn View>>,
    component: C,
    mapper: Box<dyn Fn(C::Output) -> Option<Event>>,
    layout: Layout,
    pending_flash: Vec<Rectangle>,
    flashing: Vec<Rectangle>,
    flashes_left: u8,
    flash_generation: u64,
    flash: Option<Job>,
}

impl<C> LegacyAdapter<C>
where
    C: Children + 'static,
{
    /// Wraps `component` so it can live in the legacy tree at `rect`.
    ///
    /// `mapper` turns each output the root component reports into a global
    /// [`Event`] pushed onto the legacy bus; returning `None` drops the
    /// output. The component is not laid out yet: call
    /// [`LegacyAdapter::laid_out`], or let the first `resize` do it.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(rect = ?rect)))]
    pub fn new(
        component: C,
        rect: Rectangle,
        mapper: impl Fn(C::Output) -> Option<Event> + 'static,
    ) -> Self {
        Self {
            id: ID_FEEDER.next(),
            rect,
            children: Vec::new(),
            component,
            mapper: Box::new(mapper),
            layout: Layout::new(),
            pending_flash: Vec::new(),
            flashing: Vec::new(),
            flashes_left: 0,
            flash_generation: 0,
            flash: None,
        }
    }

    /// Lays the component tree out inside the adapter's rectangle and returns the
    /// adapter, so a builder chain yields an adapter that is ready to draw.
    pub fn laid_out(mut self, context: &mut AppContext) -> Self {
        self.relayout(context);
        self
    }

    /// The root component, for reading its state.
    pub fn component(&self) -> &C {
        &self.component
    }

    /// The root component, for changes made outside a dispatch.
    ///
    /// The caller follows up with [`LegacyAdapter::relayout`] and queues the
    /// repaint itself.
    pub fn component_mut(&mut self) -> &mut C {
        &mut self.component
    }

    /// Recomputes every component's rectangle inside the adapter's rectangle.
    /// Call it after changing the root through [`LegacyAdapter::component_mut`];
    /// [`View::resize`] and [`LegacyAdapter::dispatch`] already do so when needed.
    ///
    /// A layout error is logged and leaves the previous rectangles in place.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(rect = ?self.rect)))]
    pub fn relayout(&mut self, context: &mut AppContext) {
        if let Err(error) = self.layout.compute(&mut self.component, self.rect, context) {
            tracing::error!(%error, "relayout failed");
        }
    }

    /// Lays out only the children of the components in `dirty`, each inside the
    /// rectangle it already has.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(dirty = dirty.len())))]
    fn relayout_contents(&mut self, dirty: &[ComponentKey], context: &mut AppContext) {
        if let Err(error) =
            self.layout
                .compute_contents(&mut self.component, self.rect, dirty, context)
        {
            tracing::error!(%error, "contents relayout failed");
        }
    }

    /// Records the rectangles an interactive dispatch repainted and restarts the
    /// quiet-period timer. Starting a new timer drops the previous job, which
    /// cancels it. New input also abandons a flash sequence in progress: the
    /// regions it had not finished flashing return to the pending set.
    fn schedule_flash(&mut self, hub: &Hub, rects: Vec<Rectangle>) {
        self.pending_flash.append(&mut self.flashing);
        self.flashes_left = 0;
        self.pending_flash.extend(rects);
        self.flash_generation += 1;
        let id = self.id;
        let generation = self.flash_generation;
        let hub = hub.clone();
        self.flash = Some(Job::spawn(move |cancel| async move {
            tokio::select! {
                _ = cancel.cancelled() => {}
                _ = tokio::time::sleep(FLASH_AFTER_QUIET) => {
                    let _ = hub.send(Event::InteractiveSettle(id, generation).into());
                }
            }
        }));
    }

    /// Drops the regions waiting for a flash and cancels the timer. A settle
    /// event that is already in the hub becomes stale.
    fn forget_flashes(&mut self) {
        self.pending_flash.clear();
        self.flashing.clear();
        self.flashes_left = 0;
        self.flash_generation += 1;
        self.flash = None;
    }

    /// Runs one step of the flash sequence for the burst that `generation`
    /// names.
    ///
    /// The first step takes the merged pending regions; each step queues one
    /// waiting `UpdateMode::Full` per region and, while flashes remain, sends the
    /// next step to the hub. A settle from an older burst is stale: the newer
    /// burst keeps its pending regions and its timer.
    fn settle_flash(&mut self, generation: u64, hub: &Hub, rq: &mut RenderQueue) {
        if generation != self.flash_generation {
            return;
        }
        if self.flashes_left == 0 {
            self.flashing = merge_overlapping(std::mem::take(&mut self.pending_flash));
            self.flashes_left = FLASH_COUNT;
        }
        if self.flashing.is_empty() {
            self.flashes_left = 0;
            return;
        }
        for rect in &self.flashing {
            rq.add(RenderData::new(self.id, *rect, UpdateMode::Full));
        }
        self.flashes_left -= 1;
        if self.flashes_left == 0 {
            self.flashing.clear();
        } else {
            let _ = hub.send(Event::InteractiveSettle(self.id, generation).into());
        }
    }

    /// Dispatches `evt` to the root component and returns whether it was handled,
    /// together with the outputs the root reported, unmapped.
    ///
    /// Paint requests are queued on `rq`, flashes are scheduled, and the layout,
    /// or the part of it that components marked, is recomputed. A settle event for
    /// this adapter runs one flash step and returns no outputs.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, rq, context), fields(event = ?evt)))]
    pub async fn dispatch(
        &mut self,
        evt: &Event,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> (bool, Vec<C::Output>) {
        if let Event::InteractiveSettle(id, generation) = evt
            && *id == self.id
        {
            self.settle_flash(*generation, hub, rq);
            return (false, Vec::new());
        }
        let mut ctx = Ctx::with_pass(Pass {
            captured: pointer_captured(&self.component),
            ..Pass::default()
        });
        let handled = dispatch(&mut self.component, evt, &mut ctx).await;
        let outputs = std::mem::take(&mut ctx.outputs);
        let pass = ctx.pass;
        for paint in pass.paints {
            rq.add(if paint.wait {
                RenderData::new(self.id, paint.rect, paint.mode)
            } else {
                RenderData::no_wait(self.id, paint.rect, paint.mode)
            });
        }
        if !pass.flashes.is_empty() {
            self.schedule_flash(hub, pass.flashes);
        }
        if pass.layout_dirty {
            self.relayout(context);
        } else if !pass.dirty_contents.is_empty() {
            self.relayout_contents(&pass.dirty_contents, context);
        }
        (handled, outputs)
    }
}

/// Unions overlapping rectangles until none overlap, so the result covers the
/// same area with disjoint rectangles.
fn merge_overlapping(rects: Vec<Rectangle>) -> Vec<Rectangle> {
    let mut merged: Vec<Rectangle> = Vec::new();
    for mut rect in rects {
        while let Some(index) = merged.iter().position(|other| other.overlaps(&rect)) {
            let other = merged.swap_remove(index);
            rect.absorb(&other);
        }
        merged.push(rect);
    }
    merged
}

/// `LegacyAdapter` is the one sanctioned bridge from the legacy tree into the
/// component tree, so it keeps its [`crate::view::LegacyView`] marker. The
/// `expect` goes away together with the legacy tree.
#[expect(deprecated)]
impl<C> crate::view::LegacyView for LegacyAdapter<C> where C: Children + 'static {}

#[async_trait::async_trait(?Send)]
impl<C> View for LegacyAdapter<C>
where
    C: Children + 'static,
{
    fn stop_jobs(&self) {
        if let Some(job) = &self.flash {
            job.cancel();
        }
    }

    fn take_background_jobs(&mut self, jobs: &mut Vec<Job>) {
        jobs.extend(self.flash.take());
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, bus, rq, context), fields(event = ?evt), ret(level=tracing::Level::TRACE)))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        hub: &Hub,
        bus: &mut Bus,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        let (handled, outputs) = self.dispatch(evt, hub, rq, context).await;
        for output in outputs {
            if let Some(event) = (self.mapper)(output) {
                bus.push_back(event);
            }
        }
        handled
    }

    /// Renders the component tree clipped to `rect`, the dirty rectangle, and
    /// logs how long it took.
    ///
    /// An interactive repaint of one slider must not redraw the whole panel:
    /// [`render_tree`] clips the framebuffer to `rect` and starts at the
    /// opaque component that covers it.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, context), fields(rect = ?rect)))]
    fn render(&self, context: &mut AppContext, rect: Rectangle) {
        let start = Instant::now();
        render_tree(&self.component, context, &rect);
        tracing::debug!(elapsed = ?start.elapsed(), ?rect, "component render");
    }

    fn render_rect(&self, rect: &Rectangle) -> Rectangle {
        rect.intersection(&self.rect).unwrap_or(*rect)
    }

    /// Lays the tree out inside `rect`. When the rectangle changes, the regions
    /// waiting for a flash belong to the old screen and are dropped. A rebuild
    /// inside the same rectangle keeps them, because the ghosting is where the
    /// component was when it was touched.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, _hub, _rq, context), fields(rect = ?rect)))]
    fn resize(
        &mut self,
        rect: Rectangle,
        _hub: &Hub,
        _rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        if rect != self.rect {
            self.forget_flashes();
        }
        self.rect = rect;
        self.relayout(context);
    }

    fn rect(&self) -> &Rectangle {
        &self.rect
    }

    fn rect_mut(&mut self) -> &mut Rectangle {
        &mut self.rect
    }

    fn children(&self) -> &Vec<Box<dyn View>> {
        &self.children
    }

    fn children_mut(&mut self) -> &mut Vec<Box<dyn View>> {
        &mut self.children
    }

    fn id(&self) -> Id {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use taffy::{
        AlignItems, AvailableSpace, Dimension, FlexDirection, JustifyContent, LengthPercentage,
        LengthPercentageAuto, Position, Rect, Size, Style,
    };

    use super::*;
    use crate::color::{BLACK, Color, WHITE};
    use crate::context::test_helpers::create_test_context;
    use crate::device::DeviceHardware as _;
    use crate::font::{NORMAL_STYLE, font_from_style};
    use crate::framebuffer::Framebuffer as _;
    use crate::framebuffer::UpdateMode;
    use crate::geom::Point;
    use crate::gesture::GestureEvent;
    use crate::view::component::{AnyComponent, Component, LaidOut, Placement, Refresh};
    use crate::view::{handle_event, hub_channel};

    #[derive(crate::view::component::Component)]
    struct Probe {
        output: u8,
        #[rect]
        rect: LaidOut,
        renders: Cell<u32>,
    }

    impl Probe {
        fn new(output: u8) -> Self {
            Self {
                output,
                rect: LaidOut::at(rect()),
                renders: Cell::new(0),
            }
        }
    }

    impl Component for Probe {
        type Output = u8;

        async fn handle_event(&mut self, _evt: &Event, ctx: &mut Ctx<u8>) -> bool {
            ctx.request_paint(UpdateMode::Gui);
            ctx.emit(self.output);
            true
        }

        fn render(&self, _context: &mut AppContext) {
            self.renders.set(self.renders.get() + 1);
        }
    }

    struct Parent {
        id: Id,
        rect: Rectangle,
        children: Vec<Box<dyn View>>,
    }

    #[expect(deprecated)]
    impl crate::view::LegacyView for Parent {}

    #[async_trait::async_trait(?Send)]
    impl View for Parent {
        async fn handle_event(
            &mut self,
            _evt: &Event,
            _hub: &Hub,
            _bus: &mut Bus,
            _rq: &mut RenderQueue,
            _context: &mut AppContext,
        ) -> bool {
            false
        }

        fn render(&self, _context: &mut AppContext, _rect: Rectangle) {}

        fn rect(&self) -> &Rectangle {
            &self.rect
        }

        fn rect_mut(&mut self) -> &mut Rectangle {
            &mut self.rect
        }

        fn children(&self) -> &Vec<Box<dyn View>> {
            &self.children
        }

        fn children_mut(&mut self) -> &mut Vec<Box<dyn View>> {
            &mut self.children
        }

        fn id(&self) -> Id {
            self.id
        }
    }

    fn rect() -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(10, 10))
    }

    fn focus_mapper(output: u8) -> Option<Event> {
        (output == 7).then_some(Event::Focus(None))
    }

    #[tokio::test]
    async fn legacy_parent_receives_mapped_event_on_bus() {
        let (hub, _receiver) = hub_channel();
        let mut bus = Bus::new();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let adapter = LegacyAdapter::new(Probe::new(7), rect(), focus_mapper);
        let mut parent = Parent {
            id: ID_FEEDER.next(),
            rect: rect(),
            children: vec![Box::new(adapter)],
        };

        let handled = handle_event(
            &mut parent,
            &Event::Focus(None),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        assert!(handled);
        assert_eq!(bus.len(), 1);
        assert!(matches!(bus.front(), Some(Event::Focus(None))));
    }

    #[tokio::test]
    async fn unmapped_output_is_dropped() {
        let (hub, _receiver) = hub_channel();
        let mut bus = Bus::new();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(Probe::new(3), rect(), focus_mapper);

        let handled = View::handle_event(
            &mut adapter,
            &Event::Focus(None),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        assert!(handled);
        assert!(bus.is_empty());
    }

    #[tokio::test]
    async fn render_delegates_to_component() {
        let mut context = create_test_context().await;
        let adapter = LegacyAdapter::new(Probe::new(1), rect(), focus_mapper);

        adapter.render(&mut context, rect());

        assert_eq!(adapter.component.renders.get(), 1);
    }

    #[tokio::test]
    async fn render_walks_children_in_declaration_order() {
        let tracker = Tracker::default();
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![
                Node::new(1, || sized(100.0, 50.0), &tracker, Vec::new()),
                Node::new(2, || sized(100.0, 50.0), &tracker, Vec::new()),
            ],
        );
        let (hub, _receiver) = hub_channel();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);

        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);
        adapter.render(&mut context, screen(600, 800));

        let renders = tracker.take_renders();
        let ids: Vec<u8> = renders.iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, vec![0, 1, 2]);
        assert_eq!(renders[1].1.min.y, 0);
        assert_eq!(renders[2].1.min.y, 50);
    }

    #[derive(Clone, Default)]
    struct Tracker {
        log: Arc<Mutex<Vec<u8>>>,
        styles: Arc<AtomicUsize>,
        renders: Arc<Mutex<Vec<(u8, Rectangle)>>>,
    }

    impl Tracker {
        fn take_log(&self) -> Vec<u8> {
            std::mem::take(&mut self.log.lock().expect("log lock"))
        }

        fn take_renders(&self) -> Vec<(u8, Rectangle)> {
            std::mem::take(&mut self.renders.lock().expect("render lock"))
        }

        fn style_calls(&self) -> usize {
            self.styles.load(Ordering::SeqCst)
        }

        fn reset_style_calls(&self) {
            self.styles.store(0, Ordering::SeqCst);
        }
    }

    /// taffy's `Style` holds raw pointers and is not `Send`, so the fixture keeps a
    /// constructor and builds the style on each `style()` call.
    struct Node {
        id: u8,
        rect: LaidOut,
        style: fn() -> Style,
        height: Option<f32>,
        tracker: Tracker,
        text: Option<&'static str>,
        claims: bool,
        paints: Option<UpdateMode>,
        interactive: bool,
        resize_to: Option<f32>,
        fill: Option<Color>,
        children: Vec<Node>,
    }

    impl Node {
        fn new(id: u8, style: fn() -> Style, tracker: &Tracker, children: Vec<Node>) -> Self {
            Self {
                id,
                rect: LaidOut::at(rect()),
                style,
                height: None,
                tracker: tracker.clone(),
                text: None,
                claims: false,
                paints: None,
                interactive: false,
                resize_to: None,
                fill: None,
                children,
            }
        }
    }

    impl Component for Node {
        type Output = ();

        async fn handle_event(&mut self, _evt: &Event, ctx: &mut Ctx<()>) -> bool {
            self.tracker.log.lock().expect("log lock").push(self.id);
            if let Some(mode) = self.paints {
                ctx.request_paint(mode);
            }
            if let Some(height) = self.resize_to {
                self.height = Some(height);
                ctx.mark_layout_dirty();
            }
            self.claims
        }

        fn refresh(&self) -> Refresh {
            if self.interactive {
                Refresh::Interactive
            } else {
                Refresh::Static
            }
        }

        fn render(&self, context: &mut AppContext) {
            self.tracker
                .renders
                .lock()
                .expect("render lock")
                .push((self.id, *self.rect));
            if let Some(color) = self.fill {
                let (fb, _) = context.framebuffer_with_dpi();
                fb.draw_rectangle(self.rect.get(), color);
            }
        }

        fn style(&self) -> Style {
            self.tracker.styles.fetch_add(1, Ordering::SeqCst);
            let mut style = (self.style)();
            if let Some(height) = self.height {
                style.size.height = Dimension::length(height);
            }
            style
        }

        fn measure(
            &self,
            context: &mut AppContext,
            _known: Size<Option<f32>>,
            _available: Size<AvailableSpace>,
        ) -> Option<Size<f32>> {
            self.text.map(|text| text_size(context, text))
        }
    }

    impl Children for Node {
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

        async fn dispatch_children(&mut self, evt: &Event, ctx: &mut Ctx<()>) -> bool {
            for child in self.children.iter_mut().rev() {
                if dispatch_node(child, evt, ctx).await {
                    return true;
                }
            }
            false
        }
    }

    /// Boxed so the recursive `dispatch` / `dispatch_children` future type stays finite.
    fn dispatch_node<'a>(
        node: &'a mut Node,
        evt: &'a Event,
        ctx: &'a mut Ctx<()>,
    ) -> std::pin::Pin<Box<dyn Future<Output = bool> + 'a>> {
        Box::pin(dispatch(node, evt, ctx))
    }

    fn label(id: u8, text: &'static str, style: fn() -> Style, tracker: &Tracker) -> Node {
        let mut node = Node::new(id, style, tracker, Vec::new());
        node.text = Some(text);
        node
    }

    fn text_size(context: &mut AppContext, text: &str) -> Size<f32> {
        let (_framebuffer, fonts, dpi) = context.framebuffer_and_fonts();
        let font = font_from_style(fonts, &NORMAL_STYLE, dpi);
        let plan = font.plan(text, None, None);
        Size {
            width: plan.width as f32,
            height: font.line_height() as f32,
        }
    }

    fn screen(width: i32, height: i32) -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(width, height))
    }

    fn tap(x: i32, y: i32) -> Event {
        Event::Gesture(GestureEvent::Tap(Point::new(x, y)))
    }

    fn sized(width: f32, height: f32) -> Style {
        Style {
            size: Size {
                width: Dimension::length(width),
                height: Dimension::length(height),
            },
            ..Style::default()
        }
    }

    fn column(align: AlignItems, justify: JustifyContent) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            align_items: align,
            justify_content: justify,
            ..Style::default()
        }
    }

    fn row_gap(gap: f32) -> Style {
        Style {
            gap: Size {
                width: LengthPercentage::length(gap),
                height: LengthPercentage::length(0.0),
            },
            ..Style::default()
        }
    }

    fn flexible_body() -> Style {
        Style {
            size: Size {
                width: Dimension::percent(1.0),
                height: Dimension::auto(),
            },
            flex_grow: 1.0,
            ..Style::default()
        }
    }

    fn padded() -> Style {
        Style {
            padding: Rect {
                left: LengthPercentage::length(20.0),
                right: LengthPercentage::length(0.0),
                top: LengthPercentage::length(30.0),
                bottom: LengthPercentage::length(0.0),
            },
            ..Style::default()
        }
    }

    fn overlay() -> Style {
        Style {
            position: Position::Absolute,
            inset: Rect {
                left: LengthPercentageAuto::length(100.0),
                top: LengthPercentageAuto::length(100.0),
                right: LengthPercentageAuto::auto(),
                bottom: LengthPercentageAuto::auto(),
            },
            ..sized(200.0, 200.0)
        }
    }

    fn grow() -> Style {
        Style {
            flex_grow: 1.0,
            ..Style::default()
        }
    }

    fn buttons_row() -> Style {
        Style {
            size: Size {
                width: Dimension::percent(1.0),
                height: Dimension::auto(),
            },
            gap: Size {
                width: LengthPercentage::length(10.0),
                height: LengthPercentage::length(0.0),
            },
            align_items: AlignItems::START,
            ..Style::default()
        }
    }

    #[tokio::test]
    async fn declared_row_is_centred_in_its_column() {
        let tracker = Tracker::default();
        let buttons: Vec<Node> = (2..5)
            .map(|id| Node::new(id, || sized(100.0, 50.0), &tracker, Vec::new()))
            .collect();
        let root = Node::new(
            0,
            || column(AlignItems::CENTER, JustifyContent::CENTER),
            &tracker,
            vec![Node::new(1, || row_gap(15.0), &tracker, buttons)],
        );
        let (hub, _receiver) = hub_channel();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);

        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);

        let buttons: Vec<Rectangle> = adapter.component.children[0]
            .children
            .iter()
            .map(|button| *button.rect.get())
            .collect();
        let left = buttons[0].min.x;
        let right = buttons[2].max.x;
        let top = buttons[0].min.y;
        let bottom = buttons[0].max.y;
        assert!(
            (left - (600 - right)).abs() <= 1,
            "row is not centred horizontally"
        );
        assert!(
            (top - (800 - bottom)).abs() <= 1,
            "row is not centred vertically"
        );
        for pair in buttons.windows(2) {
            assert_eq!(pair[1].min.x - pair[0].max.x, 15);
        }
    }

    #[tokio::test]
    async fn text_leaf_is_sized_by_its_text() {
        let tracker = Tracker::default();
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![label(1, "Hello", Style::default, &tracker)],
        );
        let (hub, _receiver) = hub_channel();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);

        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);
        let short = text_size(&mut context, "Hello");
        let label_rect = *adapter.component.children[0].rect.get();
        assert_eq!(label_rect.width() as f32, short.width);
        assert_eq!(label_rect.height() as f32, short.height);

        adapter.component.children[0].text = Some("Hello, Kobo reader");
        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);
        let long = text_size(&mut context, "Hello, Kobo reader");
        let label_rect = *adapter.component.children[0].rect.get();
        assert!(long.width > short.width);
        assert_eq!(label_rect.width() as f32, long.width);
    }

    #[tokio::test]
    async fn layout_runs_only_when_a_component_marks_it_dirty() {
        let tracker = Tracker::default();
        let mut first = Node::new(1, || sized(100.0, 50.0), &tracker, Vec::new());
        first.paints = Some(UpdateMode::Gui);
        let second = Node::new(2, || sized(100.0, 50.0), &tracker, Vec::new());
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![first, second],
        );
        let (hub, _receiver) = hub_channel();
        let mut bus = Bus::new();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);

        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);
        assert_eq!(tracker.style_calls(), 3);

        tracker.reset_style_calls();
        View::handle_event(
            &mut adapter,
            &tap(10, 10),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        assert_eq!(tracker.style_calls(), 0);
        assert_eq!(rq.len(), 1);
        adapter.render(&mut context, screen(600, 800));
        assert_eq!(tracker.style_calls(), 0);
        assert_eq!(adapter.component.children[1].rect.min.y, 50);

        adapter.component.children[0].resize_to = Some(80.0);
        tracker.reset_style_calls();
        View::handle_event(
            &mut adapter,
            &Event::Focus(None),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        assert_eq!(tracker.style_calls(), 3);
        assert_eq!(adapter.component.children[0].rect.height(), 80);
        assert_eq!(adapter.component.children[1].rect.min.y, 80);
    }

    #[tokio::test]
    async fn interactive_paint_is_fast_and_wait_free() {
        let tracker = Tracker::default();
        let mut first = Node::new(1, || sized(100.0, 50.0), &tracker, Vec::new());
        first.interactive = true;
        first.paints = Some(UpdateMode::Gui);
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![first],
        );
        let (hub, _receiver) = hub_channel();
        let mut bus = Bus::new();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);
        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);

        View::handle_event(
            &mut adapter,
            &tap(10, 10),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        assert_eq!(rq.len(), 1);
        assert_eq!(rq.0[&(UpdateMode::FastMono, false)].len(), 1);
        assert_eq!(adapter.pending_flash.len(), 1);
    }

    #[tokio::test]
    async fn static_paint_keeps_its_mode_and_schedules_no_flash() {
        let tracker = Tracker::default();
        let mut first = Node::new(1, || sized(100.0, 50.0), &tracker, Vec::new());
        first.paints = Some(UpdateMode::Gui);
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![first],
        );
        let (hub, _receiver) = hub_channel();
        let mut bus = Bus::new();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);
        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);

        View::handle_event(
            &mut adapter,
            &tap(10, 10),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        assert_eq!(rq.len(), 1);
        assert_eq!(rq.0[&(UpdateMode::Gui, true)].len(), 1);
        assert!(adapter.pending_flash.is_empty());
    }

    #[tokio::test]
    async fn static_child_does_not_leak_its_kind_to_an_interactive_parent() {
        let tracker = Tracker::default();
        let mut first = Node::new(1, || sized(100.0, 50.0), &tracker, Vec::new());
        first.paints = Some(UpdateMode::Gui);
        let mut root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![first],
        );
        root.interactive = true;
        root.paints = Some(UpdateMode::Gui);
        let (hub, _receiver) = hub_channel();
        let mut bus = Bus::new();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);
        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);

        View::handle_event(
            &mut adapter,
            &tap(10, 10),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        assert_eq!(rq.0[&(UpdateMode::Gui, true)].len(), 1);
        assert_eq!(rq.0[&(UpdateMode::FastMono, false)].len(), 1);
        assert_eq!(adapter.pending_flash.len(), 1);
    }

    #[tokio::test]
    async fn interactive_burst_flashes_merged_regions_twice_after_quiet() {
        let tracker = Tracker::default();
        let mut first = Node::new(1, || sized(100.0, 50.0), &tracker, Vec::new());
        first.interactive = true;
        first.paints = Some(UpdateMode::FastMono);
        let mut second = Node::new(2, || sized(100.0, 50.0), &tracker, Vec::new());
        second.interactive = true;
        second.paints = Some(UpdateMode::FastMono);
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![first, second],
        );
        let (hub, mut receiver) = hub_channel();
        let mut bus = Bus::new();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);
        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);

        for (x, y) in [(10, 10), (10, 10), (10, 60)] {
            View::handle_event(
                &mut adapter,
                &tap(x, y),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;
        }

        assert_eq!(adapter.pending_flash.len(), 3);
        assert!(!rq.0.contains_key(&(UpdateMode::Full, true)));

        let settle = Event::InteractiveSettle(adapter.id, adapter.flash_generation);
        View::handle_event(&mut adapter, &settle, &hub, &mut bus, &mut rq, &mut context).await;

        assert_eq!(rq.0[&(UpdateMode::Full, true)].len(), 2);
        assert!(adapter.pending_flash.is_empty());
        let follow_up = receiver
            .try_recv()
            .expect("first flash queues the next step")
            .into_parts()
            .0;
        assert!(receiver.try_recv().is_err());

        let mut next_step = RenderQueue::new();
        View::handle_event(
            &mut adapter,
            &follow_up,
            &hub,
            &mut bus,
            &mut next_step,
            &mut context,
        )
        .await;

        assert_eq!(
            next_step.0[&(UpdateMode::Full, true)],
            rq.0[&(UpdateMode::Full, true)]
        );
        assert!(receiver.try_recv().is_err());
    }

    #[tokio::test]
    async fn input_during_flash_sequence_abandons_its_next_step() {
        let tracker = Tracker::default();
        let mut first = Node::new(1, || sized(100.0, 50.0), &tracker, Vec::new());
        first.interactive = true;
        first.paints = Some(UpdateMode::FastMono);
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![first],
        );
        let (hub, mut receiver) = hub_channel();
        let mut bus = Bus::new();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);
        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);

        View::handle_event(
            &mut adapter,
            &tap(10, 10),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        let settle = Event::InteractiveSettle(adapter.id, adapter.flash_generation);
        View::handle_event(&mut adapter, &settle, &hub, &mut bus, &mut rq, &mut context).await;
        let follow_up = receiver
            .try_recv()
            .expect("first flash queues the next step")
            .into_parts()
            .0;

        View::handle_event(
            &mut adapter,
            &tap(10, 10),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        assert_eq!(adapter.pending_flash.len(), 2);

        let mut next_step = RenderQueue::new();
        View::handle_event(
            &mut adapter,
            &follow_up,
            &hub,
            &mut bus,
            &mut next_step,
            &mut context,
        )
        .await;

        assert!(next_step.0.is_empty());
        assert_eq!(adapter.pending_flash.len(), 2);
    }

    #[tokio::test]
    async fn stale_settle_keeps_pending_regions_for_the_newer_burst() {
        let tracker = Tracker::default();
        let mut first = Node::new(1, || sized(100.0, 50.0), &tracker, Vec::new());
        first.interactive = true;
        first.paints = Some(UpdateMode::FastMono);
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![first],
        );
        let (hub, _receiver) = hub_channel();
        let mut bus = Bus::new();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);
        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);

        View::handle_event(
            &mut adapter,
            &tap(10, 10),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        let stale = Event::InteractiveSettle(adapter.id, adapter.flash_generation);
        View::handle_event(
            &mut adapter,
            &tap(10, 10),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        View::handle_event(&mut adapter, &stale, &hub, &mut bus, &mut rq, &mut context).await;

        assert!(!rq.0.contains_key(&(UpdateMode::Full, true)));
        assert_eq!(adapter.pending_flash.len(), 2);
    }

    #[tokio::test]
    async fn quiet_period_sends_a_settle_event_to_the_hub() {
        let tracker = Tracker::default();
        let mut first = Node::new(1, || sized(100.0, 50.0), &tracker, Vec::new());
        first.interactive = true;
        first.paints = Some(UpdateMode::FastMono);
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![first],
        );
        let (hub, mut receiver) = hub_channel();
        let mut bus = Bus::new();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);
        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);

        View::handle_event(
            &mut adapter,
            &tap(10, 10),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        let event = tokio::time::timeout(Duration::from_secs(2), receiver.recv()).await;
        assert!(matches!(event, Ok(Some(_))));
    }

    /// An adapter whose only component was just tapped, so a flash is pending.
    async fn tapped_adapter(
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> LegacyAdapter<Node> {
        let tracker = Tracker::default();
        let mut first = Node::new(1, || sized(100.0, 50.0), &tracker, Vec::new());
        first.interactive = true;
        first.paints = Some(UpdateMode::FastMono);
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![first],
        );
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None).laid_out(context);
        adapter.dispatch(&tap(10, 10), hub, rq, context).await;
        assert_eq!(adapter.pending_flash.len(), 1);
        adapter
    }

    #[tokio::test]
    async fn resize_keeps_a_pending_flash_only_inside_the_same_rectangle() {
        let (hub, _receiver) = hub_channel();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = tapped_adapter(&hub, &mut rq, &mut context).await;
        let settle = Event::InteractiveSettle(adapter.id, adapter.flash_generation);

        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);
        assert_eq!(adapter.pending_flash.len(), 1);

        View::resize(&mut adapter, screen(800, 600), &hub, &mut rq, &mut context);
        assert!(adapter.flash.is_none());
        adapter.dispatch(&settle, &hub, &mut rq, &mut context).await;
        assert!(!rq.0.contains_key(&(UpdateMode::Full, true)));
    }

    #[tokio::test]
    async fn shutdown_cancels_and_hands_over_the_flash_timer() {
        let (hub, mut receiver) = hub_channel();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = tapped_adapter(&hub, &mut rq, &mut context).await;

        let mut jobs = Vec::new();
        View::stop_jobs(&adapter);
        View::take_background_jobs(&mut adapter, &mut jobs);

        assert_eq!(jobs.len(), 1);
        for job in jobs {
            let _ = job.join(Duration::from_secs(1)).await;
        }
        assert!(receiver.try_recv().is_err());
    }

    #[tokio::test]
    async fn render_clips_siblings_to_the_requested_rect() {
        let tracker = Tracker::default();
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![
                Node::new(1, || sized(100.0, 50.0), &tracker, Vec::new()),
                Node::new(2, || sized(100.0, 50.0), &tracker, Vec::new()),
            ],
        );
        let (hub, _receiver) = hub_channel();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);
        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);
        tracker.take_renders();

        adapter.render(&mut context, rect![0, 0, 100, 50]);

        let ids: Vec<u8> = tracker.take_renders().iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, vec![0, 1]);
    }

    #[tokio::test]
    async fn render_clips_framebuffer_drawing_to_the_dirty_rect_and_restores_it() {
        let tracker = Tracker::default();
        let mut child = Node::new(1, || sized(600.0, 800.0), &tracker, Vec::new());
        child.fill = Some(BLACK);
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![child],
        );
        let (hub, _receiver) = hub_channel();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);
        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);
        let previous = rect![0, 0, 30, 30];
        context.device.framebuffer_mut().set_clip(Some(previous));
        let dirty = rect![100, 100, 140, 130];

        adapter.render(&mut context, dirty);

        assert_eq!(context.device.framebuffer().clip(), Some(previous));
        assert_eq!(context.device.framebuffer().get_pixel(100, 100), BLACK);
        assert_eq!(context.device.framebuffer().get_pixel(139, 129), BLACK);
        assert_eq!(context.device.framebuffer().get_pixel(99, 100), WHITE);
        assert_eq!(context.device.framebuffer().get_pixel(140, 100), WHITE);
        assert_eq!(context.device.framebuffer().get_pixel(100, 99), WHITE);
        assert_eq!(context.device.framebuffer().get_pixel(100, 130), WHITE);
        assert_eq!(context.device.framebuffer().get_pixel(0, 0), WHITE);
    }

    #[tokio::test]
    async fn flexible_child_follows_the_orientation() {
        let tracker = Tracker::default();
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![Node::new(1, flexible_body, &tracker, Vec::new())],
        );
        let (hub, _receiver) = hub_channel();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);

        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);
        let body_rect = *adapter.component.children[0].rect.get();
        assert_eq!((body_rect.width(), body_rect.height()), (600, 800));

        View::resize(&mut adapter, screen(800, 600), &hub, &mut rq, &mut context);
        let body_rect = *adapter.component.children[0].rect.get();
        assert_eq!((body_rect.width(), body_rect.height()), (800, 600));
    }

    #[tokio::test]
    async fn nested_rectangles_are_absolute_on_the_screen() {
        let tracker = Tracker::default();
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![Node::new(
                1,
                padded,
                &tracker,
                vec![Node::new(2, || sized(50.0, 40.0), &tracker, Vec::new())],
            )],
        );
        let (hub, _receiver) = hub_channel();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);
        let bounds = Rectangle::new(Point::new(100, 200), Point::new(700, 1000));

        View::resize(&mut adapter, bounds, &hub, &mut rq, &mut context);

        let grandchild = *adapter.component.children[0].children[0].rect.get();
        assert_eq!((grandchild.min.x, grandchild.min.y), (120, 230));
        assert_eq!((grandchild.width(), grandchild.height()), (50, 40));
    }

    #[tokio::test]
    async fn positional_events_reach_the_topmost_child_then_its_ancestors() {
        let tracker = Tracker::default();
        let root = Node::new(
            0,
            Style::default,
            &tracker,
            vec![
                Node::new(1, || sized(600.0, 800.0), &tracker, Vec::new()),
                Node::new(2, overlay, &tracker, Vec::new()),
            ],
        );
        let (hub, _receiver) = hub_channel();
        let mut bus = Bus::new();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);
        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);

        View::handle_event(
            &mut adapter,
            &tap(150, 150),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        assert_eq!(tracker.take_log(), vec![2, 0]);

        View::handle_event(
            &mut adapter,
            &tap(500, 500),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        assert_eq!(tracker.take_log(), vec![1, 0]);

        View::handle_event(
            &mut adapter,
            &tap(700, 900),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        assert!(tracker.take_log().is_empty());

        adapter.component.children[1].claims = true;
        View::handle_event(
            &mut adapter,
            &tap(150, 150),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        assert_eq!(tracker.take_log(), vec![2]);

        adapter.component.children[1].claims = false;
        View::handle_event(
            &mut adapter,
            &Event::Focus(None),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        assert_eq!(tracker.take_log(), vec![2, 1, 0]);
    }

    #[tokio::test]
    async fn layout_fits_every_kobo_resolution_in_both_orientations() {
        let resolutions = [
            (758, 1024),
            (600, 800),
            (1080, 1440),
            (1072, 1448),
            (1404, 1872),
            (1440, 1920),
            (1264, 1680),
        ];
        let tracker = Tracker::default();
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![
                label(1, "Settings", Style::default, &tracker),
                Node::new(
                    2,
                    buttons_row,
                    &tracker,
                    vec![
                        label(3, "Brightness", grow, &tracker),
                        label(4, "Wi-Fi", grow, &tracker),
                        label(5, "Network", grow, &tracker),
                    ],
                ),
            ],
        );
        let (hub, _receiver) = hub_channel();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);

        for (width, height) in resolutions.into_iter().flat_map(|(w, h)| [(w, h), (h, w)]) {
            let bounds = screen(width, height);
            View::resize(&mut adapter, bounds, &hub, &mut rq, &mut context);

            let root = &adapter.component;
            assert_eq!(root.rect.width() as i32, width);
            assert_eq!(root.rect.height() as i32, height);

            let buttons = &root.children[1].children;
            for node in std::iter::once(&root.children[0]).chain(buttons) {
                assert!(
                    bounds.contains(node.rect.get()),
                    "node {} is outside {width}x{height}",
                    node.id
                );
                let text = node.text.expect("label has text");
                let measured = text_size(&mut context, text);
                assert!(
                    measured.width <= node.rect.width() as f32,
                    "text of node {} does not fit {width}x{height}",
                    node.id
                );
            }
            for pair in buttons.windows(2) {
                assert!(
                    !pair[0].rect.get().overlaps(pair[1].rect.get()),
                    "buttons overlap on {width}x{height}"
                );
            }
        }
    }

    #[tokio::test]
    async fn dispatch_returns_root_outputs_unmapped_and_queues_paints() {
        let (hub, _receiver) = hub_channel();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(Probe::new(3), rect(), |_| None);

        let (handled, outputs) = adapter
            .dispatch(&Event::Focus(None), &hub, &mut rq, &mut context)
            .await;

        assert!(handled);
        assert_eq!(outputs, vec![3]);
        assert!(!rq.is_empty());
    }

    #[tokio::test]
    async fn component_mut_then_relayout_moves_the_child() {
        let tracker = Tracker::default();
        let root = Node::new(
            0,
            || column(AlignItems::START, JustifyContent::START),
            &tracker,
            vec![Node::new(1, || sized(100.0, 50.0), &tracker, Vec::new())],
        );
        let (hub, _receiver) = hub_channel();
        let mut rq = RenderQueue::new();
        let mut context = create_test_context().await;
        let mut adapter = LegacyAdapter::new(root, screen(600, 800), |()| None);
        View::resize(&mut adapter, screen(600, 800), &hub, &mut rq, &mut context);
        assert_eq!(adapter.component().children[0].rect.height() as i32, 50);

        adapter.component_mut().children[0].height = Some(120.0);
        adapter.relayout(&mut context);

        assert_eq!(adapter.component().children[0].rect.height() as i32, 120);
    }
}
