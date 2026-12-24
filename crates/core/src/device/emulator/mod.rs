//! Emulator device implementation (cfg-gated behind `emulator` feature).
//!
//! Screen rotation is intentionally unsupported: [`FBCanvas::rotation`] always
//! reports [`DEFAULT_ROTATION`] and rotation APIs are no-ops. This avoids
//! inconsistent state until faithful framebuffer and input tracking exists.

mod power;
mod rtc;
mod usb;

use crate::color::Color;
use crate::device::DeviceHardware as _;
use crate::device::battery::FakeBattery;
use crate::device::emulator::rtc::EmulatorRtc;
use crate::device::inhibitor::{Inhibitor, SoftSuspendName};
use crate::device::reschedule_auto_suspend_alarm;
use crate::device::types::FrontlightKind;
use crate::device::{AppContext, Model};
use crate::device::{
    DeviceCapabilities, DeviceIdentity, DeviceInput, DeviceLifecycle, DevicePaths, DeviceRotation,
    DeviceRuntime, EventOutcome, ExitStatus, InputSource,
};
use crate::framebuffer::{Framebuffer, UpdateMode, is_clipped};
use crate::frontlight::LightLevels;
use crate::geom::{Axis, Rectangle};
use crate::gesture::GestureEvent;
use crate::input::{ButtonCode, ButtonStatus, DeviceEvent, FingerStatus};
use crate::settings::IntermKind;
use crate::view::common::locate;
use crate::view::intermission::Intermission;
use crate::view::{Bus, EntryId, Event, Hub, RenderData, RenderQueue, View, broadcast_suspend};
use anyhow::{Context as ResultExt, Error};
use sdl3::Sdl;
use sdl3::VideoSubsystem;
use sdl3::event::Event as SdlEvent;
use sdl3::keyboard::{Keycode, Mod, Scancode};
use sdl3::pixels::{Color as SdlColor, PixelFormat};
use sdl3::rect::Point as SdlPoint;
use sdl3::rect::Rect as SdlRect;
use sdl3::render::{BlendMode, WindowCanvas, create_renderer};
use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;

const CLOCK_REFRESH_INTERVAL: Duration = Duration::from_secs(60);
const DEFAULT_ROTATION: i8 = 1;
const EMULATOR_WIDTH: u32 = 600;
const EMULATOR_HEIGHT: u32 = 800;

struct SendableSdl(Sdl);

/// SDL values are `!Send` (`PhantomData<*mut ()>`) because SDL's event queue
/// may only be pumped on the main thread. This wrapper exists solely to
/// satisfy the `InputSource: Send` bound: the value is created and touched
/// exclusively on the main thread, which owns the platform event queue.
unsafe impl Send for SendableSdl {}

struct SendableEventPump(sdl3::EventPump);

/// Same invariant as [`SendableSdl`]: the pump never leaves the main thread;
/// `Send` exists only for the `InputSource: Send` trait bound.
unsafe impl Send for SendableEventPump {}

impl std::ops::Deref for SendableEventPump {
    type Target = sdl3::EventPump;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for SendableEventPump {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

pub struct EmulatorInputSource {
    dpi: u16,
    sender: Option<UnboundedSender<DeviceEvent>>,
    sdl_context: Option<SendableSdl>,
    pump: Option<SendableEventPump>,
    hub: Option<Hub>,
    inhibitor: Option<Arc<Inhibitor>>,
    /// Owns the input-side jobs started by [`InputSource::start`].
    ///
    /// Held so `Drop` cancels them. The device (not `TaskManager`) owns these
    /// jobs, since they outlive every view.
    jobs: Vec<crate::runtime::Job>,
}

impl EmulatorInputSource {
    fn new(dpi: u16) -> Self {
        Self {
            dpi,
            sender: None,
            sdl_context: None,
            pump: None,
            hub: None,
            inhibitor: None,
            jobs: Vec::new(),
        }
    }

    fn new_with_sdl(dpi: u16, sdl_context: Sdl) -> Self {
        Self {
            dpi,
            sender: None,
            sdl_context: Some(SendableSdl(sdl_context)),
            pump: None,
            hub: None,
            inhibitor: None,
            jobs: Vec::new(),
        }
    }
}

impl Drop for EmulatorInputSource {
    fn drop(&mut self) {
        for job in self.jobs.drain(..) {
            job.cancel();
        }
    }
}

impl InputSource for EmulatorInputSource {
    /// No-op — emulator rotation is unsupported until touch mapping tracks rotation.
    fn set_rotation(&self, _n: i8) {}

    /// Drains pending SDL events into the hub and device-event channel.
    ///
    /// Runs on the main thread, driven by the app main loop: SDL's event
    /// queue may only be pumped there (`EventPump` is `!Send` for that
    /// reason), so the pump created in [`Self::start`] is stored on `self`
    /// and polled here instead of on a spawned thread.
    ///
    /// Async because the Spread/Pinch shortcuts hand off through
    /// [`send_input_hub_message`](crate::view::hub_message::send_input_hub_message),
    /// which awaits the SoftSuspend wake-lock confirmation.
    async fn pump(&mut self) {
        let (Some(hub), Some(inhibitor), Some(sender)) = (
            self.hub.clone(),
            self.inhibitor.clone(),
            self.sender.clone(),
        ) else {
            return;
        };
        let Some(event_pump) = self.pump.as_mut() else {
            return;
        };
        while let Some(sdl_evt) = event_pump.poll_event() {
            #[cfg(feature = "tracing")]
            tracing::trace_span!("sdl-event-loop", event = ?sdl_evt)
                .in_scope(|| tracing::trace!(event = ?sdl_evt, "handling event"));

            match sdl_evt {
                SdlEvent::Quit { .. }
                | SdlEvent::KeyDown {
                    keycode: Some(Keycode::Escape),
                    keymod: Mod::NOMOD,
                    ..
                } => {
                    hub.send(Event::Select(EntryId::Quit).into()).ok();
                    return;
                }
                SdlEvent::KeyUp {
                    scancode: Some(scancode),
                    keymod: Mod::NOMOD,
                    timestamp,
                    ..
                } => {
                    if let Some(code) = code_from_key(scancode) {
                        sender
                            .send(DeviceEvent::Button {
                                time: seconds(timestamp),
                                code,
                                status: ButtonStatus::Released,
                            })
                            .ok();
                    }
                }
                SdlEvent::KeyDown {
                    scancode: Some(scancode),
                    keymod,
                    timestamp,
                    repeat,
                    ..
                } => match keymod {
                    Mod::NOMOD => match scancode {
                        Scancode::S => {
                            hub.send(Event::Select(EntryId::TakeScreenshot).into()).ok();
                        }
                        Scancode::B
                        | Scancode::F
                        | Scancode::P
                        | Scancode::L
                        | Scancode::H
                        | Scancode::E
                        | Scancode::G => {
                            if let Some(code) = code_from_key(scancode) {
                                let status = if repeat {
                                    ButtonStatus::Repeated
                                } else {
                                    ButtonStatus::Pressed
                                };
                                sender
                                    .send(DeviceEvent::Button {
                                        time: seconds(timestamp),
                                        code,
                                        status,
                                    })
                                    .ok();
                            }
                        }
                        Scancode::I | Scancode::O => {
                            let mouse_state = event_pump.mouse_state();
                            let x = mouse_state.x() as i32;
                            let y = mouse_state.y() as i32;
                            let center = pt!(x, y);
                            if scancode == Scancode::I {
                                crate::view::hub_message::send_input_hub_message(
                                    &hub,
                                    &inhibitor,
                                    Event::Gesture(GestureEvent::Spread {
                                        center,
                                        factor: 2.0,
                                        axis: Axis::Diagonal,
                                    }),
                                )
                                .await;
                            } else {
                                crate::view::hub_message::send_input_hub_message(
                                    &hub,
                                    &inhibitor,
                                    Event::Gesture(GestureEvent::Pinch {
                                        center,
                                        factor: 0.5,
                                        axis: Axis::Diagonal,
                                    }),
                                )
                                .await;
                            }
                        }
                        _ => (),
                    },
                    Mod::LSHIFTMOD | Mod::RSHIFTMOD => match scancode {
                        Scancode::S => {
                            hub.send(
                                Event::Select(EntryId::ShowIntermission(IntermKind::Suspend))
                                    .into(),
                            )
                            .ok();
                        }
                        Scancode::P => {
                            hub.send(
                                Event::Select(EntryId::ShowIntermission(IntermKind::PowerOff))
                                    .into(),
                            )
                            .ok();
                        }
                        Scancode::C => {
                            hub.send(
                                Event::Select(EntryId::ShowIntermission(IntermKind::Share)).into(),
                            )
                            .ok();
                        }
                        _ => (),
                    },
                    _ => (),
                },
                _ => {
                    if let Some(dev_evt) = device_event(sdl_evt) {
                        sender.send(dev_evt).ok();
                    }
                }
            }
        }
    }

    fn start(
        &mut self,
        _display: crate::framebuffer::Display,
        _button_scheme: crate::settings::ButtonScheme,
        inhibitor: Arc<Inhibitor>,
    ) -> (Hub, crate::view::HubReceiver) {
        let (hub, rx) = crate::view::hub_channel();
        let (device_tx, device_rx) = tokio::sync::mpsc::unbounded_channel();
        self.sender = Some(device_tx);

        let (gesture_rx, gesture_job) =
            crate::gesture::GesturePipeline::start(device_rx, self.dpi).into_parts();
        self.jobs.push(gesture_job);
        let hub_clone = hub.clone();
        let gesture_inhibitor = Arc::clone(&inhibitor);

        self.jobs
            .push(crate::runtime::Job::spawn(move |cancel| async move {
                let mut gesture_rx = gesture_rx;
                while !cancel.is_cancelled() {
                    match gesture_rx.recv().await {
                        Some(event) => {
                            crate::view::hub_message::send_input_hub_message(
                                &hub_clone,
                                &gesture_inhibitor,
                                event,
                            )
                            .await;
                        }
                        None => break,
                    }
                }
            }));

        if let Some(sendable_sdl) = self.sdl_context.take() {
            self.pump = Some(SendableEventPump(
                sendable_sdl.0.event_pump().expect("SDL3 event pump failed"),
            ));
            self.hub = Some(hub.clone());
            self.inhibitor = Some(inhibitor);
        }

        let hub_clone = hub.clone();
        self.jobs
            .push(crate::runtime::Job::spawn(move |cancel| async move {
                loop {
                    tokio::select! {
                        () = tokio::time::sleep(CLOCK_REFRESH_INTERVAL) => {
                            hub_clone.send(Event::ClockTick.into()).ok();
                        }
                        () = cancel.cancelled() => break,
                    }
                }
            }));

        (hub, rx)
    }

    /// Forwards the event to the SDL device-event channel started by [`Self::start`].
    fn send_device(&self, event: DeviceEvent) {
        if let Some(sender) = self.sender.as_ref() {
            sender.send(event).ok();
        }
    }
}

/// SDL window-backed framebuffer for the emulator.
///
/// Rotation is unsupported: [`Framebuffer::rotation`] always returns
/// [`DEFAULT_ROTATION`] and [`Framebuffer::set_rotation`] is a no-op.
///
/// The canvas must use SDL's software renderer: accelerated backends clear
/// undefined regions on partial presents, so the UI goes black between
/// updates that only redraw part of the framebuffer.
pub struct FBCanvas {
    pub canvas: WindowCanvas,
    clip: Option<Rectangle>,
}

unsafe impl Send for FBCanvas {}

#[async_trait::async_trait(?Send)]
impl Framebuffer for FBCanvas {
    fn set_pixel(&mut self, x: u32, y: u32, color: Color) {
        if is_clipped(self.clip, x, y) {
            return;
        }
        let [red, green, blue] = color.rgb();
        self.canvas.set_draw_color(SdlColor::RGB(red, green, blue));
        self.canvas
            .draw_point(SdlPoint::new(x as i32, y as i32))
            .unwrap();
    }

    fn set_blended_pixel(&mut self, x: u32, y: u32, color: Color, alpha: f32) {
        if is_clipped(self.clip, x, y) {
            return;
        }
        let [red, green, blue] = color.rgb();
        self.canvas
            .set_draw_color(SdlColor::RGBA(red, green, blue, (alpha * 255.0) as u8));
        self.canvas
            .draw_point(SdlPoint::new(x as i32, y as i32))
            .unwrap();
    }

    fn invert_region(&mut self, rect: &Rectangle) {
        let width = rect.width();
        let s_rect = Some(SdlRect::new(rect.min.x, rect.min.y, width, rect.height()));
        if let Ok(data) = read_rgb24_pixels(&self.canvas, s_rect) {
            for y in rect.min.y..rect.max.y {
                let v = (y - rect.min.y) as u32;
                for x in rect.min.x..rect.max.x {
                    let u = (x - rect.min.x) as u32;
                    let addr = 3 * (v * width + u);
                    let red = data[addr as usize];
                    let green = data[(addr + 1) as usize];
                    let blue = data[(addr + 2) as usize];
                    let mut color = Color::Rgb(red, green, blue);
                    color.invert();
                    self.set_pixel(x as u32, y as u32, color);
                }
            }
        }
    }

    fn shift_region(&mut self, rect: &Rectangle, drift: u8) {
        let width = rect.width();
        let s_rect = Some(SdlRect::new(rect.min.x, rect.min.y, width, rect.height()));
        if let Ok(data) = read_rgb24_pixels(&self.canvas, s_rect) {
            for y in rect.min.y..rect.max.y {
                let v = (y - rect.min.y) as u32;
                for x in rect.min.x..rect.max.x {
                    let u = (x - rect.min.x) as u32;
                    let addr = 3 * (v * width + u);
                    let red = data[addr as usize];
                    let green = data[(addr + 1) as usize];
                    let blue = data[(addr + 2) as usize];
                    let mut color = Color::Rgb(red, green, blue);
                    color.shift(drift);
                    self.set_pixel(x as u32, y as u32, color);
                }
            }
        }
    }

    fn update(&mut self, _rect: &Rectangle, _mode: UpdateMode) -> Result<u32, Error> {
        self.canvas.present();
        Ok(crate::chrono::Local::now().timestamp_subsec_millis())
    }

    async fn wait(&self, _tok: u32) -> Result<i32, Error> {
        Ok(1)
    }

    fn save(&self, path: &str) -> Result<(), Error> {
        let (width, height) = self.dims();
        let file =
            File::create(path).with_context(|| format!("can't create output file {}", path))?;
        let mut encoder = crate::png::Encoder::new(file, width, height);
        encoder.set_depth(crate::png::BitDepth::Eight);
        encoder.set_color(crate::png::ColorType::Rgb);
        let mut writer = encoder
            .write_header()
            .with_context(|| format!("can't write PNG header for {}", path))?;
        let data =
            read_rgb24_pixels(&self.canvas, Some(self.canvas.viewport())).unwrap_or_default();
        writer
            .write_image_data(&data)
            .with_context(|| format!("can't write PNG data to {}", path))?;
        Ok(())
    }

    fn rotation(&self) -> i8 {
        DEFAULT_ROTATION
    }

    fn set_rotation(&mut self, _n: i8) -> Result<(u32, u32), Error> {
        Ok(self.dims())
    }

    fn set_monochrome(&mut self, _enable: bool) {}
    fn set_dithered(&mut self, _enable: bool) {}
    fn set_inverted(&mut self, _enable: bool) {}
    fn monochrome(&self) -> bool {
        false
    }
    fn dithered(&self) -> bool {
        false
    }
    fn inverted(&self) -> bool {
        false
    }
    fn width(&self) -> u32 {
        self.canvas.window().size().0
    }
    fn height(&self) -> u32 {
        self.canvas.window().size().1
    }
    fn clip(&self) -> Option<Rectangle> {
        self.clip
    }
    fn set_clip(&mut self, clip: Option<Rectangle>) {
        self.clip = clip;
    }
}

pub struct EmulatorDevice {
    dims: (u32, u32),
    dpi: u16,
    framebuffer: Box<dyn Framebuffer + Send>,
    battery: Arc<FakeBattery>,
    frontlight: LightLevels,
    lightsensor: u16,
    wifi_manager: Arc<crate::device::wifi::NoopWifiManager>,
    usb_manager: Arc<crate::device::emulator::usb::EmulatorUsbManager>,
    power_manager: Arc<crate::device::emulator::power::EmulatorPowerManager>,
    leds: Arc<crate::device::leds::NoopLeds>,
    rtc: Arc<EmulatorRtc>,
    time_manager: crate::time_manager::TimeManager<EmulatorRtc>,
    input: EmulatorInputSource,
    sleeps_safely_on_external_power: bool,
}

impl Default for EmulatorDevice {
    fn default() -> Self {
        let sdl_context = sdl3::init().expect("SDL3 init failed");
        let video_subsystem = sdl_context
            .video()
            .expect("SDL3 video subsystem init failed");
        let canvas = create_emulator_canvas(&video_subsystem);
        Self::from_sdl_canvas(canvas, sdl_context)
    }
}

impl EmulatorDevice {
    pub fn new(framebuffer: Box<dyn Framebuffer + Send>) -> Self {
        let dims = framebuffer.dims();
        let dpi = 167;
        let rtc = Arc::new(EmulatorRtc::new());
        let time_manager = crate::time_manager::TimeManager::new(rtc.clone(), |_| Ok(()));
        Self {
            dims,
            dpi,
            framebuffer,
            battery: Arc::new(FakeBattery::new()),
            frontlight: LightLevels::default(),
            lightsensor: 0,
            wifi_manager: Arc::new(crate::device::wifi::NoopWifiManager::default()),
            usb_manager: Arc::new(crate::device::emulator::usb::EmulatorUsbManager),
            power_manager: Arc::new(crate::device::emulator::power::EmulatorPowerManager),
            leds: Arc::new(crate::device::leds::NoopLeds),
            rtc,
            time_manager,
            input: EmulatorInputSource::new(dpi),
            sleeps_safely_on_external_power: true,
        }
    }

    /// Sets whether the emulated device can enter kernel sleep on External power.
    pub fn set_sleeps_safely_on_external_power(&mut self, sleeps_safely: bool) {
        self.sleeps_safely_on_external_power = sleeps_safely;
    }

    pub fn from_sdl_canvas(canvas: WindowCanvas, sdl_context: Sdl) -> Self {
        let mut canvas = canvas;
        canvas.set_blend_mode(BlendMode::Blend);
        let mut device = Self::new(Box::new(FBCanvas { canvas, clip: None }));
        device.input = EmulatorInputSource::new_with_sdl(device.dpi, sdl_context);
        device
    }

    /// Builds the emulator device.
    pub async fn from_environment() -> anyhow::Result<Self> {
        Ok(Self::default())
    }
}

impl DeviceIdentity for EmulatorDevice {
    fn model(&self) -> Model {
        Model::Emulator
    }
    fn proto(&self) -> crate::input::TouchProto {
        crate::input::TouchProto::MultiB
    }
    fn dims(&self) -> (u32, u32) {
        self.dims
    }
    fn dpi(&self) -> u16 {
        self.dpi
    }
    fn mark(&self) -> u8 {
        7
    }
    fn sleeps_safely_on_external_power(&self) -> bool {
        self.sleeps_safely_on_external_power
    }
}

impl DeviceCapabilities for EmulatorDevice {
    fn frontlight_kind(&self) -> FrontlightKind {
        FrontlightKind::Premixed
    }
}

impl DeviceRotation for EmulatorDevice {
    fn startup_rotation(&self) -> i8 {
        3
    }
    fn mirroring_scheme(&self) -> (i8, i8) {
        (2, 1)
    }
}

impl DevicePaths for EmulatorDevice {
    fn install_subdir(&self) -> &'static str {
        ""
    }
    fn install_dir(&self) -> PathBuf {
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
    }
    fn data_subdir(&self) -> &'static str {
        ".cadmus"
    }
    fn data_dir(&self) -> PathBuf {
        self.install_dir().join(self.data_subdir())
    }
    fn key_source(&self) -> crate::encryption::KeySource {
        crate::encryption::KeySource::Development
    }
}

crate::impl_device_hardware!(
    EmulatorDevice,
    Framebuffer = Box<dyn Framebuffer + Send>,
    Battery = Arc<FakeBattery>,
    Frontlight = LightLevels,
    LightSensor = u16,
    WifiManager = crate::device::wifi::NoopWifiManager,
    UsbManager = crate::device::emulator::usb::EmulatorUsbManager,
    PowerManager = crate::device::emulator::power::EmulatorPowerManager,
    Leds = crate::device::leds::NoopLeds,
    Rtc = crate::device::emulator::rtc::EmulatorRtc;
    override inhibitor noop_battery,
);

impl DeviceInput for EmulatorDevice {
    type Input = EmulatorInputSource;

    fn input(&self) -> &Self::Input {
        &self.input
    }
    fn input_mut(&mut self) -> &mut Self::Input {
        &mut self.input
    }
}

async fn handle_set_wifi_mode(
    mode: crate::settings::WifiMode,
    context: &mut AppContext,
    hub: &Hub,
) -> EventOutcome {
    if context.settings.wifi == mode {
        return EventOutcome::Handled;
    }

    context.settings.wifi = mode;
    context.wifi_session.set_mode(mode).await;

    match mode {
        crate::settings::WifiMode::AlwaysOn => {
            let hub = hub.clone();
            crate::runtime::current_handle().spawn(async move {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                hub.send((Event::Device(DeviceEvent::NetUp)).into()).ok();
            });
        }
        crate::settings::WifiMode::Off | crate::settings::WifiMode::Auto => {
            if mode == crate::settings::WifiMode::Off || !context.wifi_session.has_holders() {
                context.online = false;
                context.wifi_session.notify_offline();
            }
        }
    }

    EventOutcome::Handled
}

fn handle_net_up(context: &mut AppContext) -> EventOutcome {
    context.online = true;
    context.wifi_session.notify_online();
    EventOutcome::Continue
}

async fn handle_toggle_frontlight(context: &mut AppContext) {
    context.set_frontlight(!context.settings.frontlight).await;
}

/// Keeps a stale `WakeUp` from the views while an intermission is shown.
///
/// Closing an intermission queues `WakeUp` on the hub. An intermission request
/// already queued behind it starts the next suspend before that `WakeUp`
/// arrives, and the views would restart their work under the new intermission.
/// Closing that one sends another `WakeUp`.
fn handle_wake_up(runtime: &DeviceRuntime<'_>) -> EventOutcome {
    if locate::<Intermission>(runtime.view.as_ref()).is_some() {
        EventOutcome::Handled
    } else {
        EventOutcome::Unhandled
    }
}

async fn show_suspend_intermission(
    hub: &Hub,
    bus: &mut Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) {
    broadcast_suspend(runtime.view.as_mut(), hub, bus, rq, context).await;
    let interm = Intermission::new(
        context.device.framebuffer().rect(),
        IntermKind::Suspend,
        context,
    )
    .await;
    rq.add(RenderData::new(
        interm.id(),
        *interm.rect(),
        UpdateMode::Full,
    ));
    runtime.view.children_mut().push(Box::new(interm));
}

/// Maps an exit status to the emulator's outcome.
///
/// `Reboot` waits for the device to settle and then quits, matching the
/// emulator's `Select(EntryId::Reboot)` behaviour. Every other status is
/// passed through unchanged.
fn map_exit_status(status: ExitStatus) -> ExitStatus {
    match status {
        ExitStatus::Reboot => ExitStatus::Quit,
        _ => status,
    }
}

async fn exit_outcome(status: ExitStatus) -> EventOutcome {
    if status == ExitStatus::Reboot {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
    }
    EventOutcome::Exit(map_exit_status(status))
}

/// Forces Wi-Fi on and starts Companion for a debug emulator.
///
/// The emulator has no radio. Always On keeps Wi-Fi up for a later Companion
/// menu choice. Companion listens without the QR code or the view. Quit still
/// writes settings, so this mode is what a later launch loads.
#[cfg(debug_assertions)]
async fn start_debug_session(context: &mut AppContext, hub: &Hub) {
    context.settings.wifi = crate::settings::WifiMode::AlwaysOn;
    context
        .wifi_session
        .set_mode(crate::settings::WifiMode::AlwaysOn)
        .await;
    let connected = match context.wifi_session.enable_radio().await {
        Ok(connected) => connected,
        Err(error) => {
            tracing::warn!(error = %error, "debug emulator wifi did not enable");
            return;
        }
    };
    if !connected {
        tracing::warn!("debug emulator wifi enabled without an address");
        return;
    }
    context.online = true;
    context.wifi_session.notify_online();
    hub.send(Event::Device(DeviceEvent::NetUp).into()).ok();
    crate::api::turn_on_default(hub, context).await;
}

impl DeviceLifecycle for EmulatorDevice {
    async fn on_startup(
        context: &mut AppContext,
        hub: &Hub,
        _runtime: &mut DeviceRuntime<'_>,
    ) -> Result<(), anyhow::Error> {
        if let Some(alarm_manager) = context.alarm_manager.clone() {
            reschedule_auto_suspend_alarm(context).await;
            let hub = hub.clone();
            let inhibitor = context.inhibitor.clone();
            crate::device::rtc::AlarmManager::start_irq_listener(
                &alarm_manager,
                move |alarm_type| {
                    let hub = hub.clone();
                    let inhibitor = inhibitor.clone();
                    async move {
                        hub.send(
                            crate::view::HubMessage::try_with_soft_suspend(
                                &inhibitor,
                                SoftSuspendName::Rtc,
                                Event::RtcAlarmFired(alarm_type),
                            )
                            .await,
                        )
                        .ok();
                    }
                },
            )
            .await;
        }
        #[cfg(all(debug_assertions, not(test)))]
        start_debug_session(context, hub).await;
        Ok(())
    }

    async fn handle_event(
        event: &Event,
        hub: &Hub,
        bus: &mut Bus,
        rq: &mut RenderQueue,
        context: &mut AppContext,
        runtime: &mut DeviceRuntime<'_>,
    ) -> EventOutcome {
        match event {
            Event::SetWifiMode(mode) => handle_set_wifi_mode(*mode, context, hub).await,
            Event::Select(EntryId::SetWifiMode(mode)) => {
                handle_set_wifi_mode(*mode, context, hub).await
            }
            Event::MightDisableWifi => EventOutcome::Handled,
            Event::Device(DeviceEvent::NetUp) => handle_net_up(context),
            Event::Device(DeviceEvent::RotateScreen(_)) => EventOutcome::Handled,
            Event::WakeUp => handle_wake_up(runtime),
            Event::Select(EntryId::ShowIntermission(kind)) => {
                if let Some(index) = locate::<Intermission>(runtime.view.as_ref()) {
                    let rect = *runtime.view.child(index).rect();
                    runtime.view.children_mut().remove(index);
                    rq.add(RenderData::expose(rect, UpdateMode::Full));
                    hub.send((Event::WakeUp).into()).ok();
                } else {
                    broadcast_suspend(runtime.view.as_mut(), hub, bus, rq, context).await;
                    let interm =
                        Intermission::new(context.device.framebuffer().rect(), *kind, context)
                            .await;
                    rq.add(RenderData::new(
                        interm.id(),
                        *interm.rect(),
                        UpdateMode::Full,
                    ));
                    runtime.view.children_mut().push(Box::new(interm));
                }
                EventOutcome::Handled
            }
            Event::ToggleFrontlight => {
                handle_toggle_frontlight(context).await;
                EventOutcome::Continue
            }
            Event::Select(EntryId::Restart) => EventOutcome::Exit(ExitStatus::Restart),
            Event::Select(EntryId::PowerOff) => EventOutcome::Exit(ExitStatus::PowerOff),
            Event::Select(EntryId::Suspend) => {
                show_suspend_intermission(hub, bus, rq, context, runtime).await;
                EventOutcome::Handled
            }
            Event::RtcAlarmFired(crate::AlarmType::AutoSuspend) => {
                show_suspend_intermission(hub, bus, rq, context, runtime).await;
                EventOutcome::Handled
            }
            Event::RtcAlarmFired(crate::AlarmType::Suspend | crate::AlarmType::WakeDebounce) => {
                EventOutcome::Handled
            }
            Event::Exit(status) => exit_outcome(status.clone()).await,
            Event::Select(EntryId::Reboot) => exit_outcome(ExitStatus::Reboot).await,
            Event::Select(EntryId::SyncTime) => {
                tracing::info!("Sync Time requested (no-op in emulator)");
                EventOutcome::Handled
            }
            Event::Select(EntryId::Quit) => EventOutcome::Exit(crate::device::ExitStatus::Quit),
            Event::Select(EntryId::SwitchInstall) => {
                EventOutcome::Exit(crate::device::ExitStatus::Quit)
            }
            _ => EventOutcome::Unhandled,
        }
    }
}

#[inline]
fn seconds(timestamp: u64) -> f64 {
    timestamp as f64 / 1_000_000_000.0
}

fn build_emulator_window(video: &VideoSubsystem) -> sdl3::video::Window {
    video
        .window("Cadmus Emulator", EMULATOR_WIDTH, EMULATOR_HEIGHT)
        .position_centered()
        .build()
        .expect("SDL3 window creation failed")
}

/// Build the emulator canvas with SDL's software renderer.
///
/// Accelerated renderers clear undefined regions when only part of the
/// framebuffer is presented, which blanks the UI during Cadmus's partial
/// update path. Software rendering preserves prior pixels across those
/// presents.
fn create_emulator_canvas(video: &VideoSubsystem) -> WindowCanvas {
    let window = build_emulator_window(video);
    let canvas = create_renderer(window, Some(c"software"))
        .unwrap_or_else(|err| panic!("SDL3 software renderer creation failed: {err}"));
    tracing::debug!(
        renderer = %canvas.renderer_name,
        "using SDL3 software renderer"
    );
    canvas
}

fn read_rgb24_pixels(canvas: &WindowCanvas, rect: Option<SdlRect>) -> Result<Vec<u8>, sdl3::Error> {
    let surface = canvas.read_pixels(rect)?;
    let converted = surface.convert_format(PixelFormat::RGB24)?;
    let width = converted.width() as usize;
    let height = converted.height() as usize;
    let pitch = converted.pitch() as usize;
    Ok(converted.with_lock(|pixels| {
        let mut tightly_packed = Vec::with_capacity(width * height * 3);
        for row in 0..height {
            let start = row * pitch;
            tightly_packed.extend_from_slice(&pixels[start..start + width * 3]);
        }
        tightly_packed
    }))
}

pub fn device_event(event: SdlEvent) -> Option<DeviceEvent> {
    match event {
        SdlEvent::MouseButtonDown {
            timestamp, x, y, ..
        } => Some(DeviceEvent::Finger {
            id: 0,
            status: FingerStatus::Down,
            position: pt!(x as i32, y as i32),
            time: seconds(timestamp),
        }),
        SdlEvent::MouseButtonUp {
            timestamp, x, y, ..
        } => Some(DeviceEvent::Finger {
            id: 0,
            status: FingerStatus::Up,
            position: pt!(x as i32, y as i32),
            time: seconds(timestamp),
        }),
        SdlEvent::MouseMotion {
            timestamp, x, y, ..
        } => Some(DeviceEvent::Finger {
            id: 0,
            status: FingerStatus::Motion,
            position: pt!(x as i32, y as i32),
            time: seconds(timestamp),
        }),
        _ => None,
    }
}

pub fn code_from_key(key: Scancode) -> Option<ButtonCode> {
    match key {
        Scancode::B => Some(ButtonCode::Backward),
        Scancode::F => Some(ButtonCode::Forward),
        Scancode::P => Some(ButtonCode::Power),
        Scancode::L => Some(ButtonCode::Light),
        Scancode::H => Some(ButtonCode::Home),
        Scancode::E => Some(ButtonCode::Erase),
        Scancode::G => Some(ButtonCode::Highlight),
        _ => None,
    }
}

#[cfg(all(test, feature = "emulator"))]
mod wifi_tests {
    use super::{handle_net_up, handle_set_wifi_mode};
    use crate::context::test_helpers::create_test_context;
    use crate::device::EventOutcome;
    use crate::device::wifi::NoopWifiManager;
    use crate::device::wifi::WifiManager as _;
    use crate::device::wifi::WifiSession;
    use crate::settings::WifiMode;
    use std::sync::Arc;

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn ota_download_lease_acquire_succeeds_for_auto_and_always_on() {
        for mode in [WifiMode::Auto, WifiMode::AlwaysOn] {
            let wifi = Arc::new(NoopWifiManager::default());
            assert!(!wifi.is_enabled().await);
            wifi.enable().await.expect("startup enable");
            assert!(wifi.is_enabled().await);
            wifi.disable().await.expect("return to idle before acquire");
            assert!(!wifi.is_enabled().await);

            let session = WifiSession::new(wifi, mode);
            let _ = session
                .acquire("ota-download")
                .await
                .expect("acquire should succeed without panic");
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_set_wifi_enable_does_not_set_online_immediately() {
        let mut context = create_test_context().await;
        let (hub, _rx) = crate::view::hub_channel();
        assert_eq!(context.settings.wifi, WifiMode::Off);
        assert!(!context.online);

        let outcome = handle_set_wifi_mode(WifiMode::AlwaysOn, &mut context, &hub).await;
        assert_eq!(outcome, EventOutcome::Handled);
        assert_eq!(context.settings.wifi, WifiMode::AlwaysOn);
        assert!(!context.online);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_set_wifi_disable_clears_online() {
        let mut context = create_test_context().await;
        let (hub, _rx) = crate::view::hub_channel();
        context.settings.wifi = WifiMode::AlwaysOn;
        context.online = true;

        let outcome = handle_set_wifi_mode(WifiMode::Off, &mut context, &hub).await;
        assert_eq!(outcome, EventOutcome::Handled);
        assert_eq!(context.settings.wifi, WifiMode::Off);
        assert!(!context.online);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_net_up_sets_online() {
        let mut context = create_test_context().await;
        assert!(!context.online);

        let outcome = handle_net_up(&mut context);
        assert_eq!(outcome, EventOutcome::Continue);
        assert!(context.online);
        assert!(context.wifi_session.is_online());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn toggle_wifi_enables_wifi_without_setting_online() {
        let mut context = create_test_context().await;
        let (hub, _rx) = crate::view::hub_channel();
        assert_eq!(context.settings.wifi, WifiMode::Off);

        let outcome = handle_set_wifi_mode(WifiMode::AlwaysOn, &mut context, &hub).await;
        assert_eq!(outcome, EventOutcome::Handled);
        assert_eq!(context.settings.wifi, WifiMode::AlwaysOn);
        assert!(!context.online);
    }
}

#[cfg(all(test, feature = "emulator"))]
mod lifecycle {
    use super::{EmulatorDevice, handle_toggle_frontlight, map_exit_status};
    use crate::context::test_helpers::create_test_context;
    use crate::device::DeviceLifecycle as _;
    use crate::device::test_harness::DeviceRuntimeHarness;
    use crate::device::{EventOutcome, ExitStatus};
    use crate::settings::IntermKind;
    use crate::view::{EntryId, Event};

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_toggle_frontlight_updates_settings() {
        let mut context = create_test_context().await;
        context.settings.frontlight = false;
        handle_toggle_frontlight(&mut context).await;
        assert!(context.settings.frontlight);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_event_toggle_frontlight_continues() {
        let mut harness = DeviceRuntimeHarness::new().await;
        harness.context.settings.frontlight = false;
        let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            EmulatorDevice::handle_event(&Event::ToggleFrontlight, hub, bus, rq, context, runtime)
        });
        assert_eq!(outcome, EventOutcome::Continue);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_event_restart_exits() {
        let mut harness = DeviceRuntimeHarness::new().await;
        let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            EmulatorDevice::handle_event(
                &Event::Select(EntryId::Restart),
                hub,
                bus,
                rq,
                context,
                runtime,
            )
        });
        assert_eq!(outcome, EventOutcome::Exit(ExitStatus::Restart));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_event_power_off_exits() {
        let mut harness = DeviceRuntimeHarness::new().await;
        let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            EmulatorDevice::handle_event(
                &Event::Select(EntryId::PowerOff),
                hub,
                bus,
                rq,
                context,
                runtime,
            )
        });
        assert_eq!(outcome, EventOutcome::Exit(ExitStatus::PowerOff));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_event_exit_restart_exits() {
        let mut harness = DeviceRuntimeHarness::new().await;
        let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
            EmulatorDevice::handle_event(
                &Event::Exit(ExitStatus::Restart),
                hub,
                bus,
                rq,
                context,
                runtime,
            )
        });
        assert_eq!(outcome, EventOutcome::Exit(ExitStatus::Restart));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn handle_event_wake_up_is_dropped_while_an_intermission_is_shown() {
        let mut harness = DeviceRuntimeHarness::new().await;
        let toggle = Event::Select(EntryId::ShowIntermission(IntermKind::Suspend));

        for expected in [EventOutcome::Handled, EventOutcome::Unhandled] {
            crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
                EmulatorDevice::handle_event(&toggle, hub, bus, rq, context, runtime)
            });
            let outcome = crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
                EmulatorDevice::handle_event(&Event::WakeUp, hub, bus, rq, context, runtime)
            });
            assert_eq!(outcome, expected);
        }
    }

    #[test]
    fn exit_reboot_maps_to_quit() {
        assert_eq!(map_exit_status(ExitStatus::Reboot), ExitStatus::Quit);
    }
}

#[cfg(test)]
mod paths {
    use super::EmulatorDevice;
    use crate::device::DevicePaths as _;
    use crate::framebuffer::Pixmap;
    use std::path::Path;

    fn test_device() -> EmulatorDevice {
        EmulatorDevice::new(Box::new(Pixmap::new(600, 800, 1)))
    }

    #[test]
    fn data_dir_is_under_install_dir() {
        let device = test_device();
        let install_dir = device.install_dir();
        let data_dir = device.data_dir();
        assert!(
            data_dir.starts_with(&install_dir),
            "data_dir {:?} should be under install_dir {:?}",
            data_dir,
            install_dir
        );
        assert_eq!(data_dir, install_dir.join(device.data_subdir()));
    }

    #[test]
    fn data_path_dictionaries_ends_with_cadmus_dictionaries() {
        let device = test_device();
        let dict_path = device.data_path("dictionaries");
        assert!(
            dict_path.ends_with(Path::new(".cadmus").join("dictionaries")),
            "data_path(dictionaries) {:?} should end with .cadmus/dictionaries",
            dict_path
        );
    }
}

#[cfg(all(test, debug_assertions))]
mod debug_session {
    use super::start_debug_session;
    use crate::device::test_harness::DeviceRuntimeHarness;
    use crate::device::wifi::{Essid, NetworkInfo};
    use crate::input::DeviceEvent;
    use crate::settings::WifiMode;
    use crate::view::{EntryId, Event, ViewId};

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn debug_start_forces_wifi_always_on_and_starts_companion() {
        let mut harness = DeviceRuntimeHarness::new().await;
        assert_eq!(harness.context.settings.wifi, WifiMode::Off);
        harness
            .context
            .device
            .wifi_manager_for_test()
            .set_network_info(Ok(Some(NetworkInfo {
                ip: "127.0.0.1".parse().unwrap(),
                essid: Essid::new("noop"),
            })));
        crate::poll_parts!(harness, |hub, _bus, _rq, context, _runtime| {
            start_debug_session(context, hub)
        });
        assert_eq!(harness.context.settings.wifi, WifiMode::AlwaysOn);
        assert_eq!(harness.context.wifi_session.mode(), WifiMode::AlwaysOn);
        assert!(harness.context.online);
        assert!(harness.context.wifi_session.is_online());
        let events = harness.drain_hub();
        assert!(
            events
                .iter()
                .any(|event| matches!(event, Event::Device(DeviceEvent::NetUp)))
        );
        assert!(
            events
                .iter()
                .all(|event| !matches!(event, Event::Select(EntryId::OpenCompanion)))
        );
        assert!(harness.context.api.is_on());
        for _ in 0..100 {
            crate::poll_parts!(harness, |hub, bus, rq, context, runtime| {
                crate::api::handle_event(&Event::Api, hub, bus, rq, context, runtime)
            });
            if harness.context.api.local_addr().is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        assert!(harness.context.api.local_addr().is_some());
        assert!(
            harness
                .context
                .wifi_session
                .holders()
                .iter()
                .any(|name| name.as_str() == crate::api::LEASE_NAME)
        );
        assert!(harness.view.children().is_empty());
        assert!(
            crate::view::common::locate_by_id(harness.view.as_ref(), ViewId::Companion).is_none()
        );
        crate::api::shutdown(&mut harness.context).await;
        assert!(!harness.context.api.is_on());
    }
}
