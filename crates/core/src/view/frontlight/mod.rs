//! The frontlight view. Everything it shows is a component tree; only the
//! outer [`FrontlightView`] is still a legacy [`View`], because the app's view
//! tree only accepts legacy views until the new top-level View type replaces
//! the legacy trait. That shell owns the tree through a [`LegacyAdapter`] and
//! applies the tree's messages to the device and the settings.
//!
//! The tree is built by [`build`] from the view state out of the generic
//! components only: [`Stack`], [`Frame`], [`Spacer`], [`TitleBar`], [`Label`],
//! [`Button`], [`SliderWithButtons`] and [`PresetsList`]. It is a full-display
//! column of a spacer, the framed panel and a spacer. The spacers share the free
//! height 1:2, which puts the panel one third down the screen. Taffy lays out
//! every row, so nothing here does coordinate arithmetic.
//!
//! The tree holds no state of its own that the view needs to read back. A change
//! of levels or presets rebuilds the tree from [`State`] and lays it out again.

use taffy::{
    AlignItems, Dimension, FlexDirection, JustifyContent, LengthPercentage, LengthPercentageAuto,
    Position, Rect, Size, Style,
};

use crate::device::{
    AppContext, DeviceCapabilities as _, DeviceHardware as _, DeviceIdentity as _,
};
use crate::font::{NORMAL_STYLE, font_from_style};
use crate::framebuffer::UpdateMode;
use crate::frontlight::{Frontlight as _, LightLevels};
use crate::geom::{Point, Rectangle};
use crate::gesture::GestureEvent;
use crate::lightsensor::LightSensor as _;
use crate::settings::{LightPreset, guess_frontlight};
use crate::unit::scale_by_dpi;
use crate::view::component::{
    AnyComponent, Button, Content, Frame, Label, LegacyAdapter, PresetsList, PresetsMessage,
    SliderWithButtons, SliderWithButtonsMessage, Spacer, Stack, TitleBar,
};
use crate::view::{
    Bus, EntryId, Event, Hub, Id, RenderData, RenderQueue, SMALL_BAR_HEIGHT, THICKNESS_LARGE, View,
    ViewId,
};

/// Messages emitted by the component tree.
#[derive(Debug, Clone)]
enum FrontlightMessage {
    /// Close the window.
    Close,
    /// Save the current levels as a new preset.
    Save,
    /// Guess the levels from the light sensor and the presets.
    Guess,
    /// Load the preset at the given index.
    Load(usize),
    /// Open the menu of the preset at the given index, anchored to a rectangle.
    Menu(Rectangle, usize),
    /// The presets row turned to the page at this zero-based index.
    Page(usize),
    /// A message from the intensity slider.
    Intensity(SliderWithButtonsMessage),
    /// A message from the warmth slider.
    Warmth(SliderWithButtonsMessage),
}

/// What the component tree shows. [`build`] derives the whole tree from it.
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
        let mut widest = |texts: &[&str]| {
            texts
                .iter()
                .map(|text| font.plan(text, None, None).width)
                .max()
                .unwrap_or(0)
        };
        let label_width = widest(&["Intensity", "Warmth"]);
        let button_label_width = widest(&["Save", "Guess"]);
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

/// A style of auto width and the given fixed height that never shrinks.
fn fixed_height(height: i32) -> Style {
    Style {
        size: Size {
            width: Dimension::auto(),
            height: Dimension::length(height as f32),
        },
        flex_shrink: 0.0,
        ..Style::default()
    }
}

/// The index of the panel among the children of the root of [`build`].
const PANEL_INDEX: usize = 1;

/// Builds the whole component tree for `state`.
///
/// ```text
/// Stack::column                          the display
/// ├─ Spacer::grow(1)                     free height, one share
/// ├─ Frame                               the panel: em margins left and right
/// │  └─ Stack::column                    padding em minus the border
/// │     ├─ TitleBar                      bleeds over the padding to the border
/// │     ├─ Stack::row                    the sliders block, gap em
/// │     │  ├─ Stack::column              the labels, only with natural light
/// │     │  │  └─ Stack::row              one per label, centred on its slider
/// │     │  │     └─ Label
/// │     │  └─ Stack::column              the sliders
/// │     │     └─ SliderWithButtons       intensity, then warmth with natural light
/// │     ├─ Stack::row                    the buttons: Save, Guess
/// │     │  └─ Button
/// │     └─ PresetsList                   only with at least one preset
/// └─ Spacer::grow(2)                     free height, two shares
/// ```
///
/// The panel is the child at [`PANEL_INDEX`] of the returned root. The panel's
/// padding is an em on every side counted from the outside of its border, so the
/// rows keep the geometry they have without a border: the title spans the full
/// panel width and the rows are an em inside it.
fn build(state: &State, metrics: &Metrics) -> Stack<FrontlightMessage> {
    let em = metrics.em as f32;
    let small = metrics.small;

    let title =
        TitleBar::new("Frontlight", FrontlightMessage::Close, metrics.dpi).with_style(Style {
            position: Position::Relative,
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            margin: Rect {
                left: LengthPercentageAuto::length(-em),
                right: LengthPercentageAuto::length(-em),
                top: LengthPercentageAuto::length(-em),
                bottom: LengthPercentageAuto::length(0.0),
            },
            padding: Rect {
                left: LengthPercentage::length(0.0),
                right: LengthPercentage::length(0.0),
                top: LengthPercentage::length(em),
                bottom: LengthPercentage::length(0.0),
            },
            ..fixed_height(small + metrics.em)
        });

    let slider = |value: f32| {
        SliderWithButtons::new(value, 0.0, 100.0, metrics.dpi).with_style(fixed_height(small))
    };
    let mut sliders = Stack::<FrontlightMessage>::column()
        .with_style(Style {
            flex_grow: 1.0,
            ..Style::default()
        })
        .child_map(
            slider(f32::from(state.levels.intensity)),
            FrontlightMessage::Intensity,
        );
    if state.natural_light {
        sliders = sliders.child_map(
            slider(f32::from(state.levels.warmth)),
            FrontlightMessage::Warmth,
        );
    }

    let mut sliders_block = Stack::<FrontlightMessage>::row()
        .align_items(AlignItems::START)
        .gap(em);
    if state.natural_light {
        let label_row = |text: &'static str| {
            Stack::<FrontlightMessage>::row()
                .with_style(fixed_height(small))
                .align_items(AlignItems::CENTER)
                .child(Label::new(text))
        };
        sliders_block = sliders_block.child(
            Stack::<FrontlightMessage>::column()
                .with_style(Style {
                    size: Size {
                        width: Dimension::length(metrics.label_width as f32),
                        height: Dimension::auto(),
                    },
                    flex_shrink: 0.0,
                    ..Style::default()
                })
                .align_items(AlignItems::FLEX_END)
                .child(label_row("Intensity"))
                .child(label_row("Warmth")),
        );
    }
    let sliders_block = sliders_block.child(sliders);

    let button_style = Style {
        size: Size {
            width: Dimension::length((metrics.button_label_width + 2 * metrics.em) as f32),
            height: Dimension::length((4 * metrics.x_height) as f32),
        },
        flex_shrink: 0.0,
        ..Style::default()
    };
    let buttons = Stack::<FrontlightMessage>::row()
        .with_style(Style {
            padding: Rect {
                left: LengthPercentage::length(2.0 * em),
                right: LengthPercentage::length(2.0 * em),
                top: LengthPercentage::length(0.0),
                bottom: LengthPercentage::length(0.0),
            },
            ..fixed_height(small)
        })
        .align_items(AlignItems::FLEX_END)
        .justify_content(JustifyContent::SPACE_BETWEEN)
        .child(
            Button::new(Content::Text(String::from("Save")), FrontlightMessage::Save)
                .with_style(button_style.clone()),
        )
        .child(
            Button::new(
                Content::Text(String::from("Guess")),
                FrontlightMessage::Guess,
            )
            .with_style(button_style)
            .disabled(state.presets.len() < 2),
        );

    let mut body = Stack::<FrontlightMessage>::column()
        .padding((metrics.em - metrics.thickness) as f32)
        .child(title)
        .child(sliders_block)
        .child(buttons);
    if !state.presets.is_empty() {
        let side = LengthPercentageAuto::length((metrics.thickness + 4 * metrics.em) as f32);
        let presets = PresetsList::new(&state.presets, metrics.dpi)
            .with_page(state.presets_page)
            .with_style(Style {
                margin: Rect {
                    left: side,
                    right: side,
                    top: LengthPercentageAuto::length(0.0),
                    bottom: LengthPercentageAuto::length(0.0),
                },
                ..fixed_height(small)
            });
        body = body.child_map(presets, |message| match message {
            PresetsMessage::Load(index) => FrontlightMessage::Load(index),
            PresetsMessage::Menu(rect, index) => FrontlightMessage::Menu(rect, index),
            PresetsMessage::Page(page) => FrontlightMessage::Page(page),
        });
    }

    let side = LengthPercentageAuto::length(em);
    let panel = Frame::<FrontlightMessage>::new(metrics.dpi)
        .with_style(Style {
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.0,
            margin: Rect {
                left: side,
                right: side,
                top: LengthPercentageAuto::length(0.0),
                bottom: LengthPercentageAuto::length(0.0),
            },
            ..Style::default()
        })
        .child(body);

    Stack::column()
        .child(Spacer::grow(1.0))
        .child(panel)
        .child(Spacer::grow(2.0))
}

/// Returns the laid-out rectangle of the panel, the child at [`PANEL_INDEX`] of
/// the root that [`build`] returns. The tree is type-erased, so the panel is
/// found by its place in the tree.
fn panel_rect(root: &dyn AnyComponent) -> Rectangle {
    let mut index = 0;
    let mut panel = None;
    root.for_each_child_ref(&mut |child: &dyn AnyComponent| {
        if index == PANEL_INDEX {
            panel = Some(*child.rect());
        }
        index += 1;
    });
    panel.expect("the root of the frontlight tree holds the panel")
}

/// Window that shows the frontlight component tree and handles its messages.
///
/// The adapter maps no messages to events: every message is handled in
/// [`FrontlightView::handle_message`], which needs the device and settings.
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
    adapter: LegacyAdapter<Stack<FrontlightMessage>>,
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
        let adapter = LegacyAdapter::new(build(&state, &metrics), display_rect(context), |_| None)
            .laid_out(context);
        let rect = panel_rect(adapter.component());
        FrontlightView {
            adapter,
            rect,
            state,
            metrics,
        }
    }

    /// Copies the panel's laid-out rectangle into the window's footprint.
    fn sync_rect(&mut self) {
        self.rect = panel_rect(self.adapter.component());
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
        *self.adapter.component_mut() = build(&self.state, &self.metrics);
        self.fit_window(hub, rq, context);
    }

    /// Queues a repaint of the visible panel.
    fn redraw(&self, rq: &mut RenderQueue) {
        rq.add(RenderData::new(self.id(), *self.rect(), UpdateMode::Gui));
    }

    /// Applies one message from the component. Messages that need the device
    /// or the settings are handled here; the rest become events for the hub.
    fn handle_message(
        &mut self,
        message: FrontlightMessage,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        match message {
            FrontlightMessage::Close => {
                hub.send(Event::Close(ViewId::Frontlight).into()).ok();
            }
            FrontlightMessage::Intensity(SliderWithButtonsMessage::Changed(changed)) => {
                self.state.levels.intensity = changed.value.into();
                hub.send(Event::SetFrontlightLevels(self.state.levels).into())
                    .ok();
            }
            FrontlightMessage::Warmth(SliderWithButtonsMessage::Changed(changed)) => {
                self.state.levels.warmth = changed.value.into();
                hub.send(Event::SetFrontlightLevels(self.state.levels).into())
                    .ok();
            }
            FrontlightMessage::Intensity(_) | FrontlightMessage::Warmth(_) => {}
            FrontlightMessage::Menu(rect, index) => {
                hub.send(Event::TogglePresetMenu(rect, index).into()).ok();
            }
            FrontlightMessage::Page(page) => self.state.presets_page = page,
            FrontlightMessage::Load(index) => {
                let Some(preset) = context.settings.frontlight_presets.get(index) else {
                    return;
                };
                let levels = preset.frontlight_levels;
                self.state.levels = levels;
                self.rebuild(hub, rq, context);
                hub.send(Event::SetFrontlightLevels(levels).into()).ok();
            }
            FrontlightMessage::Guess => {
                let level = lightsensor_level(context);
                if let Some(levels) = guess_frontlight(level, &context.settings.frontlight_presets)
                {
                    self.state.levels = levels;
                    self.rebuild(hub, rq, context);
                    hub.send(Event::SetFrontlightLevels(levels).into()).ok();
                }
            }
            FrontlightMessage::Save => {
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
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, hub, bus, rq, context), fields(event = ?evt), ret(level=tracing::Level::TRACE)))]
    async fn handle_event(
        &mut self,
        evt: &Event,
        hub: &Hub,
        bus: &mut Bus,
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
            && !panel_rect(self.adapter.component()).includes(*point)
        {
            self.handle_message(FrontlightMessage::Close, hub, rq, context);
            return true;
        }

        let (handled, messages) = self.adapter.dispatch(evt, hub, bus, rq, context).await;
        self.sync_rect();
        for message in messages {
            self.handle_message(message, hub, rq, context);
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
    use crate::view::component::KOBO_SCREENS;
    use std::collections::VecDeque;

    /// The body of the panel: the title, the sliders block, the buttons and the
    /// presets when there are any.
    const BODY: [usize; 2] = [PANEL_INDEX, 0];
    const TITLE: [usize; 3] = [PANEL_INDEX, 0, 0];
    const SLIDERS_BLOCK: [usize; 3] = [PANEL_INDEX, 0, 1];
    const BUTTONS: [usize; 3] = [PANEL_INDEX, 0, 2];
    const PRESETS: usize = 3;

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

    fn path(prefix: &[usize], tail: &[usize]) -> Vec<usize> {
        prefix.iter().chain(tail).copied().collect()
    }

    fn root(view: &FrontlightView) -> &Stack<FrontlightMessage> {
        view.adapter.component()
    }

    /// The sliders column: the last child of the sliders block, which the labels
    /// column precedes with natural light.
    fn sliders_column(natural_light: bool) -> Vec<usize> {
        path(&SLIDERS_BLOCK, &[usize::from(natural_light)])
    }

    fn intensity_slider(view: &FrontlightView) -> Vec<usize> {
        path(&sliders_column(view.state.natural_light), &[0])
    }

    /// The knob of the intensity slider: the slider's travel holds the fill, the
    /// knob and the value, and the slider holds the track and the travel.
    fn knob(view: &FrontlightView) -> Rectangle {
        rect_at(root(view), &path(&intensity_slider(view), &[1, 1, 1]))
    }

    fn plus_point(view: &FrontlightView) -> Point {
        let rect = rect_at(root(view), &intensity_slider(view));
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

    /// Enough presets for several pages on the test display.
    const PAGED_PRESETS: usize = 40;

    /// Swipes west over the presets row, which turns it to the next page.
    async fn swipe_presets_west(window: &mut FrontlightView, hub: &Hub, context: &mut AppContext) {
        let mut bus: Bus = VecDeque::new();
        let mut rq = RenderQueue::new();
        let start = center(&rect_at(root(window), &path(&BODY, &[PRESETS])));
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
        let first = child_rects_at(root(window), &path(&BODY, &[PRESETS, 0]))[1];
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

        window.handle_message(FrontlightMessage::Load(0), &hub, &mut rq, &mut context);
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
        window.handle_message(FrontlightMessage::Save, &hub, &mut rq, &mut context);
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
        let point = center(&rect_at(root(&window), &path(&TITLE, &[1])));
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
            let point = center(&rect_at(root(&window), &path(&BUTTONS, &[1])));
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
        let panel = rect_at(root(&window), &[PANEL_INDEX]);
        assert_eq!(*window.rect(), panel);
        assert_eq!(*window.rect_mut(), panel);

        *window.rect_mut() += Point::new(10, 10);
        assert_eq!(window.rect().min, panel.min + Point::new(10, 10));

        let display = *window.adapter.rect();
        window.resize(display, &hub, &mut rq, &mut context);
        assert_eq!(*window.rect(), panel);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn save_with_no_presets_grows_window_and_queues_render() {
        let mut context = create_test_context().await;
        let (hub, _rx) = crate::view::hub_channel();
        let mut rq = RenderQueue::new();
        context.settings.frontlight_presets.clear();

        let mut window = FrontlightView::new(&mut context);
        let old = *window.rect();
        window.handle_message(FrontlightMessage::Save, &hub, &mut rq, &mut context);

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
        window.handle_message(FrontlightMessage::Load(0), &hub, &mut rq, &mut context);
        let low = knob(&window);
        drain_levels(&mut rx);

        rq = RenderQueue::new();
        window.handle_message(FrontlightMessage::Load(1), &hub, &mut rq, &mut context);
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
                        let tree = root(&view);
                        let panel = rect_at(tree, &[PANEL_INDEX]);
                        let em = view.metrics.em;
                        let small = view.metrics.small;
                        let display =
                            Rectangle::new(Point::new(0, 0), Point::new(width, height_px));

                        assert!(contains(&display, &panel));
                        assert_eq!(*view.rect(), panel);
                        assert_eq!(panel.min.x, em);
                        assert_eq!(panel.max.x, width - em);
                        let expected_y = (height_px - height(&panel)) / 3;
                        assert!((panel.min.y - expected_y).abs() <= 1);

                        let expected_rows = 3 + i32::from(natural_light) + i32::from(count > 0);
                        assert_eq!(height(&panel), expected_rows * small + 2 * em);

                        let body = child_rects_at(tree, &BODY);
                        assert_eq!(body.len(), 3 + usize::from(count > 0));
                        let title = body[0];
                        let sliders_block = body[1];
                        let buttons = body[2];
                        let sliders = child_rects_at(tree, &sliders_column(natural_light));
                        assert_eq!(sliders.len(), 1 + usize::from(natural_light));

                        let mut rows = vec![title];
                        rows.extend(&sliders);
                        rows.push(buttons);
                        if count > 0 {
                            rows.push(body[PRESETS]);
                        }
                        for row in &rows {
                            assert!(contains(&panel, row));
                        }
                        for pair in rows.windows(2) {
                            assert!(pair[0].max.y <= pair[1].min.y);
                        }

                        assert_eq!(title.min.x, panel.min.x);
                        assert_eq!(title.max.x, panel.max.x);
                        assert_eq!(buttons.min.x, panel.min.x + em);
                        assert_eq!(buttons.max.x, panel.max.x - em);
                        assert!(contains(&panel, &sliders_block));

                        for owner in [&BODY[..], &TITLE, &SLIDERS_BLOCK, &BUTTONS] {
                            for child in child_rects_at(tree, owner) {
                                assert!(contains(&panel, &child));
                            }
                        }
                        for child in child_rects_at(tree, &path(&TITLE, &[])) {
                            assert!(contains(&title, &child));
                        }
                        for child in child_rects_at(tree, &BUTTONS) {
                            assert!(contains(&buttons, &child));
                        }
                        assert!(contains(&sliders[0], &knob(&view)));

                        let share_left = sliders
                            .iter()
                            .all(|slider| slider.min.x == sliders[0].min.x);
                        assert!(share_left);

                        if natural_light {
                            let labels_path = path(&SLIDERS_BLOCK, &[0]);
                            let rows = child_rects_at(tree, &labels_path);
                            assert_eq!(rows.len(), 2);
                            let mut label_rights = Vec::new();
                            for (index, row) in rows.iter().enumerate() {
                                let label = rect_at(tree, &path(&labels_path, &[index, 0]));
                                assert!(contains(row, &label));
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
        assert_eq!(child_rects_at(root(&view), &BODY).len(), 3);

        context.settings.frontlight_presets = presets(1);
        view.rebuild(&hub, &mut rq, &mut context);
        assert_eq!(child_rects_at(root(&view), &BODY).len(), 4);
        assert_eq!(height(view.rect()) - before, view.metrics.small);

        context.settings.frontlight_presets.clear();
        view.rebuild(&hub, &mut rq, &mut context);
        assert_eq!(child_rects_at(root(&view), &BODY).len(), 3);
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
}
