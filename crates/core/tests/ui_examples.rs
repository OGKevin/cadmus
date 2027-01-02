//! Compiled examples embedded in `docs/src/contributing/ui.md`.
//!
//! The only inline comments in this file are the `// ANCHOR:` and
//! `// ANCHOR_END:` markers around the line ranges `ui.md` includes, because every shown region is
//! real, compiled and tested code.

#![cfg(any(
    feature = "emulator",
    all(
        feature = "deviceless",
        not(any(feature = "kobo", feature = "emulator"))
    )
))]

use std::path::{Path, PathBuf};

use cadmus_core::device::{AppContext, AppDevice, DeviceIdentity as _};
use cadmus_core::fl;
use cadmus_core::framebuffer::UpdateMode;
use cadmus_core::geom::{Point, Rectangle};
use cadmus_core::gesture::GestureEvent;
use cadmus_core::settings::LightPreset;
use cadmus_core::view::component::{
    Button, Changed, Children, Closed, Component, Content, Ctx, Frame, Label, LaidOut,
    LegacyAdapter, Node, SliderWithButtons, Stack, Tapped, TitleBar, node, spacer,
};
use cadmus_core::view::{Bus, Event, Hub, Id, RenderData, RenderQueue, View, ViewId, hub_channel};
use taffy::{AlignItems, FlexDirection, JustifyContent, LengthPercentage, Size, Style};

// ANCHOR: counter
/// What a [`Counter`] reports to its owner: the count after a tap.
///
/// The owner never learns that the counter has buttons. It only sees this type,
/// which is the counter's [`Component::Output`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CountChanged {
    /// The new count.
    pub count: i32,
}

/// A number between a minus and a plus button.
///
/// The counter owns its children as fields. The order of the fields is the
/// order the children are painted in and, with the default layout, the order
/// they are placed in. `output = CountChanged` makes the derive write the
/// `Component` impl, which takes its style from the `#[style]` field.
#[derive(Component)]
#[component(output = CountChanged)]
pub struct Counter {
    /// Where the layout placed the counter. Only the layout writes it.
    #[rect]
    rect: LaidOut,
    /// Reports [`Tapped`], which the derive passes to `on_decrement`.
    #[child(on = Self::on_decrement)]
    decrement: Button,
    /// Shows the count. A label reports nothing, so it names no handler.
    #[child]
    label: Label,
    /// Reports [`Tapped`], which the derive passes to `on_increment`.
    #[child(on = Self::on_increment)]
    increment: Button,
    /// Lays the three children out as a row.
    #[style]
    style: Style,
    /// The state that the label shows.
    count: i32,
}

impl Counter {
    /// A counter that starts at `count`. The first layout fills in the rectangles.
    pub fn new(count: i32) -> Self {
        Self {
            rect: LaidOut::default(),
            decrement: Button::new(Content::Text("-".to_owned())),
            label: Label::new(count.to_string()),
            increment: Button::new(Content::Text("+".to_owned())),
            style: row_style(),
            count,
        }
    }

    /// The text the label shows.
    pub fn label(&self) -> &str {
        self.label.text()
    }

    /// Handles a tap on the minus button.
    ///
    /// `&mut self` is the whole counter, because the borrow of the button has
    /// ended by the time a handler runs.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(level = "trace", skip_all, fields(count = self.count))
    )]
    async fn on_decrement(&mut self, _: Tapped, ctx: &mut Ctx<CountChanged>) {
        self.set_count(self.count - 1, ctx);
    }

    /// Handles a tap on the plus button.
    ///
    /// The second argument is the button's output. [`Tapped`] carries no data,
    /// so it is ignored.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(level = "trace", skip_all, fields(count = self.count))
    )]
    async fn on_increment(&mut self, _: Tapped, ctx: &mut Ctx<CountChanged>) {
        self.set_count(self.count + 1, ctx);
    }

    /// Stores the count and shows it.
    ///
    /// The label may change width, so the layout is marked dirty. The paint
    /// request repaints the counter's own rectangle, and `emit` reports the new
    /// count to whoever owns the counter.
    fn set_count(&mut self, count: i32, ctx: &mut Ctx<CountChanged>) {
        self.count = count;
        self.label.set_text(count.to_string());
        ctx.mark_layout_dirty();
        ctx.request_paint(UpdateMode::Gui);
        ctx.emit(CountChanged { count });
    }
}

/// A centred row with 16 pixels between the children.
fn row_style() -> Style {
    Style {
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::CENTER,
        justify_content: JustifyContent::CENTER,
        gap: Size {
            width: LengthPercentage::length(16.0),
            height: LengthPercentage::length(16.0),
        },
        ..Style::default()
    }
}
// ANCHOR_END: counter

// ANCHOR: view
/// What the [`Panel`] reports to the view that owns it.
///
/// The panel cannot reach the settings or the device, so it says what the user
/// asked for and leaves acting on it to [`FrontlightView`].
pub enum PanelOutput {
    /// The close button was tapped.
    Close,
    /// The slider moved to this intensity.
    Intensity(f32),
    /// The current intensity should be saved as a preset.
    Save,
}

/// The framed window: a title, a slider and a save button.
///
/// It arranges its children in more than one direct row or column, so it writes
/// its own `Component` impl with a custom `layout` instead of using
/// `#[component(output = ...)]`.
#[derive(Component)]
pub struct Panel {
    /// The whole display, which is larger than the visible window.
    #[rect]
    rect: LaidOut,
    /// The border around the other children. It comes first, because fields are
    /// painted in order and the frame must not cover its content.
    #[child]
    frame: Frame,
    /// Reports [`Closed`] when its close button is tapped.
    #[child(on = Self::on_close)]
    title: TitleBar,
    /// Reports [`Changed`]. Its own two buttons stay private to it.
    #[child(on = Self::on_intensity)]
    intensity: SliderWithButtons,
    /// Reports [`Tapped`].
    #[child(on = Self::on_save)]
    save: Button,
}

impl Panel {
    /// A panel whose slider shows `intensity`, sized for a display of `dpi`.
    pub fn new(intensity: f32, dpi: u16) -> Self {
        Self {
            rect: LaidOut::default(),
            frame: Frame::new(dpi),
            title: TitleBar::new(fl!("frontlight-title"), dpi),
            intensity: SliderWithButtons::new(intensity, 0.0, 100.0, dpi),
            save: Button::new(Content::Text(fl!("frontlight-save"))),
        }
    }

    /// The visible window: the rectangle of the frame, not of the display.
    pub fn footprint(&self) -> Rectangle {
        *self.frame.rect()
    }

    /// Passes the close request on to the view.
    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    async fn on_close(&mut self, _: Closed, ctx: &mut Ctx<PanelOutput>) {
        ctx.emit(PanelOutput::Close);
    }

    /// Reports the slider's new value. The view does not need to know whether
    /// the user dragged the knob or tapped a button.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(level = "trace", skip_all, fields(changed = ?changed))
    )]
    async fn on_intensity(&mut self, changed: Changed, ctx: &mut Ctx<PanelOutput>) {
        ctx.emit(PanelOutput::Intensity(changed.value));
    }

    /// Passes the save request on to the view, which can write the settings.
    #[cfg_attr(feature = "tracing", tracing::instrument(level = "trace", skip_all))]
    async fn on_save(&mut self, _: Tapped, ctx: &mut Ctx<PanelOutput>) {
        ctx.emit(PanelOutput::Save);
    }
}

impl Component for Panel {
    type Output = PanelOutput;

    /// Places the framed column one third down the display.
    ///
    /// The two spacers share the free height 1:2. `Stack` and `spacer` only
    /// describe positions: they own nothing, so rearranging them changes no
    /// field and no handler. `node` borrows a child for the layout pass.
    fn layout(&self) -> Node<'_> {
        Stack::column([
            spacer(1.0),
            self.frame.around(
                Stack::column([node(&self.title), node(&self.intensity), node(&self.save)])
                    .gap(16.0)
                    .padding(16.0),
            ),
            spacer(2.0),
        ])
        .with_style(Style {
            flex_grow: 1.0,
            ..Style::default()
        })
        .into()
    }

    /// Makes the panel's own box a column, so that the stack inside it fills the
    /// height.
    fn style(&self) -> Style {
        Style {
            flex_direction: FlexDirection::Column,
            ..Style::default()
        }
    }
}

/// What the window shows. The panel is built from it and never read back.
struct State {
    /// The intensity the slider shows.
    intensity: f32,
}

/// Marks the view as one of the remaining legacy views. The `expect` fails the
/// lint once the marker is no longer needed.
#[expect(deprecated)]
impl cadmus_core::view::LegacyView for FrontlightView {}

/// The window as the rest of the app sees it.
///
/// The app's view tree still holds legacy views, so this one owns the component
/// tree through a [`LegacyAdapter`] and applies what the tree reports.
pub struct FrontlightView {
    /// Owns the panel, lays it out and passes events to it.
    adapter: LegacyAdapter<Panel>,
    /// A copy of the panel's footprint, returned from [`View::rect`].
    rect: Rectangle,
    /// The source of truth that `rebuild` makes a new panel from.
    state: State,
    /// Kept for `rebuild`, which has to size a new panel.
    dpi: u16,
}

impl FrontlightView {
    /// Builds the window from the settings and lays it out in the whole display.
    ///
    /// The mapper is `|_| None`, because this view handles every output itself
    /// in `handle_output` instead of turning outputs into events.
    pub fn new(context: &mut AppContext) -> Self {
        let dpi = context.device.dpi();
        let state = State {
            intensity: context.settings.frontlight_levels.intensity.into(),
        };
        let adapter = LegacyAdapter::new(
            Panel::new(state.intensity, dpi),
            display_rect(context),
            |_| None,
        )
        .laid_out(context);
        let rect = adapter.component().footprint();
        Self {
            adapter,
            rect,
            state,
            dpi,
        }
    }

    /// Replaces the panel with one built from the state, lays it out and queues
    /// a repaint.
    fn rebuild(&mut self, hub: &Hub, rq: &mut RenderQueue, context: &mut AppContext) {
        *self.adapter.component_mut() = Panel::new(self.state.intensity, self.dpi);
        self.adapter.resize(display_rect(context), hub, rq, context);
        self.rect = self.adapter.component().footprint();
        rq.add(RenderData::new(self.id(), self.rect, UpdateMode::Gui));
    }

    /// Applies one output of the panel. This is the only place that needs the
    /// settings and the hub.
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
            PanelOutput::Intensity(value) => {
                self.state.intensity = value;
                let mut levels = context.settings.frontlight_levels;
                levels.intensity = value.into();
                hub.send(Event::SetFrontlightLevels(levels).into()).ok();
            }
            PanelOutput::Save => {
                let mut frontlight_levels = context.settings.frontlight_levels;
                frontlight_levels.intensity = self.state.intensity.into();
                context.settings.frontlight_presets.push(LightPreset {
                    frontlight_levels,
                    ..Default::default()
                });
                self.rebuild(hub, rq, context);
            }
        }
    }
}

/// Connects the legacy view tree to the adapter. Only `handle_event` does more
/// than forward the call.
#[async_trait::async_trait(?Send)]
impl View for FrontlightView {
    /// Passes the event to the panel, then applies the outputs it returns.
    async fn handle_event(
        &mut self,
        evt: &Event,
        hub: &Hub,
        _bus: &mut Bus,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        let (handled, outputs) = self.adapter.dispatch(evt, hub, rq, context).await;
        self.rect = self.adapter.component().footprint();
        for output in outputs {
            self.handle_output(output, hub, rq, context);
        }
        handled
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
}
// ANCHOR_END: view

fn display_rect(context: &AppContext) -> Rectangle {
    let (width, height) = context.display.dims;
    Rectangle::new(Point::new(0, 0), Point::new(width as i32, height as i32))
}

#[cfg(feature = "emulator")]
fn test_device() -> AppDevice {
    use cadmus_core::device::EmulatorDevice;
    use cadmus_core::framebuffer::Pixmap;
    EmulatorDevice::new(Box::new(Pixmap::new(600, 800, 1)))
}

#[cfg(all(
    feature = "deviceless",
    not(any(feature = "kobo", feature = "emulator"))
))]
fn test_device() -> AppDevice {
    use std::sync::LazyLock;

    static ICONS: LazyLock<()> = LazyLock::new(|| {
        use cadmus_core::device::DevicePaths as _;
        use std::os::unix::fs::symlink;
        let device = <AppDevice as Default>::default();
        let install_dir = device.install_dir();
        std::fs::create_dir_all(&install_dir).expect("create deviceless install directory");
        let root = PathBuf::from(
            std::env::var("TEST_ROOT_DIR").expect("TEST_ROOT_DIR must be set for tests"),
        );
        let icons = std::fs::canonicalize(root.join("icons")).expect("bundled icons directory");
        symlink(icons, install_dir.join("icons"))
            .expect("link bundled icons into install directory");
    });
    LazyLock::force(&ICONS);
    <AppDevice as Default>::default()
}

async fn test_context() -> AppContext {
    use cadmus_core::DictionaryDb;
    use cadmus_core::context::Context;
    use cadmus_core::crypto::init_crypto_provider;
    use cadmus_core::db::Database;
    use cadmus_core::device::DeviceHardware as _;
    use cadmus_core::device::leds::StatusLed;
    use cadmus_core::font::Fonts;
    use cadmus_core::library::Library;
    use cadmus_core::settings::Settings;

    init_crypto_provider();
    let root =
        PathBuf::from(std::env::var("TEST_ROOT_DIR").expect("TEST_ROOT_DIR must be set for tests"));
    std::env::set_current_dir(&root).expect("the emulator reads icons from the current directory");
    let device = test_device();
    let mut database = Database::new(":memory:").await.expect("in-memory database");
    let mut settings = Settings::default();
    let encryption = cadmus_core::encryption::Encryption::development();
    database
        .init(&device, 0, &mut settings, &encryption)
        .await
        .expect("database migrations");
    let status_led = StatusLed::new(device.device_leds());
    let dictionary_db = DictionaryDb::open(":memory:")
        .await
        .expect("in-memory dictionary database");
    let library = Library::new(Path::new("/tmp"), &database, "test")
        .await
        .expect("library");
    let fonts = Fonts::load_from(root).expect("fonts");
    Context::new(
        device,
        library,
        database,
        encryption,
        dictionary_db,
        settings,
        fonts,
        status_led,
    )
    .await
}

#[tokio::test]
async fn counter_taps_change_the_label() {
    let mut context = test_context().await;
    let (hub, _hub_rx) = hub_channel();
    let mut rq = RenderQueue::new();
    let mut adapter = LegacyAdapter::new(Counter::new(0), display_rect(&context), |_| None)
        .laid_out(&mut context);

    assert_eq!(adapter.component().label(), "0");

    let plus = Event::Gesture(GestureEvent::Tap(
        adapter.component().increment.rect().center(),
    ));
    let (handled, outputs) = adapter.dispatch(&plus, &hub, &mut rq, &mut context).await;
    assert!(handled);
    assert_eq!(outputs, vec![CountChanged { count: 1 }]);
    assert_eq!(adapter.component().label(), "1");

    let minus = Event::Gesture(GestureEvent::Tap(
        adapter.component().decrement.rect().center(),
    ));
    let (handled, outputs) = adapter.dispatch(&minus, &hub, &mut rq, &mut context).await;
    assert!(handled);
    assert_eq!(outputs, vec![CountChanged { count: 0 }]);
    assert_eq!(adapter.component().label(), "0");
}

#[tokio::test]
async fn frontlight_view_builds_and_lays_out_from_state() {
    let mut context = test_context().await;
    let dpi = context.device.dpi();
    let state = State { intensity: 30.0 };
    let adapter = LegacyAdapter::new(
        Panel::new(state.intensity, dpi),
        display_rect(&context),
        |_| None,
    )
    .laid_out(&mut context);
    let panel = adapter.component().footprint();
    let display = display_rect(&context);
    assert!(display.contains(&panel));
    assert!(panel.width() > 0);
    assert!(panel.height() > 0);

    let (hub, _hub_rx) = hub_channel();
    let mut rq = RenderQueue::new();
    let mut view = FrontlightView::new(&mut context);
    assert_eq!(view.rect, view.adapter.component().footprint());

    view.handle_output(PanelOutput::Intensity(40.0), &hub, &mut rq, &mut context);
    assert_eq!(view.state.intensity, 40.0);

    let presets = context.settings.frontlight_presets.len();
    view.handle_output(PanelOutput::Save, &hub, &mut rq, &mut context);
    assert_eq!(context.settings.frontlight_presets.len(), presets + 1);
}
