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
use cadmus_core::framebuffer::UpdateMode;
use cadmus_core::geom::{Point, Rectangle};
use cadmus_core::gesture::GestureEvent;
use cadmus_core::input::FingerStatus;
use cadmus_core::settings::LightPreset;
use cadmus_core::view::component::{
    AnyComponent, Button, Changed, Component, Content, Ctx, Frame, Label, LaidOut, LegacyAdapter,
    SliderWithButtons, SliderWithButtonsMessage, Spacer, Stack, TitleBar,
};
use cadmus_core::view::{Bus, Event, Hub, Id, RenderData, RenderQueue, View, ViewId, hub_channel};
use taffy::AlignItems;

// ANCHOR: counter
#[derive(Clone)]
pub enum Message {
    Increment,
    Decrement,
}

#[derive(Component)]
pub struct Counter {
    #[rect]
    rect: LaidOut,
    #[child]
    row: Stack<Message>,
    count: i32,
}

impl Counter {
    pub fn new(count: i32) -> Self {
        Self {
            rect: LaidOut::default(),
            row: Self::build(count),
            count,
        }
    }

    pub fn label(&self) -> String {
        self.count.to_string()
    }

    fn build(count: i32) -> Stack<Message> {
        Stack::row()
            .gap(16.0)
            .align_items(AlignItems::CENTER)
            .child(Button::new(
                Content::Text("-".to_owned()),
                Message::Decrement,
            ))
            .child(Label::new(count.to_string()))
            .child(Button::new(
                Content::Text("+".to_owned()),
                Message::Increment,
            ))
    }
}

impl Component for Counter {
    type Message = Message;

    fn update(&mut self, msg: Message, ctx: &mut Ctx<Message>) {
        match msg {
            Message::Increment => self.count += 1,
            Message::Decrement => self.count -= 1,
        }
        self.row = Self::build(self.count);
        ctx.mark_layout_dirty();
        ctx.request_paint(UpdateMode::Gui);
    }
}
// ANCHOR_END: counter

// ANCHOR: view
#[derive(Clone)]
enum FrontlightMessage {
    Close,
    Intensity(SliderWithButtonsMessage),
    Save,
}

struct State {
    intensity: f32,
}

fn build(state: &State, dpi: u16) -> Stack<FrontlightMessage> {
    let title = TitleBar::new("Frontlight", FrontlightMessage::Close, dpi);
    let slider = SliderWithButtons::new(state.intensity, 0.0, 100.0, dpi);
    let sliders =
        Stack::<FrontlightMessage>::column().child_map(slider, FrontlightMessage::Intensity);
    let buttons = Stack::<FrontlightMessage>::row().child(Button::new(
        Content::Text(String::from("Save")),
        FrontlightMessage::Save,
    ));
    let body = Stack::<FrontlightMessage>::column()
        .child(title)
        .child(sliders)
        .child(buttons);
    let panel = Frame::<FrontlightMessage>::new(dpi).child(body);
    Stack::column()
        .child(Spacer::grow(1.0))
        .child(panel)
        .child(Spacer::grow(2.0))
}

#[expect(deprecated)]
impl cadmus_core::view::LegacyView for FrontlightView {}

pub struct FrontlightView {
    adapter: LegacyAdapter<Stack<FrontlightMessage>>,
    rect: Rectangle,
    state: State,
    dpi: u16,
}

impl FrontlightView {
    pub fn new(context: &mut AppContext) -> Self {
        let dpi = context.device.dpi();
        let state = State {
            intensity: context.settings.frontlight_levels.intensity.into(),
        };
        let adapter = LegacyAdapter::new(build(&state, dpi), display_rect(context), |_| None)
            .laid_out(context);
        let rect = panel_rect(adapter.component());
        Self {
            adapter,
            rect,
            state,
            dpi,
        }
    }

    fn rebuild(&mut self, hub: &Hub, rq: &mut RenderQueue, context: &mut AppContext) {
        *self.adapter.component_mut() = build(&self.state, self.dpi);
        self.adapter.resize(display_rect(context), hub, rq, context);
        self.rect = panel_rect(self.adapter.component());
        rq.add(RenderData::new(self.id(), self.rect, UpdateMode::Gui));
    }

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
                self.state.intensity = changed.value;
                let mut levels = context.settings.frontlight_levels;
                levels.intensity = changed.value.into();
                hub.send(Event::SetFrontlightLevels(levels).into()).ok();
            }
            FrontlightMessage::Intensity(_) => {}
            FrontlightMessage::Save => {
                let mut levels = context.settings.frontlight_levels;
                levels.intensity = self.state.intensity.into();
                context.settings.frontlight_presets.push(LightPreset {
                    frontlight_levels: levels,
                    ..Default::default()
                });
                self.rebuild(hub, rq, context);
            }
        }
    }
}

#[async_trait::async_trait(?Send)]
impl View for FrontlightView {
    async fn handle_event(
        &mut self,
        evt: &Event,
        hub: &Hub,
        bus: &mut Bus,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        let (handled, messages) = self.adapter.dispatch(evt, hub, bus, rq, context).await;
        self.rect = panel_rect(self.adapter.component());
        for message in messages {
            self.handle_message(message, hub, rq, context);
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

fn panel_rect(root: &dyn AnyComponent) -> Rectangle {
    let mut index = 0;
    let mut panel = None;
    root.for_each_child_ref(&mut |child: &dyn AnyComponent| {
        if index == 1 {
            panel = Some(*child.rect());
        }
        index += 1;
    });
    panel.expect("the root of the frontlight tree holds the panel")
}

fn display_rect(context: &AppContext) -> Rectangle {
    let (width, height) = context.display.dims;
    Rectangle::new(Point::new(0, 0), Point::new(width as i32, height as i32))
}

fn child_rects(root: &dyn AnyComponent) -> Vec<Rectangle> {
    let mut rects = Vec::new();
    root.for_each_child_ref(&mut |child: &dyn AnyComponent| rects.push(*child.rect()));
    rects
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
    let mut bus = Bus::new();
    let mut rq = RenderQueue::new();
    let mut adapter = LegacyAdapter::new(Counter::new(0), display_rect(&context), |_| None)
        .laid_out(&mut context);

    assert_eq!(adapter.component().label(), "0");

    let rects = child_rects(&adapter.component().row);
    assert_eq!(rects.len(), 3);
    let plus = Event::Gesture(GestureEvent::Tap(rects[2].center()));
    let (handled, messages) = adapter
        .dispatch(&plus, &hub, &mut bus, &mut rq, &mut context)
        .await;
    assert!(handled);
    assert!(messages.is_empty());
    assert_eq!(adapter.component().label(), "1");

    let rects = child_rects(&adapter.component().row);
    let minus = Event::Gesture(GestureEvent::Tap(rects[0].center()));
    let (handled, messages) = adapter
        .dispatch(&minus, &hub, &mut bus, &mut rq, &mut context)
        .await;
    assert!(handled);
    assert!(messages.is_empty());
    assert_eq!(adapter.component().label(), "0");
}

#[tokio::test]
async fn frontlight_view_builds_and_lays_out_from_state() {
    let mut context = test_context().await;
    let dpi = context.device.dpi();
    let state = State { intensity: 30.0 };
    let adapter = LegacyAdapter::new(build(&state, dpi), display_rect(&context), |_| None)
        .laid_out(&mut context);
    let panel = panel_rect(adapter.component());
    let display = display_rect(&context);
    assert!(display.contains(&panel));
    assert!(panel.width() > 0);
    assert!(panel.height() > 0);

    let (hub, _hub_rx) = hub_channel();
    let mut rq = RenderQueue::new();
    let mut view = FrontlightView::new(&mut context);
    assert_eq!(view.rect, panel_rect(view.adapter.component()));

    view.handle_message(
        FrontlightMessage::Intensity(SliderWithButtonsMessage::Changed(Changed {
            value: 40.0,
            status: FingerStatus::Up,
        })),
        &hub,
        &mut rq,
        &mut context,
    );
    assert_eq!(view.state.intensity, 40.0);

    let presets = context.settings.frontlight_presets.len();
    view.handle_message(FrontlightMessage::Save, &hub, &mut rq, &mut context);
    assert_eq!(context.settings.frontlight_presets.len(), presets + 1);
}
