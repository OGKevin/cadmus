//! The frontlight view. Everything it shows is a component tree; only the
//! outer [`FrontlightView`] is still a legacy [`View`], because the app's view
//! tree only accepts legacy views until the new top-level View type replaces
//! the legacy trait. That shell owns the tree through a [`LegacyAdapter`] and
//! applies the tree's outputs to the device and the settings.
//!
//! The tree lives in [`panel`] as [`Panel`], built from the view's [`State`].
//! It is a full-display column of a spacer, the framed panel and a spacer. The
//! spacers share the free height 1:2, which puts the panel one third down the
//! screen. Taffy lays out every row, so nothing here does coordinate arithmetic.
//!
//! The view rebuilds the panel from its state on external changes and keeps the
//! presets page across those rebuilds.

use crate::device::{
    AppContext, DeviceCapabilities as _, DeviceHardware as _, DeviceIdentity as _,
};
use crate::fl;
use crate::font::{NORMAL_STYLE, font_from_style};
use crate::framebuffer::UpdateMode;
use crate::frontlight::{Frontlight as _, LightLevels};
use crate::geom::{Point, Rectangle};
use crate::gesture::GestureEvent;
use crate::lightsensor::LightSensor as _;
use crate::settings::{LightPreset, guess_frontlight};
use crate::unit::scale_by_dpi;
use crate::view::component::LegacyAdapter;
use crate::view::menu::{Menu, MenuKind};
use crate::view::{
    Bus, EntryId, EntryKind, Event, Hub, Id, RenderData, RenderQueue, SMALL_BAR_HEIGHT,
    THICKNESS_LARGE, View, ViewId,
};

mod panel;

use panel::{Panel, PanelOutput};

/// What the component tree shows. [`Panel::new`] derives the whole tree from it.
struct State {
    /// The levels the sliders show.
    levels: LightLevels,
    /// Whether the warmth slider and its label are shown.
    natural_light: bool,
    /// The presets the presets row shows. The row is absent when empty.
    presets: Vec<LightPreset>,
    /// The page the presets row shows, kept when the tree is rebuilt.
    presets_page: usize,
}

/// The sizes that the panel is laid out with, read from the normal font.
#[derive(Clone, Copy)]
struct Metrics {
    dpi: u16,
    em: i32,
    x_height: i32,
    small: i32,
    thickness: i32,
    label_width: i32,
    button_label_width: i32,
}

impl Metrics {
    fn new(context: &mut AppContext) -> Metrics {
        let dpi = context.device.dpi();
        let font = font_from_style(&mut context.fonts, &NORMAL_STYLE, dpi);
        let mut widest = |texts: &[String]| {
            texts
                .iter()
                .map(|text| font.plan(text, None, None).width)
                .max()
                .unwrap_or(0)
        };
        let label_width = widest(&[fl!("frontlight-intensity"), fl!("frontlight-warmth")]);
        let button_label_width = widest(&[fl!("frontlight-save"), fl!("frontlight-guess")]);
        Metrics {
            dpi,
            em: font.em() as i32,
            x_height: font.x_heights.0 as i32,
            small: scale_by_dpi(SMALL_BAR_HEIGHT, dpi) as i32,
            thickness: scale_by_dpi(THICKNESS_LARGE, dpi) as i32,
            label_width,
            button_label_width,
        }
    }
}

/// Window that shows the frontlight component tree and handles its outputs.
///
/// The adapter maps no outputs to events: every output is handled in
/// [`FrontlightView::handle_output`], which needs the device and settings.
///
/// # Rectangle
///
/// The component tree is laid out inside the whole display, so the panel can
/// sit one third down the screen. The window's footprint is the panel only:
/// [`View::rect`] and [`View::rect_mut`] both return `rect`, a copy of the
/// panel's laid-out rectangle that is refreshed after every layout pass. Taffy
/// owns the panel's position, so a write through `rect_mut` is overwritten by
/// the next layout; move or resize the window with [`View::resize`] instead.
pub struct FrontlightView {
    adapter: LegacyAdapter<Panel>,
    rect: Rectangle,
    state: State,
    metrics: Metrics,
}

impl FrontlightView {
    /// Builds the window from the device levels, the saved presets and the
    /// natural light capability, and sizes it for the current display.
    pub fn new(context: &mut AppContext) -> FrontlightView {
        let natural_light = context.device.has_natural_light();
        let state = State {
            levels: context.device.frontlight().levels(),
            natural_light,
            presets: context.settings.frontlight_presets.clone(),
            presets_page: 0,
        };
        FrontlightView::from_state(context, state)
    }

    /// Builds and lays out the window that shows `state`.
    fn from_state(context: &mut AppContext, state: State) -> FrontlightView {
        let metrics = Metrics::new(context);
        let adapter =
            LegacyAdapter::new(Panel::new(&state, &metrics), display_rect(context), |_| {
                None
            })
            .laid_out(context);
        let rect = adapter.component().footprint();
        FrontlightView {
            adapter,
            rect,
            state,
            metrics,
        }
    }

    /// Copies the panel's laid-out rectangle into the window's footprint.
    fn sync_rect(&mut self) {
        self.rect = self.adapter.component().footprint();
    }

    /// Lays the window out for the current display and presets. Repaints the
    /// old panel rectangle when the panel moves or changes size.
    fn fit_window(&mut self, hub: &Hub, rq: &mut RenderQueue, context: &mut AppContext) {
        let old = *self.rect();
        self.adapter.resize(display_rect(context), hub, rq, context);
        self.sync_rect();
        if *self.rect() != old {
            rq.add(RenderData::expose(old, UpdateMode::Gui));
        }
        self.redraw(rq);
    }

    /// Rebuilds the tree from the state and the saved presets, then fits the
    /// window to it.
    fn rebuild(&mut self, hub: &Hub, rq: &mut RenderQueue, context: &mut AppContext) {
        self.state
            .presets
            .clone_from(&context.settings.frontlight_presets);
        *self.adapter.component_mut() = Panel::new(&self.state, &self.metrics);
        self.fit_window(hub, rq, context);
    }

    /// Queues a repaint of the visible panel.
    fn redraw(&self, rq: &mut RenderQueue) {
        rq.add(RenderData::new(self.id(), *self.rect(), UpdateMode::Gui));
    }

    /// Shows `levels` in the rebuilt tree and sends them to the device.
    fn apply_levels(
        &mut self,
        levels: LightLevels,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        self.state.levels = levels;
        self.rebuild(hub, rq, context);
        hub.send(Event::SetFrontlightLevels(levels).into()).ok();
    }

    /// Applies one output from the component. Outputs that need the device
    /// or the settings are handled here; the rest become events for the hub.
    fn handle_output(
        &mut self,
        output: PanelOutput,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        match output {
            PanelOutput::Close => {
                hub.send(Event::Close(ViewId::Frontlight).into()).ok();
            }
            PanelOutput::Levels(levels) => {
                self.state.levels = levels;
                hub.send(Event::SetFrontlightLevels(levels).into()).ok();
            }
            PanelOutput::Menu(rect, index) => {
                hub.send(Event::TogglePresetMenu(rect, index).into()).ok();
            }
            PanelOutput::Page(page) => self.state.presets_page = page,
            PanelOutput::Load(index) => {
                if let Some(preset) = context.settings.frontlight_presets.get(index) {
                    self.apply_levels(preset.frontlight_levels, hub, rq, context);
                }
            }
            PanelOutput::Guess => {
                let level = lightsensor_level(context);
                if let Some(levels) = guess_frontlight(level, &context.settings.frontlight_presets)
                {
                    self.apply_levels(levels, hub, rq, context);
                }
            }
            PanelOutput::Save => {
                let light_preset = LightPreset {
                    lightsensor_level: lightsensor_level(context),
                    frontlight_levels: context.device.frontlight().levels(),
                    ..Default::default()
                };
                context.settings.frontlight_presets.push(light_preset);
                context
                    .settings
                    .frontlight_presets
                    .sort_by_key(|preset| preset.timestamp);
                self.rebuild(hub, rq, context);
            }
        }
    }
}

/// Builds the menu of the preset at `index`, anchored to `target`. The app opens
/// it for [`Event::TogglePresetMenu`].
pub fn preset_menu(target: Rectangle, index: usize, context: &mut AppContext) -> Menu {
    Menu::new(
        target,
        ViewId::PresetMenu,
        MenuKind::Contextual,
        vec![EntryKind::Command(
            fl!("frontlight-preset-remove"),
            EntryId::RemovePreset(index),
        )],
        context,
    )
}

/// Returns the rectangle of the whole display, the layout bounds of the window.
fn display_rect(context: &AppContext) -> Rectangle {
    let (width, height) = context.display.dims;
    Rectangle::new(Point::new(0, 0), Point::new(width as i32, height as i32))
}

/// Reads the ambient light level when the device has a light sensor.
fn lightsensor_level(context: &mut AppContext) -> Option<u16> {
    if context.device.has_lightsensor() {
        context.device.lightsensor_mut().level().ok()
    } else {
        None
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for FrontlightView {}

#[async_trait::async_trait(?Send)]
impl View for FrontlightView {
    fn stop_jobs(&self) {
        self.adapter.stop_jobs();
    }

    fn take_background_jobs(&mut self, jobs: &mut Vec<crate::runtime::Job>) {
        self.adapter.take_background_jobs(jobs);
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, _bus, rq, context), fields(event = ?evt), ret(level=tracing::Level::TRACE)))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        hub: &Hub,
        _bus: &mut Bus,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        if let Event::Select(EntryId::RemovePreset(index)) = evt {
            if *index < context.settings.frontlight_presets.len() {
                context.settings.frontlight_presets.remove(*index);
                self.rebuild(hub, rq, context);
            }
            return true;
        }

        if let Event::Gesture(GestureEvent::Tap(point)) = evt
            && !self.adapter.component().footprint().includes(*point)
        {
            self.handle_output(PanelOutput::Close, hub, rq, context);
            return true;
        }

        let (handled, outputs) = self.adapter.dispatch(evt, hub, rq, context).await;
        self.sync_rect();
        for output in outputs {
            self.handle_output(output, hub, rq, context);
        }
        handled || matches!(evt, Event::Gesture(_))
    }

    fn render(&self, context: &mut AppContext, rect: Rectangle) {
        self.adapter.render(context, rect);
    }

    fn render_rect(&self, rect: &Rectangle) -> Rectangle {
        self.adapter.render_rect(rect)
    }

    fn rect(&self) -> &Rectangle {
        &self.rect
    }

    fn rect_mut(&mut self) -> &mut Rectangle {
        &mut self.rect
    }

    fn children(&self) -> &Vec<Box<dyn View>> {
        self.adapter.children()
    }

    fn children_mut(&mut self) -> &mut Vec<Box<dyn View>> {
        self.adapter.children_mut()
    }

    fn id(&self) -> Id {
        self.adapter.id()
    }

    fn resize(
        &mut self,
        _rect: Rectangle,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        self.fit_window(hub, rq, context);
    }

    fn is_background(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::frontlight::LightLevel;
    use crate::view::component::{AnyComponent, KOBO_SCREENS};
    use std::collections::VecDeque;

    fn panel(view: &FrontlightView) -> &Panel {
        view.adapter.component()
    }

    fn height(rect: &Rectangle) -> i32 {
        rect.max.y - rect.min.y
    }

    fn center(rect: &Rectangle) -> Point {
        Point::new((rect.min.x + rect.max.x) / 2, (rect.min.y + rect.max.y) / 2)
    }

    fn contains(outer: &Rectangle, inner: &Rectangle) -> bool {
        inner.min.x >= outer.min.x
            && inner.min.y >= outer.min.y
            && inner.max.x <= outer.max.x
            && inner.max.y <= outer.max.y
    }

    /// The rectangles of the children of the node at `path` below `node`, in
    /// child order. An empty path names `node` itself.
    fn child_rects_at(node: &dyn AnyComponent, path: &[usize]) -> Vec<Rectangle> {
        let mut rects = Vec::new();
        let Some((first, rest)) = path.split_first() else {
            node.for_each_child_ref(&mut |child: &dyn AnyComponent| rects.push(*child.rect()));
            return rects;
        };
        let mut index = 0;
        node.for_each_child_ref(&mut |child: &dyn AnyComponent| {
            if index == *first {
                rects = child_rects_at(child, rest);
            }
            index += 1;
        });
        rects
    }

    /// The rectangle of the node at the non-empty `path` below `node`.
    fn rect_at(node: &dyn AnyComponent, path: &[usize]) -> Rectangle {
        let (last, parent) = path.split_last().expect("the path names a child");
        child_rects_at(node, parent)[*last]
    }

    fn sliders(panel: &Panel) -> Vec<Rectangle> {
        let mut rects = vec![*panel.intensity.rect()];
        if let Some(warmth) = &panel.warmth {
            rects.push(*warmth.rect());
        }
        rects
    }

    /// The knob of the intensity slider: the slider's travel holds the fill, the
    /// knob and the value, and the slider holds the track and the travel.
    fn knob(view: &FrontlightView) -> Rectangle {
        rect_at(&panel(view).intensity, &[1, 1, 1])
    }

    fn plus_point(view: &FrontlightView) -> Point {
        let rect = *panel(view).intensity.rect();
        Point::new(rect.max.x - 1, (rect.min.y + rect.max.y) / 2)
    }

    fn presets(count: usize) -> Vec<LightPreset> {
        (0..count)
            .map(|index| LightPreset {
                timestamp: index as u16,
                ..Default::default()
            })
            .collect()
    }

    fn laid_out(
        context: &mut AppContext,
        presets: Vec<LightPreset>,
        natural_light: bool,
        width: i32,
        height: i32,
    ) -> FrontlightView {
        context.display.dims = (width as _, height as _);
        context.settings.frontlight_presets = presets;
        let state = State {
            levels: context.device.frontlight().levels(),
            natural_light,
            presets: context.settings.frontlight_presets.clone(),
            presets_page: 0,
        };
        FrontlightView::from_state(context, state)
    }

    fn drain_levels(rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::view::HubMessage>) {
        while rx.try_recv().is_ok() {}
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn plus_tap_on_intensity_slider_sends_increased_intensity() {
        let mut context = create_test_context().await;
        let (hub, mut rx) = crate::view::hub_channel();
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let mut window = FrontlightView::new(&mut context);
        let plus = plus_point(&window);
        let before = f32::from(window.state.levels.intensity);
        assert!(before < 100.0, "test needs headroom below the maximum");

        crate::view::handle_event(
            &mut window,
            &Event::Gesture(GestureEvent::Tap(plus)),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        let mut sent = None;
        while let Ok(message) = rx.try_recv() {
            if let Event::SetFrontlightLevels(levels) = message.into_parts().0 {
                sent = Some(levels);
            }
        }
        let sent = sent.expect("plus tap sends SetFrontlightLevels");
        assert_eq!(f32::from(sent.intensity), before + 1.0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutdown_reaches_the_flash_timer_of_the_tree() {
        let mut context = create_test_context().await;
        let (hub, _rx) = crate::view::hub_channel();
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();
        let mut window = FrontlightView::new(&mut context);
        let plus = plus_point(&window);
        crate::view::handle_event(
            &mut window,
            &Event::Gesture(GestureEvent::Tap(plus)),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        let mut jobs = Vec::new();
        crate::view::cancel_view_jobs(&window);
        crate::view::take_view_jobs(&mut window, &mut jobs);

        assert_eq!(jobs.len(), 1);
    }

    /// Enough presets for several pages on the test display.
    const PAGED_PRESETS: usize = 40;

    /// Swipes west over the presets row, which turns it to the next page.
    async fn swipe_presets_west(window: &mut FrontlightView, hub: &Hub, context: &mut AppContext) {
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();
        let start = center(panel(window).presets.as_ref().expect("presets row").rect());
        crate::view::handle_event(
            window,
            &Event::Gesture(GestureEvent::Swipe {
                dir: crate::geom::Dir::West,
                start,
                end: start,
            }),
            hub,
            &mut bus,
            &mut rq,
            context,
        )
        .await;
    }

    /// Holds the first preset the row shows and returns its index, read from the
    /// menu that the hold asks for.
    async fn first_visible_preset_index(
        window: &mut FrontlightView,
        hub: &Hub,
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::view::HubMessage>,
        context: &mut AppContext,
    ) -> usize {
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();
        let first = *panel(window)
            .presets
            .as_ref()
            .expect("presets row")
            .visible_presets()
            .first()
            .expect("a visible preset")
            .rect();
        crate::view::handle_event(
            window,
            &Event::Gesture(GestureEvent::HoldFingerShort(center(&first), 0)),
            hub,
            &mut bus,
            &mut rq,
            context,
        )
        .await;
        let mut index = None;
        while let Ok(message) = rx.try_recv() {
            if let Event::TogglePresetMenu(_, found) = message.into_parts().0 {
                index = Some(found);
            }
        }
        index.expect("holding a preset opens its menu")
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn turned_presets_page_survives_load() {
        let mut context = create_test_context().await;
        let (hub, mut rx) = crate::view::hub_channel();
        let mut rq = RenderQueue::new();
        let mut window = laid_out(&mut context, presets(PAGED_PRESETS), false, 600, 800);

        swipe_presets_west(&mut window, &hub, &mut context).await;
        assert_eq!(window.state.presets_page, 1);
        let before = first_visible_preset_index(&mut window, &hub, &mut rx, &mut context).await;
        assert!(before > 0, "the second page starts after the first");

        window.handle_output(PanelOutput::Load(0), &hub, &mut rq, &mut context);
        assert_eq!(window.state.presets_page, 1);
        let after = first_visible_preset_index(&mut window, &hub, &mut rx, &mut context).await;
        assert_eq!(after, before);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn turned_presets_page_survives_save() {
        let mut context = create_test_context().await;
        let (hub, _rx) = crate::view::hub_channel();
        let mut rq = RenderQueue::new();
        let mut window = laid_out(&mut context, presets(PAGED_PRESETS), false, 600, 800);

        swipe_presets_west(&mut window, &hub, &mut context).await;
        window.handle_output(PanelOutput::Save, &hub, &mut rq, &mut context);
        assert_eq!(window.state.presets_page, 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn tap_outside_window_emits_close() {
        let mut context = create_test_context().await;
        let (hub, mut rx) = crate::view::hub_channel();
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let mut window = FrontlightView::new(&mut context);
        crate::view::handle_event(
            &mut window,
            &Event::Gesture(GestureEvent::Tap(Point::new(0, 0))),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        let mut closed = false;
        while let Ok(message) = rx.try_recv() {
            closed |= matches!(message.into_parts().0, Event::Close(ViewId::Frontlight));
        }
        assert!(closed);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn tap_on_close_button_emits_close() {
        let mut context = create_test_context().await;
        let (hub, mut rx) = crate::view::hub_channel();
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        let mut window = FrontlightView::new(&mut context);
        let point = center(&rect_at(&panel(&window).title, &[1]));
        crate::view::handle_event(
            &mut window,
            &Event::Gesture(GestureEvent::Tap(point)),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        let mut closed = false;
        while let Ok(message) = rx.try_recv() {
            closed |= matches!(message.into_parts().0, Event::Close(ViewId::Frontlight));
        }
        assert!(closed);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn guess_button_is_inert_with_fewer_than_two_presets() {
        let mut context = create_test_context().await;
        let (hub, mut rx) = crate::view::hub_channel();
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();

        for count in [0usize, 1] {
            let mut window = laid_out(&mut context, presets(count), false, 600, 800);
            let point = center(panel(&window).guess.rect());
            crate::view::handle_event(
                &mut window,
                &Event::Gesture(GestureEvent::Tap(point)),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await;
            assert!(rx.try_recv().is_err());
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn rect_and_rect_mut_are_the_panel_and_resize_restores_it() {
        let mut context = create_test_context().await;
        let (hub, _rx) = crate::view::hub_channel();
        let mut rq = RenderQueue::new();

        let mut window = FrontlightView::new(&mut context);
        let frame = panel(&window).footprint();
        assert_eq!(*window.rect(), frame);
        assert_eq!(*window.rect_mut(), frame);

        *window.rect_mut() += Point::new(10, 10);
        assert_eq!(window.rect().min, frame.min + Point::new(10, 10));

        let display = *window.adapter.rect();
        window.resize(display, &hub, &mut rq, &mut context);
        assert_eq!(*window.rect(), frame);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn save_with_no_presets_grows_window_and_queues_render() {
        let mut context = create_test_context().await;
        let (hub, _rx) = crate::view::hub_channel();
        let mut rq = RenderQueue::new();
        context.settings.frontlight_presets.clear();

        let mut window = FrontlightView::new(&mut context);
        let old = *window.rect();
        window.handle_output(PanelOutput::Save, &hub, &mut rq, &mut context);

        assert_eq!(context.settings.frontlight_presets.len(), 1);
        assert!(height(window.rect()) > height(&old));
        assert!(
            rq.values()
                .flatten()
                .any(|(id, rect)| id.is_none() && *rect == old)
        );
        assert!(
            rq.values()
                .flatten()
                .any(|(id, _)| *id == Some(window.id()))
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn removing_last_preset_removes_row_and_exposes_old_rect() {
        let mut context = create_test_context().await;
        let (hub, _rx) = crate::view::hub_channel();
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();
        context.settings.frontlight_presets = vec![LightPreset::default()];

        let mut window = FrontlightView::new(&mut context);
        let old = *window.rect();
        crate::view::handle_event(
            &mut window,
            &Event::Select(EntryId::RemovePreset(0)),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        assert!(context.settings.frontlight_presets.is_empty());
        assert!(height(window.rect()) < height(&old));
        assert!(
            rq.values()
                .flatten()
                .any(|(id, rect)| id.is_none() && *rect == old)
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn loading_preset_sends_levels_and_rebuilds_with_the_new_slider_value() {
        let mut context = create_test_context().await;
        let (hub, mut rx) = crate::view::hub_channel();
        let mut rq = RenderQueue::new();
        let preset = |intensity: f32| LightPreset {
            frontlight_levels: LightLevels {
                intensity: LightLevel::from(intensity),
                warmth: LightLevel::from(0.0),
            },
            ..Default::default()
        };
        context.settings.frontlight_presets = vec![preset(10.0), preset(90.0)];

        let mut window = FrontlightView::new(&mut context);
        window.handle_output(PanelOutput::Load(0), &hub, &mut rq, &mut context);
        let low = knob(&window);
        drain_levels(&mut rx);

        rq = RenderQueue::new();
        window.handle_output(PanelOutput::Load(1), &hub, &mut rq, &mut context);
        let high = knob(&window);

        let mut sent = None;
        while let Ok(message) = rx.try_recv() {
            if let Event::SetFrontlightLevels(levels) = message.into_parts().0 {
                sent = Some(levels);
            }
        }
        let sent = sent.expect("loading a preset sends SetFrontlightLevels");
        assert_eq!(f32::from(sent.intensity), 90.0);
        assert_eq!(f32::from(window.state.levels.intensity), 90.0);
        assert!(high.min.x > low.min.x);
        assert!(
            rq.values()
                .flatten()
                .any(|(id, rect)| *id == Some(window.id()) && *rect == *window.rect())
        );
    }

    /// Every supported screen in both orientations. Natural light is only
    /// combined with screens of devices that have it, so the 600x800 size,
    /// used only by devices without natural light, skips that case.
    #[tokio::test]
    async fn window_fits_every_screen_size() {
        let mut context = create_test_context().await;
        for (portrait_width, portrait_height) in KOBO_SCREENS {
            let natural_light_cases: &[bool] = if (portrait_width, portrait_height) == (600, 800) {
                &[false]
            } else {
                &[false, true]
            };
            for (width, height_px) in [
                (portrait_width, portrait_height),
                (portrait_height, portrait_width),
            ] {
                for &natural_light in natural_light_cases {
                    for count in [0usize, 1, 3] {
                        let view = laid_out(
                            &mut context,
                            presets(count),
                            natural_light,
                            width,
                            height_px,
                        );
                        let component = panel(&view);
                        let frame = component.footprint();
                        let em = view.metrics.em;
                        let small = view.metrics.small;
                        let display =
                            Rectangle::new(Point::new(0, 0), Point::new(width, height_px));

                        assert!(contains(&display, &frame));
                        assert_eq!(*view.rect(), frame);
                        assert_eq!(frame.min.x, em);
                        assert_eq!(frame.max.x, width - em);
                        let expected_y = (height_px - height(&frame)) / 3;
                        assert!((frame.min.y - expected_y).abs() <= 1);

                        let expected_rows = 3 + i32::from(natural_light) + i32::from(count > 0);
                        assert_eq!(height(&frame), expected_rows * small + 2 * em);

                        assert_eq!(component.warmth.is_some(), natural_light);
                        assert_eq!(component.warmth_label.is_some(), natural_light);
                        assert_eq!(component.presets.is_some(), count > 0);

                        let title = *component.title.rect();
                        let sliders = sliders(component);
                        let save = *component.save.rect();
                        let guess = *component.guess.rect();
                        let presets_rect =
                            component.presets.as_ref().map(|presets| *presets.rect());

                        let buttons = Rectangle::new(
                            Point::new(save.min.x - 2 * em, save.max.y - small),
                            Point::new(guess.max.x + 2 * em, save.max.y),
                        );

                        let mut rows = vec![title];
                        rows.extend(&sliders);
                        rows.push(buttons);
                        if let Some(presets) = presets_rect {
                            rows.push(presets);
                        }
                        for row in &rows {
                            assert!(contains(&frame, row));
                        }
                        for pair in rows.windows(2) {
                            assert!(pair[0].max.y <= pair[1].min.y);
                        }

                        assert_eq!(title.min.x, frame.min.x);
                        assert_eq!(title.max.x, frame.max.x);
                        assert_eq!(buttons.min.x, frame.min.x + em);
                        assert_eq!(buttons.max.x, frame.max.x - em);
                        for slider in &sliders {
                            assert!(contains(&frame, slider));
                        }
                        assert!(contains(&frame, &save));
                        assert!(contains(&frame, &guess));

                        for child in child_rects_at(&component.title, &[]) {
                            assert!(contains(&frame, &child));
                        }
                        for child in child_rects_at(&component.intensity, &[]) {
                            assert!(contains(&frame, &child));
                        }
                        if let Some(warmth) = &component.warmth {
                            for child in child_rects_at(warmth, &[]) {
                                assert!(contains(&frame, &child));
                            }
                        }
                        for child in child_rects_at(&component.save, &[]) {
                            assert!(contains(&frame, &child));
                        }
                        for child in child_rects_at(&component.guess, &[]) {
                            assert!(contains(&frame, &child));
                        }
                        if let Some(presets) = &component.presets {
                            for child in child_rects_at(presets, &[]) {
                                assert!(contains(&frame, &child));
                            }
                        }
                        for child in child_rects_at(&component.title, &[]) {
                            assert!(contains(&title, &child));
                        }
                        assert!(contains(&buttons, &save));
                        assert!(contains(&buttons, &guess));
                        assert!(contains(&sliders[0], &knob(&view)));

                        let share_left = sliders
                            .iter()
                            .all(|slider| slider.min.x == sliders[0].min.x);
                        assert!(share_left);

                        if natural_light {
                            let labels = [
                                *component.intensity_label.rect(),
                                *component
                                    .warmth_label
                                    .as_ref()
                                    .expect("warmth label")
                                    .rect(),
                            ];
                            let mut label_rights = Vec::new();
                            for (index, label) in labels.iter().enumerate() {
                                assert!(contains(&frame, label));
                                assert!(label.min.x >= frame.min.x + em);
                                assert!(
                                    (center(label).y - center(&sliders[index]).y).abs() <= 1,
                                    "label {index} is not centred on its slider"
                                );
                                label_rights.push(label.max.x);
                            }
                            assert_eq!(label_rights[0], label_rights[1]);
                            assert_eq!(sliders[0].min.x - label_rights[0], em);
                        }
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn rebuilding_with_the_first_preset_adds_a_row_and_grows_the_window() {
        let mut context = create_test_context().await;
        let hub = crate::view::hub_channel().0;
        let mut rq = RenderQueue::new();
        let mut view = laid_out(&mut context, Vec::new(), false, 600, 800);
        let before = height(view.rect());
        assert!(panel(&view).presets.is_none());

        context.settings.frontlight_presets = presets(1);
        view.rebuild(&hub, &mut rq, &mut context);
        assert!(panel(&view).presets.is_some());
        assert_eq!(height(view.rect()) - before, view.metrics.small);

        context.settings.frontlight_presets.clear();
        view.rebuild(&hub, &mut rq, &mut context);
        assert!(panel(&view).presets.is_none());
        assert_eq!(height(view.rect()), before);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn plus_on_intensity_emits_increased_levels() {
        let mut context = create_test_context().await;
        let (hub, mut rx) = crate::view::hub_channel();
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();
        context.display.dims = (600, 800);
        let levels = LightLevels {
            intensity: LightLevel::from(10.0),
            warmth: LightLevel::from(0.0),
        };
        let state = State {
            levels,
            natural_light: false,
            presets: Vec::new(),
            presets_page: 0,
        };
        let mut view = FrontlightView::from_state(&mut context, state);
        let plus = plus_point(&view);
        crate::view::handle_event(
            &mut view,
            &Event::Gesture(GestureEvent::Tap(plus)),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;

        let mut sent = None;
        while let Ok(message) = rx.try_recv() {
            if let Event::SetFrontlightLevels(levels) = message.into_parts().0 {
                sent = Some(levels);
            }
        }
        let sent = sent.expect("plus tap sends SetFrontlightLevels");
        assert_eq!(f32::from(sent.intensity), 11.0);
    }

    fn plus_point_of(rect: &Rectangle) -> Point {
        Point::new(rect.max.x - 1, center(rect).y)
    }

    async fn tap(view: &mut FrontlightView, point: Point, hub: &Hub, context: &mut AppContext) {
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();
        crate::view::handle_event(
            view,
            &Event::Gesture(GestureEvent::Tap(point)),
            hub,
            &mut bus,
            &mut rq,
            context,
        )
        .await;
    }

    fn take_levels(
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<crate::view::HubMessage>,
    ) -> Option<LightLevels> {
        let mut sent = None;
        while let Ok(message) = rx.try_recv() {
            if let Event::SetFrontlightLevels(levels) = message.into_parts().0 {
                sent = Some(levels);
            }
        }
        sent
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn tapping_save_adds_a_preset() {
        let mut context = create_test_context().await;
        let (hub, _rx) = crate::view::hub_channel();
        context.settings.frontlight_presets.clear();
        let mut window = FrontlightView::new(&mut context);

        let save = center(panel(&window).save.rect());
        tap(&mut window, save, &hub, &mut context).await;

        assert_eq!(context.settings.frontlight_presets.len(), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn tapping_guess_applies_levels() {
        let mut context = create_test_context().await;
        let (hub, mut rx) = crate::view::hub_channel();
        let mut window = laid_out(&mut context, presets(2), false, 600, 800);
        drain_levels(&mut rx);

        let guess = center(panel(&window).guess.rect());
        tap(&mut window, guess, &hub, &mut context).await;

        let sent = take_levels(&mut rx).expect("guess tap sends SetFrontlightLevels");
        assert_eq!(window.state.levels.intensity, sent.intensity);
        assert_eq!(window.state.levels.warmth, sent.warmth);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn tapping_second_preset_loads_its_levels() {
        let mut context = create_test_context().await;
        let (hub, mut rx) = crate::view::hub_channel();
        let preset = |intensity: f32| LightPreset {
            frontlight_levels: LightLevels {
                intensity: LightLevel::from(intensity),
                warmth: LightLevel::from(5.0),
            },
            ..Default::default()
        };
        context.settings.frontlight_presets = vec![preset(10.0), preset(90.0)];
        let stored = context.settings.frontlight_presets.clone();
        let mut window = laid_out(&mut context, stored, false, 1264, 1680);
        drain_levels(&mut rx);
        let second = *panel(&window)
            .presets
            .as_ref()
            .expect("presets row")
            .visible_presets()
            .get(1)
            .expect("second preset")
            .rect();

        tap(&mut window, center(&second), &hub, &mut context).await;

        assert_eq!(f32::from(window.state.levels.intensity), 90.0);
        let sent = take_levels(&mut rx).expect("load tap sends SetFrontlightLevels");
        assert_eq!(f32::from(sent.intensity), 90.0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn sliders_change_only_their_own_level() {
        let mut context = create_test_context().await;
        let (hub, mut rx) = crate::view::hub_channel();
        let levels = LightLevels {
            intensity: LightLevel::from(10.0),
            warmth: LightLevel::from(20.0),
        };
        let state = || State {
            levels,
            natural_light: true,
            presets: Vec::new(),
            presets_page: 0,
        };

        let mut window = FrontlightView::from_state(&mut context, state());
        let warmth_plus = plus_point_of(panel(&window).warmth.as_ref().expect("warmth").rect());
        tap(&mut window, warmth_plus, &hub, &mut context).await;
        let sent = take_levels(&mut rx).expect("warmth plus sends levels");
        assert_eq!(f32::from(sent.warmth), 21.0);
        assert_eq!(f32::from(sent.intensity), 10.0);

        let mut window = FrontlightView::from_state(&mut context, state());
        let intensity_plus = plus_point(&window);
        tap(&mut window, intensity_plus, &hub, &mut context).await;
        let sent = take_levels(&mut rx).expect("intensity plus sends levels");
        assert_eq!(f32::from(sent.intensity), 11.0);
        assert_eq!(f32::from(sent.warmth), 20.0);
    }
}
