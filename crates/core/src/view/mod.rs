//! Views are organized as a tree. A view might receive / send events and render itself.
//!
//! The z-level of the n-th child of a view is less or equal to the z-level of its n+1-th child.
//!
//! Events travel from the root to the leaves, only the leaf views will handle the root events, but
//! any view can send events to its parent. From the events it receives from its children, a view
//! resends the ones it doesn't handle to its own parent. Hence an event sent from a child might
//! bubble up to the root. If it reaches the root without being captured by any view, then it will
//! be written to the main event channel and will be sent to every leaf in one of the next loop
//! iterations.

pub mod action_label;
pub mod battery;
pub mod button;
pub mod calculator;
pub mod clock;
pub mod common;
pub(crate) mod companion;
pub mod component;
pub mod device_auth;
pub mod dialog;
pub mod dictionary;
pub mod file_chooser;
pub mod filler;
pub mod frontlight;
pub mod github;
pub mod home;
pub mod hub_message;
pub mod icon;
pub mod image;
pub mod input_field;
pub mod intermission;
pub mod key;
pub mod keyboard;
pub mod label;
pub mod labeled_icon;
pub mod loading;
pub mod menu;
pub mod menu_entry;
pub mod named_input;
pub mod navigation;
pub mod notification;
pub mod ota;

pub use self::notification::NotificationEvent;
pub mod page_label;
pub mod progress_bar;
pub mod reader;
pub mod rotation_values;
pub mod rounded_button;
pub mod search_bar;
pub mod settings_editor;
pub mod sketch;
pub mod slider;
pub mod startup;
pub mod toggle;
pub mod toggleable_keyboard;
pub mod top_bar;
pub mod touch_events;

use self::calculator::LineOrigin;
use self::github::{GithubEvent, StableReleaseCheckOutcome};
use self::key::KeyKind;
use crate::color::Color;
use crate::device::AppContext;
use crate::device::DeviceHardware as _;
use crate::device::ExitStatus;
use crate::dictionary::DictionaryId;
use crate::document::file_extension::FileExtension;
use crate::document::{Location, TextLocation};
use crate::framebuffer::Framebuffer as _;
use crate::framebuffer::UpdateMode;
use crate::frontlight::LightLevels;
use crate::geom::{Boundary, CycleDir, Dir, LinearDir, Rectangle};
use crate::gesture::GestureEvent;
use crate::input::{DeviceEvent, FingerStatus};
use crate::metadata::{
    Info, Margin, PageScheme, ScrollMode, SimpleStatus, SortMethod, TextAlign, ZoomMode,
};
use crate::settings::{
    self, ButtonScheme, FinishedAction, FirstColumn, RotationMode, SecondColumn, StartupMode,
};
use crate::view::ota::OtaEntryId;
use downcast_rs::{Downcast, impl_downcast};
use rustc_hash::FxHashMap;
use std::collections::VecDeque;
use std::fmt::{self, Debug};
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use tracing::error;
use unic_langid::LanguageIdentifier;

// Border thicknesses in pixels, at 300 DPI.
pub const THICKNESS_SMALL: f32 = 1.0;
pub const THICKNESS_MEDIUM: f32 = 2.0;
pub const THICKNESS_LARGE: f32 = 3.0;

// Border radii in pixels, at 300 DPI.
pub const BORDER_RADIUS_SMALL: f32 = 6.0;
pub const BORDER_RADIUS_MEDIUM: f32 = 9.0;
pub const BORDER_RADIUS_LARGE: f32 = 12.0;

// Big and small bar heights in pixels, at 300 DPI.
// On the *Aura ONE*, the height is exactly `2 * sb + 10 * bb`.
pub const SMALL_BAR_HEIGHT: f32 = 121.0;
pub const BIG_BAR_HEIGHT: f32 = 163.0;

pub const CLOSE_IGNITION_DELAY: Duration = Duration::from_millis(150);

pub type Bus = VecDeque<Event>;
pub type Hub = tokio::sync::mpsc::UnboundedSender<hub_message::HubMessage>;
pub type HubReceiver = tokio::sync::mpsc::UnboundedReceiver<hub_message::HubMessage>;

/// Hub channel: synchronous send from OS threads, asynchronous receive in the app loop.
///
/// The channel is **unbounded**. It was unbounded before the async migration
/// (plain `std::sync::mpsc`) and stays that way on purpose so device and
/// background threads never block on a full queue.
pub fn hub_channel() -> (Hub, HubReceiver) {
    tokio::sync::mpsc::unbounded_channel()
}

/// Sync drain of a [`HubReceiver`] for tests that used `std::sync::mpsc::Receiver::try_iter`.
#[cfg(test)]
pub struct HubTryIter<'a> {
    rx: &'a mut HubReceiver,
}

#[cfg(test)]
impl Iterator for HubTryIter<'_> {
    type Item = hub_message::HubMessage;

    fn next(&mut self) -> Option<Self::Item> {
        self.rx.try_recv().ok()
    }
}

/// Adds [`Self::try_iter`] to the async hub receiver.
#[cfg(test)]
pub trait HubReceiverExt {
    fn try_iter(&mut self) -> HubTryIter<'_>;
}

#[cfg(test)]
impl HubReceiverExt for HubReceiver {
    fn try_iter(&mut self) -> HubTryIter<'_> {
        HubTryIter { rx: self }
    }
}

pub use hub_message::{HubLease, HubMessage};

/// Asks every view in the tree rooted at `view` to stop its background work.
///
/// See [`View::stop_jobs`].
pub fn cancel_view_jobs(view: &dyn View) {
    view.stop_jobs();
    for child in view.children() {
        cancel_view_jobs(child.as_ref());
    }
}

/// Moves every [`crate::runtime::Job`] owned by views in the tree into `jobs`.
///
/// Called after [`cancel_view_jobs`] during shutdown: cancelling signals every
/// producer to stop, and moving the handles out lets the caller join them with a
/// deadline instead of only cancelling them in place.
pub fn take_view_jobs(view: &mut dyn View, jobs: &mut Vec<crate::runtime::Job>) {
    view.take_background_jobs(jobs);
    for child in view.children_mut() {
        take_view_jobs(child.as_mut(), jobs);
    }
}

/// Tells every view in the tree rooted at `view` that the e-reader is going to
/// sleep.
///
/// The root hears first and what a view returns does not matter: with the
/// normal dispatch in [`handle_event()`] an overlay that captures the event
/// would keep the Reader below it from saving its state.
#[cfg(any(feature = "kobo", feature = "emulator", docsrs))]
pub(crate) fn broadcast_suspend<'a>(
    view: &'a mut dyn View,
    hub: &'a Hub,
    bus: &'a mut Bus,
    rq: &'a mut RenderQueue,
    context: &'a mut AppContext,
) -> std::pin::Pin<Box<dyn Future<Output = ()> + 'a>> {
    Box::pin(async move {
        view.handle_event(&Event::Suspend, hub, bus, rq, context)
            .await;
        for child in view.children_mut() {
            broadcast_suspend(child.as_mut(), hub, bus, rq, context).await;
        }
    })
}

/// Marks a type as a legacy [`View`].
///
/// This trait is deprecated on purpose and is a supertrait of [`View`]: every
/// `impl View for X` needs an `impl LegacyView for X {}` next to it, and writing
/// that impl triggers the deprecation warning, which fails the clippy matrix
/// (`-D warnings`). A missing marker fails with a message that names the guide.
///
/// Every [`component::Component`] is a `LegacyView` through a blanket impl, so a
/// migrated view that keeps its `impl LegacyView` marker fails to compile with
/// conflicting implementations.
///
/// Write new views as [`component::Component`] instead. See
/// `docs/src/contributing/ui.md`.
#[deprecated(note = "implement `Component` instead; see docs/src/contributing/ui.md")]
#[diagnostic::on_unimplemented(
    message = "`{Self}` is a new legacy view",
    label = "new legacy views are not allowed",
    note = "implement `Component` instead; see docs/src/contributing/ui.md"
)]
pub trait LegacyView {}

#[expect(deprecated)]
impl<C: component::Component> LegacyView for C {}

/// A drawable, event-receiving piece of the UI tree.
///
/// `#[async_trait(?Send)]` rather than `async fn`: `handle_event` holds
/// `&mut AppContext` and `&mut dyn View` across its awaits, so the future is
/// not `Send` — view dispatch is single-threaded by design. `#[async_trait]` is
/// also the only form that keeps the trait dyn-compatible, which the tree
/// requires.
#[async_trait::async_trait(?Send)]
#[expect(deprecated)]
pub trait View: Downcast + LegacyView {
    /// Asks any background work this view owns to stop.
    ///
    /// Called on the whole tree during shutdown, before the hub is drained, so
    /// no view-owned job can enqueue an event after the main loop has broken.
    /// The default is a no-op for views that own no work.
    fn stop_jobs(&self) {}

    /// Transfers owned background jobs into `jobs` for shutdown joining.
    ///
    /// The default is a no-op for views that own no work.
    fn take_background_jobs(&mut self, jobs: &mut Vec<crate::runtime::Job>) {
        let _ = jobs;
    }

    async fn handle_event(
        &mut self,
        evt: &Event,
        hub: &Hub,
        bus: &mut Bus,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool;
    fn render(&self, context: &mut AppContext, rect: Rectangle);
    fn rect(&self) -> &Rectangle;
    fn rect_mut(&mut self) -> &mut Rectangle;
    fn children(&self) -> &Vec<Box<dyn View>>;
    fn children_mut(&mut self) -> &mut Vec<Box<dyn View>>;
    fn id(&self) -> Id;

    fn render_rect(&self, _rect: &Rectangle) -> Rectangle {
        *self.rect()
    }

    fn resize(
        &mut self,
        rect: Rectangle,
        _hub: &Hub,
        _rq: &mut RenderQueue,
        _context: &mut AppContext,
    ) {
        *self.rect_mut() = rect;
    }

    fn child(&self, index: usize) -> &dyn View {
        self.children()[index].as_ref()
    }

    fn child_mut(&mut self, index: usize) -> &mut dyn View {
        self.children_mut()[index].as_mut()
    }

    fn len(&self) -> usize {
        self.children().len()
    }

    /// Returns `true` when this view has no child views.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    fn might_skip(&self, _evt: &Event) -> bool {
        false
    }

    fn might_rotate(&self) -> bool {
        true
    }

    fn is_background(&self) -> bool {
        false
    }

    fn view_id(&self) -> Option<ViewId> {
        None
    }
}

impl_downcast!(View);

impl Debug for Box<dyn View> {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Box<dyn View>")
    }
}

// We start delivering events from the highest z-level to prevent views from capturing
// gestures that occurred in higher views.
// The consistency must also be ensured by the views: popups, for example, need to
// capture any tap gesture with a touch point inside their rectangle.
// A child can send events to the main channel through the *hub* or communicate with its parent through the *bus*.
// A view that wants to render can write to the rendering queue.
#[cfg_attr(feature = "tracing", tracing::instrument(skip(view, hub, parent_bus, rq, context), fields(event = ?evt), ret(level=tracing::Level::TRACE)))]
pub fn handle_event<'a>(
    view: &'a mut dyn View,
    evt: &'a Event,
    hub: &'a Hub,
    parent_bus: &'a mut Bus,
    rq: &'a mut RenderQueue,
    context: &'a mut AppContext,
) -> std::pin::Pin<Box<dyn std::future::Future<Output = bool> + 'a>> {
    Box::pin(async move {
        if view.len() > 0 {
            let mut captured = false;

            if view.might_skip(evt) {
                return captured;
            }

            let mut child_bus: Bus = VecDeque::with_capacity(1);

            for i in (0..view.len()).rev() {
                if handle_event(view.child_mut(i), evt, hub, &mut child_bus, rq, context).await {
                    captured = true;
                    break;
                }
            }

            let mut temp_bus: Bus = VecDeque::with_capacity(1);

            // Each pending event is offered exactly once. Draining into a
            // local is what enforces that: an unhandled event goes back on
            // `child_bus`, which must not be re-read while the pass runs.
            let mut pending = std::mem::take(&mut child_bus);
            while let Some(child_evt) = pending.pop_front() {
                if !view
                    .handle_event(&child_evt, hub, &mut temp_bus, rq, context)
                    .await
                {
                    child_bus.push_back(child_evt);
                }
            }

            parent_bus.append(&mut child_bus);
            parent_bus.append(&mut temp_bus);

            captured || view.handle_event(evt, hub, parent_bus, rq, context).await
        } else {
            view.handle_event(evt, hub, parent_bus, rq, context).await
        }
    })
}

/// Drops every update whose rectangle intersects `rect`, keeping the survivors in their original
/// order.
fn retain_updates_outside(updating: &mut Vec<UpdateData>, rect: &Rectangle) {
    updating.retain(|update| !rect.overlaps(&update.rect));
}

// We render from bottom to top. For a view to render it has to either appear in `ids` or intersect
// one of the rectangles in `bgs`. When we're about to render a view, if `wait` is true, we'll wait
// for all the updates in `updating` that intersect with the view.
#[cfg_attr(feature = "tracing", tracing::instrument(skip(view, ids, rects, bgs, context, updating), fields(wait = wait)))]
pub async fn render(
    view: &dyn View,
    wait: bool,
    ids: &FxHashMap<Id, Vec<Rectangle>>,
    rects: &mut Vec<Rectangle>,
    bgs: &mut Vec<Rectangle>,
    context: &mut AppContext,
    updating: &mut Vec<UpdateData>,
) {
    let mut render_rects = Vec::new();

    if view.len() == 0 || view.is_background() {
        for rect in ids
            .get(&view.id())
            .cloned()
            .into_iter()
            .flatten()
            .chain(rects.iter().filter_map(|r| r.intersection(view.rect())))
            .chain(bgs.iter().filter_map(|r| r.intersection(view.rect())))
        {
            let render_rect = view.render_rect(&rect);

            if wait {
                for update in updating.iter() {
                    if render_rect.overlaps(&update.rect) && !update.has_completed() {
                        context
                            .device
                            .framebuffer()
                            .wait(update.token)
                            .await
                            .map_err(|e| {
                                error!("Can't wait for {}, {}: {:#}", update.token, update.rect, e)
                            })
                            .ok();
                    }
                }
                retain_updates_outside(updating, &render_rect);
            }

            view.render(context, rect);
            render_rects.push(render_rect);

            // Most views can't render a subrectangle of themselves.
            if *view.rect() == render_rect {
                break;
            }
        }
    } else {
        bgs.extend(ids.get(&view.id()).cloned().into_iter().flatten());
    }

    // Merge the contiguous zones to avoid having to schedule lots of small frambuffer updates.
    for rect in render_rects.into_iter() {
        if rects.is_empty() {
            rects.push(rect);
        } else {
            if let Some(last) = rects.last_mut() {
                if rect.extends(last) {
                    last.absorb(&rect);
                    let mut i = rects.len();
                    while i > 1 && rects[i - 1].extends(&rects[i - 2]) {
                        if let Some(rect) = rects.pop() {
                            if let Some(last) = rects.last_mut() {
                                last.absorb(&rect);
                            }
                        }
                        i -= 1;
                    }
                } else {
                    let mut i = rects.len();
                    while i > 0 && !rects[i - 1].contains(&rect) {
                        i -= 1;
                    }
                    if i == 0 {
                        rects.push(rect);
                    }
                }
            }
        }
    }

    for i in 0..view.len() {
        Box::pin(render(
            view.child(i),
            wait,
            ids,
            rects,
            bgs,
            context,
            updating,
        ))
        .await;
    }
}

#[inline]
pub async fn process_render_queue(
    view: &dyn View,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    updating: &mut Vec<UpdateData>,
) {
    for ((mode, wait), pairs) in rq.drain() {
        let mut ids = FxHashMap::default();
        let mut rects = Vec::new();
        let mut bgs = Vec::new();

        for (id, rect) in pairs.into_iter().rev() {
            if let Some(id) = id {
                ids.entry(id).or_insert_with(Vec::new).push(rect);
            } else {
                bgs.push(rect);
            }
        }

        render(view, wait, &ids, &mut rects, &mut bgs, context, updating).await;

        for rect in rects {
            match context.device.framebuffer_mut().update(&rect, mode) {
                Ok(token) => {
                    updating.push(UpdateData {
                        token,
                        rect,
                        time: Instant::now(),
                    });
                }
                Err(err) => {
                    error!("Can't update {}: {:#}.", rect, err);
                }
            }
        }
    }
}

#[inline]
pub async fn wait_for_all(updating: &mut Vec<UpdateData>, context: &mut AppContext) {
    for update in updating.drain(..) {
        if update.has_completed() {
            continue;
        }
        context
            .device
            .framebuffer()
            .wait(update.token)
            .await
            .map_err(|e| error!("Can't wait for {}, {}: {:#}", update.token, update.rect, e))
            .ok();
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToggleEvent {
    View(ViewId),
    Setting(settings_editor::ToggleSettings),
}

#[derive(Debug, Clone)]
pub enum Event {
    /// Device input event (touch, buttons, power, network, etc.).
    ///
    /// Lifecycle-specific handling is documented on individual [`DeviceEvent`]
    /// variants (e.g. [`DeviceEvent::NetUp`]).
    Device(DeviceEvent),
    Gesture(GestureEvent),
    Keyboard(KeyboardEvent),
    Key(KeyKind),
    Open(Box<Info>),
    OpenHtml(String, Option<String>),
    LoadPixmap(usize),
    Update(UpdateMode),
    RefreshBookPreview(PathBuf),
    Invalid(PathBuf),
    Notification(NotificationEvent),
    Page(CycleDir),
    ResultsPage(CycleDir),
    GoTo(usize),
    GoToLocation(Location),
    ResultsGoTo(usize),
    CropMargins(Box<Margin>),
    Chapter(CycleDir),
    SelectDirectory(PathBuf),
    ToggleSelectDirectory(PathBuf),
    NavigationBarResized(i32),
    /// Sent by a legacy adapter to itself to drive its flash sequence: once its
    /// interactive components have been quiet for a while, and again after each
    /// flash so the next one is queued only after the previous one was
    /// submitted. `generation` identifies the input burst that scheduled it, so
    /// a settle from an earlier burst is ignored.
    InteractiveSettle(Id, u64),
    /// Manages input focus state for focusable views like [`InputField`](input_field::InputField).
    ///
    /// This event controls which view currently receives keyboard input.
    /// It is **not** a navigation event — use [`Event::Show`] to transition
    /// between screens or display new UI components.
    ///
    /// # Variants
    ///
    /// - `Focus(Some(view_id))` — Grants focus to the view matching `view_id`.
    ///   The focused view will receive [`Event::Keyboard`] events. Parent views
    ///   typically use this to show the on-screen keyboard.
    /// - `Focus(None)` — Clears focus from all views. Parent views typically
    ///   use this to hide the on-screen keyboard.
    ///
    /// # Dispatch behavior
    ///
    /// Focus events are **broadcast**: [`InputField`](input_field::InputField)
    /// returns `false` after handling this event so that all input fields in
    /// the hierarchy can update their focused/unfocused state.
    ///
    /// # Sending
    ///
    /// Typically sent through the hub (`hub.send((...).into())`) by:
    /// - An [`InputField`](input_field::InputField) when tapped while unfocused
    /// - A parent view after building a screen that contains an input field
    /// - A keyboard's hide method to clear focus
    ///
    /// # Example
    ///
    /// ```no_run
    /// use cadmus_core::view::{Event, Hub, ViewId};
    ///
    /// // Focus the search input of the home screen.
    /// // Note: `hub` is provided by the application's event loop.
    /// # let (hub, _) = cadmus_core::view::hub_channel();
    /// hub.send(Event::Focus(Some(ViewId::HomeSearchInput)).into()).ok();
    ///
    /// // Clear focus from all views.
    /// hub.send(Event::Focus(None).into()).ok();
    /// ```
    Focus(Option<ViewId>),
    Select(EntryId),
    PropagateSelect(EntryId),
    EditLanguages,
    Define(String),
    Submit(ViewId, String),
    Slider(SliderId, f32, FingerStatus),

    ToggleNear(ViewId, Rectangle),
    ToggleInputHistoryMenu(ViewId, Rectangle),
    ToggleBookMenu(Rectangle, usize),
    TogglePresetMenu(Rectangle, usize),
    SubMenu(Rectangle, Vec<EntryKind>),
    OpenSettingsCategory(settings_editor::Category),
    SelectSettingsCategory(settings_editor::Category),
    UpdateSettings(Box<settings::Settings>),
    EditLibrary(usize),
    /// Commits an edited library at `index`. The optional library is the one the editor opened
    /// for, or `None` for a new library. The update applies only while the list still holds it.
    UpdateLibrary(
        usize,
        Option<Box<settings::LibrarySettings>>,
        Box<settings::LibrarySettings>,
    ),
    AddLibrary,
    DeleteLibrary(usize),
    /// Open the refresh rate editor (global + per-kind overrides).
    OpenRefreshRateEditor,
    /// Open the per-kind refresh rate editor for the given file extension.
    EditRefreshRateByKind(FileExtension),
    /// Commit a new or updated per-kind refresh rate pair to settings.
    UpdateRefreshRateByKind(FileExtension, Box<settings::RefreshRatePair>),
    /// Delete the per-kind override for the given extension.
    DeleteRefreshRateByKind(FileExtension),
    ProcessLine(LineOrigin, String),
    History(CycleDir, bool),
    Toggle(ToggleEvent),
    Show(ViewId),
    Close(ViewId),
    CloseSub(ViewId),
    Search(String),
    SearchResult(usize, Vec<Boundary>),
    FetcherAddDocument(u32, Box<Info>),
    FetcherRemoveDocument(u32, PathBuf),
    FetcherSearch {
        id: u32,
        path: Option<PathBuf>,
        query: Option<String>,
        sort_by: Option<(SortMethod, bool)>,
    },
    CheckFetcher(u32),
    /// Home posted this after geometry changed (for example display rotation) so
    /// navigation and shelf layout can be rebuilt asynchronously.
    HomeRelayoutAfterResize,
    EndOfSearch,
    Finished,
    ClockTick,
    BatteryTick,
    ToggleFrontlight,
    SetFrontlightLevels(LightLevels),
    UpdateAutoFrontlight,
    Load(PathBuf),
    Scroll(i32),
    CheckBattery,
    /// Sets the WiFi operating mode (Off / AlwaysOn / Auto).
    SetWifiMode(crate::settings::WifiMode),
    /// Drain public API RPC commands on the main loop.
    Api,
    /// Companion confirmed an exact Build: stop Companion and open its OTA screen.
    OtaHandOff(ota::OtaDownloadKind),
    /// The Pull request list reports to itself or to the OTA view around it.
    PullRequestList(ota::PullRequestListEvent),
    /// Bind the public API listener again after suspend, keeping the token.
    ApiResume,
    /// Periodic check whether Auto-mode WiFi should power down after idle.
    MightDisableWifi,
    /// The last inhibitor guard of the given [`crate::device::inhibitor::Kind`] was released.
    ///
    /// Posted from that kind's last-release notifier on whichever thread drops
    /// the last guard: the main loop for every current
    /// [`Kind::Sleep`](crate::device::inhibitor::Kind::Sleep) holder, the OTA
    /// worker for [`Kind::Full`](crate::device::inhibitor::Kind::Full). It only
    /// enqueues. The orchestrator starts a cycle only if a deferred suspend
    /// intent is still queued:
    /// [`Kind::Sleep`](crate::device::inhibitor::Kind::Sleep) flushes only a
    /// Deferred Auto Suspend, leaving a deferred Explicit suspend for the
    /// [`Kind::Full`](crate::device::inhibitor::Kind::Full) release.
    InhibitCleared(crate::device::inhibitor::Kind),
    /// Drop a queued deferred suspend intent without starting a cycle (e.g. before OTA reboot).
    ///
    /// <div class="warning">
    ///
    /// This does not re-arm [`crate::AlarmType::AutoSuspend`]. When Auto Suspend fired during
    /// [`crate::device::inhibitor::Kind::Full`] inhibit, the idle RTC alarm was already claimed;
    /// clearing deferred suspend leaves no idle deadline until
    /// [`crate::device::reschedule_auto_suspend_alarm`] runs again on user activity.
    ///
    /// </div>
    ClearDeferredSuspend,
    /// An RTC logical alarm claimed by [`crate::device::rtc::AlarmManager`]'s IRQ listener.
    RtcAlarmFired(crate::AlarmType),
    PrepareSuspend,
    /// The e-reader starts going to sleep. Every view in the tree gets it; the
    /// suspend code also takes it as the request to enter sleep.
    Suspend,
    /// Advance a non-blocking soft-suspend deep-idle wait (sleep detect / timeout).
    PollDeepIdleWait,
    /// A synthetic radio reconciliation completed with association, tagged
    /// with the generation that scheduled it. The Kobo main loop drops stale
    /// completions and converts current ones to `NetUp` at their original FIFO
    /// position before delivering them to consumers; genuine `NetUp` events are
    /// never filtered by this generation.
    WifiReconciled(u64),
    Share,
    PrepareShare,
    Validate,
    Cancel,
    Reseed,
    Back,
    /// An exit Cadmus decided on its own.
    ///
    /// This is **not** user intent. Lifecycles turn it into
    /// [`EventOutcome::Exit`](crate::device::EventOutcome::Exit) without
    /// consulting the user-exit checks, so a Full inhibition lease or a USB share session
    /// cannot refuse it. Use [`Event::Select`] with an exit [`EntryId`] for user
    /// intent (menu entries, Unix signals, emulator window close), which stays
    /// refusable. Senders of internal exits should send this event.
    Exit(ExitStatus),
    /// The app started, or a suspend cycle ended and the e-reader is in use again.
    WakeUp,
    Hold(EntryId),
    AutoFrontlightCoordinates(crate::geolocation::Coordinates),
    AutoFrontlightConfigChanged,
    /// The file chooser was closed.
    ///  The `Option<PathBuf>` contains the selected path, if any.
    FileChooserClosed(Option<PathBuf>),
    /// GitHub authentication and API interaction events.
    Github(GithubEvent),
    /// Settings-specific events
    Settings(settings_editor::SettingsEvent),
    /// Request to open a [`NamedInput`](named_input::NamedInput) text overlay.
    ///
    /// The handler is responsible for creating the overlay and placing it at the
    /// correct position in the view hierarchy so it sits at the top of the z-order.
    OpenNamedInput {
        /// The `ViewId` used for both the overlay and the resulting `Submit` event.
        view_id: ViewId,
        /// Label text displayed inside the input dialog.
        label: String,
        /// Maximum number of characters the input field accepts.
        max_chars: usize,
        /// Current value pre-populated into the input field.
        initial_text: String,
    },
    /// Progress update from a background OTA download thread.
    ///
    /// `OtaView` handles this by updating the status label text and the
    /// progress bar fill to reflect the current download state.
    OtaDownloadProgress {
        label: String,
        percent: u8,
        /// When false, the update is committed and cancel must be hidden.
        cancelable: bool,
    },
    /// Signal to start downloading the stable release after version check.
    ///
    /// This event is sent from the version check thread when the remote version
    /// is newer than the current version, triggering the actual download to begin.
    StartStableReleaseDownload,
    /// Result of the stable-release version check, with the tag that was checked.
    ///
    /// The tag lets the confirmed release be downloaded without resolving
    /// `/releases/latest` a second time.
    StableReleaseChecked {
        outcome: StableReleaseCheckOutcome,
        tag: String,
    },
    /// Requests a background import for the given library index (or the current library if `None`).
    ///
    /// When `force` is `true`, every file is re-fingerprinted regardless of its stored
    /// `mtime` and `file_size`. When `false`, files whose metadata has not changed are
    /// skipped (incremental mode).
    ImportLibrary {
        library_index: Option<usize>,
        force: bool,
    },
    /// Signals that a background import completed and recorded its results.
    ///
    /// The [`TaskManager`](crate::task::TaskManager) intercepts this event to
    /// drain any queued imports and to start thumbnail extraction.
    ImportFinished {
        library_index: Option<usize>,
    },
    /// Signals that a background import failed before recording results.
    ///
    /// The [`TaskManager`](crate::task::TaskManager) intercepts this event to
    /// drain any queued imports without starting thumbnail extraction.
    ImportFailed {
        library_index: Option<usize>,
    },
    /// Signals that a background thumbnail extraction has finished.
    ///
    /// Emitted by [`ThumbnailExtractionTask`](crate::task::thumbnail::ThumbnailExtractionTask)
    /// when it completes (regardless of whether any thumbnails were extracted).
    /// The [`TaskManager`](crate::task::TaskManager) intercepts this event to
    /// drain any queued extractions that accumulated while the task was running.
    ThumbnailExtractionFinished {
        library_index: Option<usize>,
    },
    /// Requests a background dictionary index scan.
    ///
    /// Emitted after a dictionary was installed, uploaded or deleted, and when
    /// the user asks to reload the dictionaries. The [`TaskManager`](crate::task::TaskManager) intercepts this
    /// event and starts a [`DictionaryIndexTask`](crate::task::dictionary_index::DictionaryIndexTask)
    /// if one is not already running.
    ReindexDictionaries,
    /// Requests that the app load the dictionaries again from the database.
    ///
    /// Emitted by [`DictionaryIndexTask`](crate::task::dictionary_index::DictionaryIndexTask)
    /// when the files it recorded changed, and when it starts or finishes
    /// indexing one of them. The app main loop calls
    /// [`Context::load_dictionaries`](crate::context::Context::load_dictionaries).
    ReloadDictionaries,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum AppCmd {
    Sketch,
    Calculator,
    Dictionary { query: String, language: String },
    SettingsEditor,
    TouchEvents,
    RotationValues,
}

#[derive(Debug, Copy, Clone, Hash, Eq, PartialEq)]
pub enum ViewId {
    Home,
    Reader,
    SortMenu,
    MainMenu,
    TitleMenu,
    SelectionMenu,
    AnnotationMenu,
    BatteryMenu,
    ClockMenu,
    SearchTargetMenu,
    InputHistoryMenu,
    KeyboardLayoutMenu,
    Frontlight,
    Dictionary,
    FontSizeMenu,
    TextAlignMenu,
    FontFamilyMenu,
    MarginWidthMenu,
    ContrastExponentMenu,
    ContrastGrayMenu,
    LineHeightMenu,
    DirectoryMenu,
    BookMenu,
    LibraryMenu,
    PageMenu,
    PresetMenu,
    MarginCropperMenu,
    SearchMenu,
    // TODO(ogkevin): merge all these settings editor view IDs into one
    SettingsMenu,
    SettingsValueMenu,
    SettingsCategoryEditor,
    LibraryEditor,
    LibraryRename,
    LibraryRenameInput,
    AutoSuspendInput,
    AutosleepGraceInput,
    AutoPowerOffInput,
    WifiIdleTimeoutInput,
    AutoFrontlightBrightnessInput,
    AutoFrontlightManualCoordinatesInput,
    SettingsRetentionInput,
    DbBackupRetentionInput,
    IntermissionSuspendInput,
    IntermissionPowerOffInput,
    IntermissionShareInput,
    OtlpEndpointInput,
    NtpServerInput,
    PyroscopeEndpointInput,
    RefreshRateByKindEditor,
    RefreshRateKindPairEditor,
    RefreshRateRegularInput,
    RefreshRateInvertedInput,
    RefreshRateByKindRegularInput,
    RefreshRateByKindInvertedInput,
    SketchMenu,
    RenameDocument,
    RenameDocumentInput,
    GoToPage,
    GoToPageInput,
    GoToResultsPage,
    GoToResultsPageInput,
    NamePage,
    NamePageInput,
    EditNote,
    EditNoteInput,
    EditLanguages,
    EditLanguagesInput,
    HomeSearchInput,
    ReaderSearchInput,
    DictionarySearchInput,
    CalculatorInput,
    SearchBar,
    AddressBar,
    AddressBarInput,
    Keyboard,
    AboutDialog,
    Companion,
    ShareDialog,
    ForceImportConfirm,
    MarginCropper,
    TopBottomBars,
    TableOfContents,
    MessageNotif(Id),
    SubMenu(u8),
    Ota(ota::OtaViewId),
    FileChooser,
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
pub enum SliderId {
    FontSize,
    ContrastExponent,
    ContrastGray,
}

impl SliderId {
    pub fn label(self) -> String {
        match self {
            SliderId::FontSize => "Font Size".to_string(),
            SliderId::ContrastExponent => "Contrast Exponent".to_string(),
            SliderId::ContrastGray => "Contrast Gray".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Align {
    Left(i32),
    Right(i32),
    Center,
}

impl Align {
    #[inline]
    pub fn offset(&self, width: i32, container_width: i32) -> i32 {
        match *self {
            Align::Left(dx) => dx,
            Align::Right(dx) => container_width - width - dx,
            Align::Center => (container_width - width) / 2,
        }
    }
}

#[derive(Debug, Copy, Clone)]
pub enum KeyboardEvent {
    Append(char),
    Partial(char),
    Move { target: TextKind, dir: LinearDir },
    Delete { target: TextKind, dir: LinearDir },
    Arrow(Dir),
    Submit,
    Tab,
    Escape,
    Control(char),
}

#[derive(Debug, Copy, Clone)]
pub enum TextKind {
    Char,
    Word,
    Extremum,
}

#[derive(Debug, Clone)]
pub enum EntryKind {
    Message(String, Option<String>),
    Command(String, EntryId),
    CheckBox(String, EntryId, bool),
    RadioButton(String, EntryId, bool),
    SubMenu(String, Vec<EntryKind>),
    More(Vec<EntryKind>),
    Separator,
}

#[derive(Debug, Clone, Eq, PartialEq)]
pub enum EntryId {
    About,
    SystemInfo,
    OpenDocumentation,
    LoadLibrary(usize),
    Load(PathBuf),
    Save,
    CleanUp,
    Sort(SortMethod),
    ReverseOrder,
    EmptyTrash,
    Rename(PathBuf),
    Remove(PathBuf),
    CopyTo(PathBuf, usize),
    MoveTo(PathBuf, usize),
    AddDirectory(PathBuf),
    SelectDirectory(PathBuf),
    ToggleSelectDirectory(PathBuf),
    SetStatus(PathBuf, SimpleStatus),
    SearchAuthor(String),
    RemovePreset(usize),
    FirstColumn(FirstColumn),
    SecondColumn(SecondColumn),
    ThumbnailPreviews,
    ApplyCroppings(usize, PageScheme),
    RemoveCroppings,
    SetZoomMode(ZoomMode),
    SetScrollMode(ScrollMode),
    SetPageName,
    RemovePageName,
    HighlightSelection,
    AnnotateSelection,
    DefineSelection,
    SearchForSelection,
    AdjustSelection,
    Annotations,
    Bookmarks,
    RemoveAnnotation([TextLocation; 2]),
    EditAnnotationNote([TextLocation; 2]),
    RemoveAnnotationNote([TextLocation; 2]),
    GoTo(usize),
    GoToSelectedPageName,
    SearchDirection(LinearDir),
    SetButtonScheme(ButtonScheme),
    SetFontFamily(String),
    SetDefaultFontFamily(String),
    SetFontSize(i32),
    SetTextAlign(TextAlign),
    SetMarginWidth(i32),
    SetLineHeight(i32),
    SetContrastExponent(i32),
    SetContrastGray(i32),
    SetRotation(RotationMode),
    SetSearchTarget(Option<DictionaryId>),
    SetInputText(ViewId, String),
    SetKeyboardLayout(String),
    SetLocale(Option<LanguageIdentifier>),
    // TODO(ogkevin): Make one entryId for settings editor
    EditLibraryName,
    EditLibraryPath,
    DeleteLibrary(usize),
    SetFinishedAction(FinishedAction),
    SetLibraryFinishedAction(usize, FinishedAction),
    ClearLibraryFinishedAction(usize),
    SetIntermission(settings::IntermKind, settings::IntermissionDisplay),
    SetIntermissionFillColor(Color),
    ShowIntermission(settings::IntermKind),
    EditIntermissionImage(settings::IntermKind),
    ToggleShowHidden,
    #[deprecated(note = "Use ToggleEvent::Settings instead")]
    ToggleSleepCover,
    #[deprecated(note = "Use ToggleEvent::Settings instead")]
    ToggleAutoShare,
    EditAutoSuspend,
    EditAutosleepGrace,
    SetStartupMode(StartupMode),
    SetAutosleepMode(crate::device::soft_suspend::mode::AutosleepMode),
    EditAutoPowerOff,
    EditAutoFrontlightBrightness,
    EditAutoFrontlightManualCoordinates,
    EditSettingsRetention,
    EditDbBackupRetention,
    SetLogLevel(tracing::Level),
    EditOtlpEndpoint,
    EditNtpServer,
    EditPyroscopeEndpoint,
    ToggleFuzzy,
    ToggleInverted,
    ToggleDithered,
    OpenCompanion,
    SetWifiMode(crate::settings::WifiMode),
    EditWifiIdleTimeout,
    Rotate(i8),
    Launch(AppCmd),
    SetPenSize(i32),
    SetPenColor(Color),
    TogglePenDynamism,
    TogglePenEraser,
    Undo,
    Redo,
    ReloadDictionaries,
    RequestForceImport,
    New,
    Refresh,
    TakeScreenshot,
    /// The user asked to restart Cadmus.
    ///
    /// This is user intent and a device may refuse it. To end the process on Cadmus's own
    /// decision, send [`Event::Exit`] instead.
    Restart,
    /// The user asked to reboot the device.
    ///
    /// This is user intent and a device may refuse it. To end the process on Cadmus's own
    /// decision, send [`Event::Exit`] instead.
    Reboot,
    /// The user asked to quit Cadmus.
    ///
    /// This is user intent and a device may refuse it. To end the process on Cadmus's own
    /// decision, send [`Event::Exit`] instead.
    Quit,
    Suspend,
    /// The user asked to power off the device.
    ///
    /// This is user intent and a device may refuse it. To end the process on Cadmus's own
    /// decision, send [`Event::Exit`] instead.
    PowerOff,
    /// Switch to the peer Cadmus install (main ↔ test).
    ///
    /// Lifecycle code that must end the process must send [`Event::Exit`] or return
    /// [`EventOutcome::Exit`](crate::device::EventOutcome::Exit) instead of sending this event.
    SwitchInstall,
    CheckForUpdates,
    FileEntry(PathBuf),
    Ota(OtaEntryId),
    /// Open the per-kind refresh rate editor for the given file extension.
    EditRefreshRateByKind(FileExtension),
    /// Delete the per-kind refresh rate override for the given file extension.
    DeleteRefreshRateByKind(FileExtension),
    /// Add a new per-kind refresh rate override (opens extension picker submenu).
    AddRefreshRateByKind,
    /// Toggle whether a file extension is indexed during import.
    ToggleAllowedKind(FileExtension),
    /// Toggle whether metadata is extracted for a file extension during import.
    ToggleMetadataKind(FileExtension),
    /// Toggle whether a file extension is rendered with dithering.
    ToggleDitheredKind(FileExtension),
    SyncTime,
}

impl EntryKind {
    pub fn is_separator(&self) -> bool {
        matches!(*self, EntryKind::Separator)
    }

    pub fn text(&self) -> &str {
        match *self {
            EntryKind::Message(ref s, ..)
            | EntryKind::Command(ref s, ..)
            | EntryKind::CheckBox(ref s, ..)
            | EntryKind::RadioButton(ref s, ..)
            | EntryKind::SubMenu(ref s, ..) => s,
            EntryKind::More(..) => "More",
            _ => "",
        }
    }

    pub fn get(&self) -> Option<bool> {
        match *self {
            EntryKind::CheckBox(_, _, v) | EntryKind::RadioButton(_, _, v) => Some(v),
            _ => None,
        }
    }

    pub fn set(&mut self, value: bool) {
        match *self {
            EntryKind::CheckBox(_, _, ref mut v) | EntryKind::RadioButton(_, _, ref mut v) => {
                *v = value
            }
            _ => (),
        }
    }
}

pub struct RenderData {
    pub id: Option<Id>,
    pub rect: Rectangle,
    pub mode: UpdateMode,
    pub wait: bool,
}

impl RenderData {
    pub fn new(id: Id, rect: Rectangle, mode: UpdateMode) -> RenderData {
        RenderData {
            id: Some(id),
            rect,
            mode,
            wait: true,
        }
    }

    pub fn no_wait(id: Id, rect: Rectangle, mode: UpdateMode) -> RenderData {
        RenderData {
            id: Some(id),
            rect,
            mode,
            wait: false,
        }
    }

    pub fn expose(rect: Rectangle, mode: UpdateMode) -> RenderData {
        RenderData {
            id: None,
            rect,
            mode,
            wait: true,
        }
    }
}

pub struct UpdateData {
    pub token: u32,
    pub time: Instant,
    pub rect: Rectangle,
}

pub const MAX_UPDATE_DELAY: Duration = Duration::from_millis(600);

impl UpdateData {
    pub fn has_completed(&self) -> bool {
        self.time.elapsed() >= MAX_UPDATE_DELAY
    }
}

type RQ = FxHashMap<(UpdateMode, bool), Vec<(Option<Id>, Rectangle)>>;
pub struct RenderQueue(RQ);

impl RenderQueue {
    pub fn new() -> RenderQueue {
        RenderQueue(FxHashMap::default())
    }

    pub fn add(&mut self, data: RenderData) {
        self.entry((data.mode, data.wait))
            .or_insert_with(|| Vec::new())
            .push((data.id, data.rect));
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.0.values().map(|v| v.len()).sum()
    }
}

impl Default for RenderQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl Deref for RenderQueue {
    type Target = RQ;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for RenderQueue {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

pub static ID_FEEDER: IdFeeder = IdFeeder::new(1);
pub struct IdFeeder(AtomicU64);
pub type Id = u64;

impl IdFeeder {
    pub const fn new(id: Id) -> Self {
        IdFeeder(AtomicU64::new(id))
    }

    pub fn next(&self) -> Id {
        self.0.fetch_add(1, Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Point;

    fn rect(x: i32, y: i32, width: i32, height: i32) -> Rectangle {
        Rectangle::new(Point::new(x, y), Point::new(x + width, y + height))
    }

    fn update(token: u32, rect: Rectangle) -> UpdateData {
        UpdateData {
            token,
            time: Instant::now(),
            rect,
        }
    }

    #[test]
    fn retain_updates_outside_keeps_non_intersecting_updates_in_order() {
        let mut updating = vec![
            update(1, rect(20, 20, 5, 5)),
            update(2, rect(0, 0, 10, 10)),
            update(3, rect(30, 30, 5, 5)),
            update(4, rect(5, 5, 10, 10)),
            update(5, rect(40, 40, 5, 5)),
        ];

        retain_updates_outside(&mut updating, &rect(0, 0, 10, 10));

        let tokens: Vec<u32> = updating.iter().map(|update| update.token).collect();
        assert_eq!(tokens, vec![1, 3, 5]);
    }

    #[test]
    fn retain_updates_outside_keeps_everything_when_nothing_intersects() {
        let mut updating = vec![update(1, rect(20, 20, 5, 5)), update(2, rect(30, 30, 5, 5))];

        retain_updates_outside(&mut updating, &rect(0, 0, 10, 10));

        let tokens: Vec<u32> = updating.iter().map(|update| update.token).collect();
        assert_eq!(tokens, vec![1, 2]);
    }
}
