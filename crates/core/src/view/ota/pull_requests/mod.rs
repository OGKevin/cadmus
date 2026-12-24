//! The Pull request list view.
//!
//! The screen is a component tree owned by a thin legacy [`View`], as the UI
//! guide allows while the top-level View type is still the legacy trait. The
//! view owns the [`State`] and the jobs that load Pull requests and their Build
//! statuses, and turns the tree's outputs into messages for the OTA view.

use std::collections::HashSet;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use chrono::Utc;
use secrecy::SecretString;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::device::inhibitor::{Inhibitor, InhibitorGuard, Kind, SoftSuspendName};
use crate::device::wifi::WifiSession;
use crate::device::{AppContext, DeviceCapabilities as _, DeviceIdentity as _};
use crate::framebuffer::UpdateMode;
use crate::geom::{Point, Rectangle};
use crate::gesture::GestureEvent;
use crate::github::builds::BuildStatus;
use crate::github::types::PullRequest;
use crate::github::{ApiCallError, GithubClient, GithubError};
use crate::input::{ButtonCode, DeviceEvent};
use crate::runtime::Job;
use crate::view::component::LegacyAdapter;
use crate::view::ota::OtaDownloadKind;
use crate::view::{Bus, Event, Hub, RenderData, RenderQueue, View};

mod model;
mod screen;

use model::{Entry, EntryStatus, Failure, Listed, State};
use screen::{Screen, ScreenOutput};

const WIFI_LEASE: &str = "ota-pull-requests";

/// Where every list takes its load generation from.
///
/// It is process-wide because a replaced list can leave answers queued on the
/// hub. Counting per list would give the next list the same generations, so it
/// would accept those answers, and a queued token rejection would delete the
/// token it signed in with.
static NEXT_GENERATION: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
struct Intervals {
    check: Duration,
    dots: Duration,
}

impl Intervals {
    const PRODUCTION: Self = Self {
        check: Duration::from_secs(30),
        dots: Duration::from_millis(600),
    };
}

/// What a list load produced.
#[derive(Debug, Clone)]
enum LoadOutcome {
    Loaded(Vec<PullRequest>),
    Failed(Failure),
    TokenInvalid,
}

/// One load answer on the hub.
#[derive(Debug, Clone)]
pub(in crate::view::ota) struct LoadResultMessage {
    generation: u64,
    outcome: LoadOutcome,
}

/// What one status request produced.
#[derive(Debug, Clone)]
enum StatusUpdate {
    Known(BuildStatus),
    Unavailable,
}

/// One Build status answer on the hub.
#[derive(Debug, Clone)]
pub(in crate::view::ota) struct StatusResultMessage {
    generation: u64,
    number: u32,
    head_sha: String,
    update: StatusUpdate,
}

/// What the Pull request list reports: to its parent through the bus, and to
/// itself through the hub for its jobs' answers.
#[derive(Debug, Clone)]
pub(in crate::view::ota) enum ListMessage {
    Install(OtaDownloadKind),
    Back,
    SignInRejected,
    Load(LoadResultMessage),
    Status(StatusResultMessage),
    TokenInvalid { generation: u64 },
    DotsTick { generation: u64, epoch: u64 },
}

/// An event on the bus that carries a [`ListMessage`].
#[derive(Debug, Clone)]
pub struct PullRequestListEvent(pub(in crate::view::ota) ListMessage);

#[derive(Clone)]
struct GithubAuth {
    token: SecretString,
    #[cfg(test)]
    api_base: Option<http::Uri>,
}

impl GithubAuth {
    fn client(&self) -> Result<GithubClient, GithubError> {
        let client = GithubClient::new(Some(self.token.clone()))?;
        #[cfg(test)]
        let client = match &self.api_base {
            Some(base) => client.with_api_base(base.clone()),
            None => client,
        };
        Ok(client)
    }
}

struct TimerJob {
    auth: GithubAuth,
    hub: Hub,
    wifi: Arc<WifiSession>,
    inhibitor: Arc<Inhibitor>,
    generation: Arc<AtomicU64>,
    building: Arc<Mutex<Vec<(u32, String)>>>,
    guard: Arc<Mutex<Option<InhibitorGuard>>>,
    check_interval: Duration,
    immediate: bool,
}

/// Empties the shared Soft suspend slot when the timer job ends.
struct ClearGuard(Arc<Mutex<Option<InhibitorGuard>>>);

impl Drop for ClearGuard {
    fn drop(&mut self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

/// Window that shows the full-screen Pull request list.
pub(in crate::view::ota) struct PullRequestsView {
    adapter: LegacyAdapter<Screen>,
    rect: Rectangle,
    state: State,
    auth: GithubAuth,
    wifi: Arc<WifiSession>,
    inhibitor: Arc<Inhibitor>,
    generation: Arc<AtomicU64>,
    requested: HashSet<(u32, String)>,
    building: Arc<Mutex<Vec<(u32, String)>>>,
    intervals: Intervals,
    load_job: Option<Job>,
    load_in_flight: bool,
    status_jobs: Vec<Job>,
    timer: Option<(Job, Arc<Mutex<Option<InhibitorGuard>>>)>,
    dots_job: Option<(Job, Arc<AtomicBool>)>,
    dots_epoch: u64,
    suspended: bool,
    finished: bool,
}

impl PullRequestsView {
    /// Opens the list over `rect` and starts loading at once.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(in crate::view::ota) fn new(
        rect: Rectangle,
        token: SecretString,
        hub: &Hub,
        context: &mut AppContext,
    ) -> Self {
        Self::from_auth(
            rect,
            GithubAuth {
                token,
                #[cfg(test)]
                api_base: None,
            },
            hub,
            context,
            Intervals::PRODUCTION,
        )
    }

    #[cfg(test)]
    fn new_for_test(
        rect: Rectangle,
        token: SecretString,
        hub: &Hub,
        context: &mut AppContext,
        base: Option<http::Uri>,
        intervals: Intervals,
    ) -> Self {
        Self::from_auth(
            rect,
            GithubAuth {
                token,
                api_base: base,
            },
            hub,
            context,
            intervals,
        )
    }

    fn from_auth(
        rect: Rectangle,
        auth: GithubAuth,
        hub: &Hub,
        context: &mut AppContext,
        intervals: Intervals,
    ) -> Self {
        let state = State::Loading;
        let now = Utc::now();
        let screen = Screen::new(
            &state,
            now,
            context.device.dpi(),
            context.device.color_samples(),
        );
        let adapter = LegacyAdapter::new(screen, rect, |_| None).laid_out(context);
        let mut view = Self {
            adapter,
            rect,
            state,
            auth,
            wifi: Arc::clone(&context.wifi_session),
            inhibitor: Arc::clone(&context.inhibitor),
            generation: Arc::new(AtomicU64::new(0)),
            requested: HashSet::new(),
            building: Arc::new(Mutex::new(Vec::new())),
            intervals,
            load_job: None,
            load_in_flight: false,
            status_jobs: Vec::new(),
            timer: None,
            dots_job: None,
            dots_epoch: 0,
            suspended: false,
            finished: false,
        };
        view.spawn_load_job(hub);
        view.reconcile_dots(hub);
        view
    }

    fn current_generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    fn spawn_load_job(&mut self, hub: &Hub) {
        let generation = NEXT_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        self.generation.store(generation, Ordering::SeqCst);
        self.load_in_flight = true;
        self.load_job = Some(spawn_load(
            generation,
            self.auth.clone(),
            hub.clone(),
            Arc::clone(&self.wifi),
        ));
    }

    fn start_load(
        &mut self,
        show_loading: bool,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        self.status_jobs.clear();
        self.requested.clear();
        if show_loading {
            self.stop_timer();
            self.building
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clear();
            self.state = State::Loading;
            self.rebuild(rq, context);
            self.reconcile_dots(hub);
        }
        self.spawn_load_job(hub);
    }

    fn sync_page(&mut self) {
        let page = self.adapter.component().page();
        if let State::Listed(listed) = &mut self.state {
            listed.page = page;
        }
    }

    fn rebuild(&mut self, rq: &mut RenderQueue, context: &mut AppContext) {
        let now = Utc::now();
        *self.adapter.component_mut() = Screen::new(
            &self.state,
            now,
            context.device.dpi(),
            context.device.color_samples(),
        );
        self.adapter.relayout(context);
        rq.add(RenderData::new(
            self.adapter.id(),
            self.rect,
            UpdateMode::Gui,
        ));
        self.sync_page();
    }

    fn refresh_building(&mut self) {
        let building = match &self.state {
            State::Listed(listed) => listed
                .entries
                .iter()
                .filter(|entry| entry.is_building())
                .map(|entry| {
                    (
                        entry.pull_request.number,
                        entry.pull_request.head.sha.clone(),
                    )
                })
                .collect(),
            State::Loading | State::Failed(_) => Vec::new(),
        };
        *self.building.lock().unwrap_or_else(|e| e.into_inner()) = building;
    }

    fn start_timer(&mut self, immediate: bool, hub: &Hub) {
        let slot = Arc::new(Mutex::new(None));
        let job = spawn_timer(TimerJob {
            auth: self.auth.clone(),
            hub: hub.clone(),
            wifi: Arc::clone(&self.wifi),
            inhibitor: Arc::clone(&self.inhibitor),
            generation: Arc::clone(&self.generation),
            building: Arc::clone(&self.building),
            guard: Arc::clone(&slot),
            check_interval: self.intervals.check,
            immediate,
        });
        self.timer = Some((job, slot));
    }

    fn stop_timer(&mut self) {
        if let Some((_, slot)) = self.timer.take() {
            slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        }
    }

    fn reconcile_timer(&mut self, hub: &Hub, immediate: bool) {
        let building = !self
            .building
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty();
        let should_run =
            !self.suspended && !self.finished && matches!(self.state, State::Listed(_)) && building;
        if should_run {
            if self.timer.is_none() {
                self.start_timer(immediate, hub);
            }
        } else if self.timer.is_some() {
            self.stop_timer();
        }
    }

    fn start_dots(&mut self, hub: &Hub) {
        self.dots_epoch = self.dots_epoch.wrapping_add(1);
        let epoch = self.dots_epoch;
        let pending = Arc::new(AtomicBool::new(false));
        let job = spawn_dots(
            epoch,
            hub.clone(),
            Arc::clone(&self.generation),
            Arc::clone(&pending),
            self.intervals.dots,
        );
        self.dots_job = Some((job, pending));
    }

    fn stop_dots(&mut self) {
        self.dots_job = None;
        self.dots_epoch = self.dots_epoch.wrapping_add(1);
    }

    fn has_visible_dots(&self) -> bool {
        match &self.state {
            State::Loading => true,
            State::Failed(_) => false,
            State::Listed(listed) => self.adapter.component().visible_rows().any(|index| {
                matches!(
                    listed.entries.get(index).map(|entry| &entry.status),
                    Some(EntryStatus::Checking)
                )
            }),
        }
    }

    fn reconcile_dots(&mut self, hub: &Hub) {
        let needed = !self.suspended && !self.finished && self.has_visible_dots();
        if needed {
            if self.dots_job.is_none() {
                self.start_dots(hub);
            }
        } else if self.dots_job.is_some() {
            self.stop_dots();
        }
    }

    fn start_visible_statuses(&mut self, hub: &Hub) {
        if self.suspended || self.finished {
            return;
        }
        let generation = self.current_generation();
        let candidates = match &self.state {
            State::Listed(listed) => self
                .adapter
                .component()
                .visible_rows()
                .filter_map(|index| listed.entries.get(index))
                .filter(|entry| matches!(entry.status, EntryStatus::Checking))
                .map(|entry| {
                    (
                        entry.pull_request.number,
                        entry.pull_request.head.sha.clone(),
                    )
                })
                .collect::<Vec<_>>(),
            State::Loading | State::Failed(_) => Vec::new(),
        };
        let requests = candidates
            .into_iter()
            .filter(|key| self.requested.insert(key.clone()))
            .collect::<Vec<_>>();
        if requests.is_empty() {
            return;
        }
        self.status_jobs.retain(|job| !job.is_finished());
        let job = spawn_status_batch(
            generation,
            requests,
            self.auth.clone(),
            hub.clone(),
            Arc::clone(&self.wifi),
        );
        self.status_jobs.push(job);
    }

    fn stop_all_jobs(&mut self) {
        self.load_job = None;
        self.status_jobs.clear();
        self.stop_timer();
        self.stop_dots();
        self.adapter.stop_jobs();
    }

    fn finish(&mut self) {
        self.finished = true;
        self.stop_all_jobs();
        self.load_in_flight = false;
        self.requested.clear();
        self.building
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }

    fn suspend(&mut self) {
        self.suspended = true;
        self.stop_all_jobs();
        self.requested.clear();
    }

    fn wake_up(&mut self, hub: &Hub, context: &AppContext) {
        self.wake_up_with_cycle(hub, suspend_cycle_active(context));
    }

    fn wake_up_with_cycle(&mut self, hub: &Hub, cycle_active: bool) {
        if cycle_active || !self.suspended || self.finished {
            return;
        }
        self.suspended = false;
        if self.load_in_flight {
            self.status_jobs.clear();
            self.requested.clear();
            self.spawn_load_job(hub);
        }
        self.start_visible_statuses(hub);
        self.refresh_building();
        self.reconcile_timer(hub, true);
        self.reconcile_dots(hub);
    }

    fn on_load_result(
        &mut self,
        message: LoadResultMessage,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        let LoadResultMessage {
            generation,
            outcome,
        } = message;
        if generation != self.current_generation() || self.suspended || self.finished {
            return;
        }
        self.load_job = None;
        self.load_in_flight = false;
        match outcome {
            LoadOutcome::Loaded(entries) => {
                let (page, confirming) = match std::mem::replace(&mut self.state, State::Loading) {
                    State::Listed(listed) => (listed.page, listed.confirming),
                    State::Loading | State::Failed(_) => (0, None),
                };
                self.state = State::Listed(Listed {
                    entries: entries.into_iter().map(Entry::new).collect(),
                    page,
                    confirming,
                });
                self.rebuild(rq, context);
                self.refresh_building();
                self.reconcile_timer(hub, false);
                self.start_visible_statuses(hub);
                self.reconcile_dots(hub);
            }
            LoadOutcome::Failed(failure) => {
                self.state = State::Failed(failure);
                self.rebuild(rq, context);
                self.refresh_building();
                self.reconcile_timer(hub, false);
                self.reconcile_dots(hub);
            }
            LoadOutcome::TokenInvalid => {}
        }
    }

    fn on_status_result(
        &mut self,
        message: StatusResultMessage,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        let StatusResultMessage {
            generation,
            number,
            head_sha,
            update,
        } = message;
        if generation != self.current_generation() || self.suspended || self.finished {
            return;
        }
        let index = match &self.state {
            State::Listed(listed) => listed.entries.iter().position(|entry| {
                entry.pull_request.number == number && entry.pull_request.head.sha == head_sha
            }),
            State::Loading | State::Failed(_) => None,
        };
        let Some(index) = index else {
            return;
        };
        self.requested.remove(&(number, head_sha));
        let new_status = match update {
            StatusUpdate::Known(status) => EntryStatus::Known(status),
            StatusUpdate::Unavailable => EntryStatus::Unavailable,
        };
        let State::Listed(listed) = &mut self.state else {
            return;
        };
        if listed.entries[index].status == new_status {
            return;
        }
        listed.entries[index].status = new_status;
        let now = Utc::now();
        let entry = match &self.state {
            State::Listed(listed) => &listed.entries[index],
            State::Loading | State::Failed(_) => return,
        };
        self.adapter.component_mut().set_entry(index, entry, now);
        let visible = self.adapter.component().visible_rows().contains(&index);
        if visible {
            self.adapter.relayout(context);
            if let Some(rect) = self.adapter.component().row_rect(index) {
                rq.add(RenderData::new(self.adapter.id(), rect, UpdateMode::Gui));
            }
        }
        self.refresh_building();
        self.reconcile_timer(hub, false);
        self.reconcile_dots(hub);
    }

    fn on_dots_tick(&mut self, generation: u64, epoch: u64, hub: &Hub, rq: &mut RenderQueue) {
        if epoch != self.dots_epoch {
            return;
        }
        if let Some((_, pending)) = &self.dots_job {
            pending.store(false, Ordering::Release);
        }
        if generation != self.current_generation() || self.suspended || self.finished {
            return;
        }
        if self.dots_job.is_none() {
            return;
        }
        if !self.has_visible_dots() {
            self.reconcile_dots(hub);
            return;
        }
        let rects = self.adapter.component_mut().step_dots();
        for rect in rects {
            rq.add(RenderData::no_wait(
                self.adapter.id(),
                rect,
                UpdateMode::Gui,
            ));
        }
    }

    fn handle_list_message(
        &mut self,
        message: ListMessage,
        hub: &Hub,
        bus: &mut Bus,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        match message {
            ListMessage::Load(message) => {
                self.on_load_result(message, hub, rq, context);
                true
            }
            ListMessage::Status(message) => {
                self.on_status_result(message, hub, rq, context);
                true
            }
            ListMessage::TokenInvalid { generation } => {
                if generation == self.current_generation() && !self.suspended && !self.finished {
                    self.finish();
                    bus.push_back(Event::PullRequestList(PullRequestListEvent(
                        ListMessage::SignInRejected,
                    )));
                }
                true
            }
            ListMessage::DotsTick { generation, epoch } => {
                self.on_dots_tick(generation, epoch, hub, rq);
                true
            }
            ListMessage::Install(_) | ListMessage::Back | ListMessage::SignInRejected => false,
        }
    }

    fn handle_output(
        &mut self,
        output: ScreenOutput,
        hub: &Hub,
        bus: &mut Bus,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        match output {
            ScreenOutput::Back => {
                self.finish();
                bus.push_back(Event::PullRequestList(PullRequestListEvent(
                    ListMessage::Back,
                )));
            }
            ScreenOutput::Install => {
                let target = match &mut self.state {
                    State::Listed(listed) => listed.confirming.take().map(|boxed| boxed.target()),
                    State::Loading | State::Failed(_) => None,
                };
                if let Some(target) = target {
                    self.finish();
                    bus.push_back(Event::PullRequestList(PullRequestListEvent(
                        ListMessage::Install(target),
                    )));
                }
            }
            ScreenOutput::Choose(index) => {
                self.sync_page();
                let confirmation = match &self.state {
                    State::Listed(listed) => {
                        listed.entries.get(index).and_then(Entry::confirmation)
                    }
                    State::Loading | State::Failed(_) => None,
                };
                if let State::Listed(listed) = &mut self.state {
                    listed.confirming = confirmation;
                }
                self.rebuild(rq, context);
                self.reconcile_dots(hub);
            }
            ScreenOutput::Cancel => {
                self.sync_page();
                if let State::Listed(listed) = &mut self.state {
                    listed.confirming = None;
                }
                self.rebuild(rq, context);
                self.reconcile_dots(hub);
            }
            ScreenOutput::Page(page) => {
                if let State::Listed(listed) = &mut self.state {
                    listed.page = page;
                }
                self.sync_page();
                self.start_visible_statuses(hub);
                self.reconcile_dots(hub);
            }
            ScreenOutput::Refresh => {
                self.start_load(false, hub, rq, context);
            }
            ScreenOutput::Retry => {
                self.start_load(true, hub, rq, context);
            }
        }
    }

    fn consumes(&self, evt: &Event) -> bool {
        match evt {
            Event::Gesture(gesture) => {
                gesture_position(gesture).is_none_or(|point| self.rect.includes(point))
            }
            Event::Device(DeviceEvent::Button {
                code: ButtonCode::Forward | ButtonCode::Backward,
                ..
            }) => true,
            Event::Device(DeviceEvent::Finger { position, .. }) => self.rect.includes(*position),
            _ => false,
        }
    }
}

impl Drop for PullRequestsView {
    fn drop(&mut self) {
        self.load_job = None;
        self.status_jobs.clear();
        self.stop_timer();
        self.dots_job = None;
        self.adapter.stop_jobs();
    }
}

#[expect(deprecated)]
impl crate::view::LegacyView for PullRequestsView {}

#[async_trait::async_trait(?Send)]
impl View for PullRequestsView {
    fn stop_jobs(&self) {
        if let Some(job) = &self.load_job {
            job.cancel();
        }
        for job in &self.status_jobs {
            job.cancel();
        }
        if let Some((job, slot)) = &self.timer {
            job.cancel();
            slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        }
        if let Some((job, _)) = &self.dots_job {
            job.cancel();
        }
        self.adapter.stop_jobs();
    }

    fn take_background_jobs(&mut self, jobs: &mut Vec<Job>) {
        if let Some(job) = self.load_job.take() {
            jobs.push(job);
        }
        jobs.append(&mut self.status_jobs);
        if let Some((job, slot)) = self.timer.take() {
            slot.lock().unwrap_or_else(|e| e.into_inner()).take();
            jobs.push(job);
        }
        if let Some((job, _)) = self.dots_job.take() {
            jobs.push(job);
        }
        self.adapter.take_background_jobs(jobs);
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
        match evt {
            Event::Suspend => {
                self.suspend();
                return false;
            }
            Event::WakeUp => {
                self.wake_up(hub, context);
                return false;
            }
            Event::PullRequestList(PullRequestListEvent(message)) => {
                return self.handle_list_message(message.clone(), hub, bus, rq, context);
            }
            _ => {}
        }
        let (handled, outputs) = self.adapter.dispatch(evt, hub, rq, context).await;
        for output in outputs {
            self.handle_output(output, hub, bus, rq, context);
        }
        handled || self.consumes(evt)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, context, rect), fields(rect = ?rect)))]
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

    fn id(&self) -> crate::view::Id {
        self.adapter.id()
    }

    fn resize(
        &mut self,
        rect: Rectangle,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        self.rect = rect;
        self.adapter.resize(rect, hub, rq, context);
        self.sync_page();
        if !self.suspended && !self.finished {
            self.start_visible_statuses(hub);
            self.reconcile_dots(hub);
        }
    }
}

async fn select_cancel<T>(
    cancel: &CancellationToken,
    future: impl Future<Output = T>,
) -> Option<T> {
    tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        value = future => Some(value),
    }
}

fn send_token_invalid(hub: &Hub, generation: u64) {
    let message = ListMessage::TokenInvalid { generation };
    hub.send(Event::PullRequestList(PullRequestListEvent(message)).into())
        .ok();
}

fn suspend_cycle_active(context: &AppContext) -> bool {
    #[cfg(any(feature = "kobo", all(docsrs, target_os = "linux")))]
    {
        context.suspend.is_some()
    }
    #[cfg(not(any(feature = "kobo", all(docsrs, target_os = "linux"))))]
    {
        let _ = context;
        false
    }
}

fn load_failure(error: &ApiCallError) -> Failure {
    match error.status_code() {
        Some(status) => Failure::Rejected(status.as_u16()),
        None => Failure::Unreachable,
    }
}

async fn load_pull_requests(auth: &GithubAuth, wifi: &WifiSession) -> Option<LoadOutcome> {
    let client = match auth.client() {
        Ok(client) => client,
        Err(error) => {
            tracing::warn!(error = %error, "Failed to build GitHub client for Pull request list");
            return Some(LoadOutcome::Failed(Failure::Unreachable));
        }
    };
    let _lease = match wifi.acquire(WIFI_LEASE).await {
        Ok(lease) => lease,
        Err(error) => {
            tracing::warn!(error = %error, "Failed to acquire WiFi lease for Pull request list");
            return Some(LoadOutcome::Failed(Failure::Offline));
        }
    };
    match client.open_pull_requests().await {
        Ok(entries) => Some(LoadOutcome::Loaded(entries)),
        Err(error) => {
            if error.status_code() == Some(http::StatusCode::UNAUTHORIZED) {
                Some(LoadOutcome::TokenInvalid)
            } else {
                tracing::warn!(error = %error, "Failed to load open Pull requests");
                Some(LoadOutcome::Failed(load_failure(&error)))
            }
        }
    }
}

fn spawn_load(generation: u64, auth: GithubAuth, hub: Hub, wifi: Arc<WifiSession>) -> Job {
    Job::spawn(move |cancel| async move {
        let Some(Some(outcome)) = select_cancel(&cancel, load_pull_requests(&auth, &wifi)).await
        else {
            return;
        };
        let message = match outcome {
            LoadOutcome::Loaded(entries) => ListMessage::Load(LoadResultMessage {
                generation,
                outcome: LoadOutcome::Loaded(entries),
            }),
            LoadOutcome::Failed(failure) => ListMessage::Load(LoadResultMessage {
                generation,
                outcome: LoadOutcome::Failed(failure),
            }),
            LoadOutcome::TokenInvalid => ListMessage::TokenInvalid { generation },
        };
        hub.send(Event::PullRequestList(PullRequestListEvent(message)).into())
            .ok();
    })
}

fn send_status(hub: &Hub, generation: u64, number: u32, head_sha: String, update: StatusUpdate) {
    let message = ListMessage::Status(StatusResultMessage {
        generation,
        number,
        head_sha,
        update,
    });
    hub.send(Event::PullRequestList(PullRequestListEvent(message)).into())
        .ok();
}

async fn resolve_statuses(
    client: &Arc<GithubClient>,
    requests: Vec<(u32, String)>,
    cancel: &CancellationToken,
    mut on_result: impl FnMut(u32, String, Result<BuildStatus, ApiCallError>),
) -> bool {
    let mut tasks = JoinSet::new();
    for (number, head_sha) in requests {
        let client = Arc::clone(client);
        let request_sha = head_sha.clone();
        tasks.spawn(async move {
            let result = client.pull_request_build_status(number, &request_sha).await;
            (number, head_sha, result)
        });
    }
    loop {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                tasks.abort_all();
                return false;
            }
            joined = tasks.join_next() => match joined {
                Some(Ok((number, head_sha, result))) => on_result(number, head_sha, result),
                Some(Err(error)) => {
                    tracing::warn!(error = %error, "Pull request status task failed");
                }
                None => return true,
            }
        }
    }
}

fn spawn_status_batch(
    generation: u64,
    requests: Vec<(u32, String)>,
    auth: GithubAuth,
    hub: Hub,
    wifi: Arc<WifiSession>,
) -> Job {
    Job::spawn(move |cancel| async move {
        let acquired = select_cancel(&cancel, async {
            let client = match auth.client() {
                Ok(client) => client,
                Err(error) => {
                    tracing::warn!(
                        error = %error,
                        "Failed to build GitHub client for Pull request statuses"
                    );
                    return None;
                }
            };
            match wifi.acquire(WIFI_LEASE).await {
                Ok(lease) => Some((Arc::new(client), lease)),
                Err(error) => {
                    tracing::warn!(
                        error = %error,
                        "Failed to acquire WiFi lease for Pull request statuses"
                    );
                    None
                }
            }
        })
        .await;
        let Some(acquired) = acquired else {
            return;
        };
        let Some((client, _lease)) = acquired else {
            for (number, head_sha) in requests {
                send_status(
                    &hub,
                    generation,
                    number,
                    head_sha,
                    StatusUpdate::Unavailable,
                );
            }
            return;
        };
        resolve_statuses(&client, requests, &cancel, |number, head_sha, result| {
            let update = match result {
                Ok(status) => Some(StatusUpdate::Known(status)),
                Err(error) if error.status_code() == Some(http::StatusCode::UNAUTHORIZED) => {
                    send_token_invalid(&hub, generation);
                    None
                }
                Err(error) => {
                    tracing::warn!(
                        error = %error,
                        number,
                        "Failed to load Pull request Build status"
                    );
                    Some(StatusUpdate::Unavailable)
                }
            };
            if let Some(update) = update {
                send_status(&hub, generation, number, head_sha, update);
            }
        })
        .await;
    })
}

fn spawn_timer(args: TimerJob) -> Job {
    Job::spawn(move |cancel| async move {
        let _clear_guard = ClearGuard(Arc::clone(&args.guard));
        match select_cancel(
            &cancel,
            args.inhibitor
                .acquire(Kind::SoftSuspend, SoftSuspendName::PullRequestStatuses),
        )
        .await
        {
            None => return,
            Some(Ok(guard)) => {
                *args.guard.lock().unwrap_or_else(|e| e.into_inner()) = Some(guard);
            }
            Some(Err(error)) => {
                tracing::warn!(
                    error = %error,
                    "Failed to acquire Soft suspend lease for Pull request status checks"
                );
            }
        }
        let client = match args.auth.client() {
            Ok(client) => Arc::new(client),
            Err(error) => {
                tracing::warn!(
                    error = %error,
                    "Failed to build GitHub client for automatic Pull request checks"
                );
                return;
            }
        };
        let mut immediate = args.immediate;
        loop {
            if !immediate
                && select_cancel(&cancel, tokio::time::sleep(args.check_interval))
                    .await
                    .is_none()
            {
                return;
            }
            immediate = false;
            let requests = args
                .building
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .clone();
            if requests.is_empty() {
                continue;
            }
            let lease = match select_cancel(&cancel, args.wifi.acquire(WIFI_LEASE)).await {
                None => return,
                Some(Ok(lease)) => lease,
                Some(Err(error)) => {
                    tracing::warn!(
                        error = %error,
                        "Failed to acquire WiFi lease for automatic Pull request check"
                    );
                    continue;
                }
            };
            let generation = args.generation.load(Ordering::SeqCst);
            let completed = resolve_statuses(
                &client,
                requests,
                &cancel,
                |number, head_sha, result| match result {
                    Ok(status) => send_status(
                        &args.hub,
                        generation,
                        number,
                        head_sha,
                        StatusUpdate::Known(status),
                    ),
                    Err(error) if error.status_code() == Some(http::StatusCode::UNAUTHORIZED) => {
                        send_token_invalid(&args.hub, generation);
                    }
                    Err(error) => {
                        tracing::warn!(
                            error = %error,
                            number,
                            "Failed to check Pull request Build status"
                        );
                    }
                },
            )
            .await;
            drop(lease);
            if !completed {
                return;
            }
        }
    })
}

fn spawn_dots(
    epoch: u64,
    hub: Hub,
    generation: Arc<AtomicU64>,
    pending: Arc<AtomicBool>,
    interval: Duration,
) -> Job {
    Job::spawn(move |cancel| async move {
        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => return,
                _ = tokio::time::sleep(interval) => {}
            }
            if pending
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                continue;
            }
            let message = ListMessage::DotsTick {
                generation: generation.load(Ordering::SeqCst),
                epoch,
            };
            if hub
                .send(Event::PullRequestList(PullRequestListEvent(message)).into())
                .is_err()
            {
                pending.store(false, Ordering::Release);
                return;
            }
        }
    })
}

fn gesture_position(gesture: &GestureEvent) -> Option<Point> {
    match gesture {
        GestureEvent::Tap(point) | GestureEvent::Cross(point) | GestureEvent::Diamond(point) => {
            Some(*point)
        }
        GestureEvent::MultiTap(points) => Some(points[0]),
        GestureEvent::Swipe { start, .. }
        | GestureEvent::SlantedSwipe { start, .. }
        | GestureEvent::Arrow { start, .. }
        | GestureEvent::Corner { start, .. } => Some(*start),
        GestureEvent::MultiSwipe { starts, .. }
        | GestureEvent::MultiArrow { starts, .. }
        | GestureEvent::MultiCorner { starts, .. } => Some(starts[0]),
        GestureEvent::Pinch { center, .. }
        | GestureEvent::Spread { center, .. }
        | GestureEvent::Rotate { center, .. } => Some(*center),
        GestureEvent::HoldFingerShort(point, _) | GestureEvent::HoldFingerLong(point, _) => {
            Some(*point)
        }
        GestureEvent::HoldButtonShort(_) | GestureEvent::HoldButtonLong(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, VecDeque};
    use std::sync::atomic::AtomicUsize;

    use super::*;
    use crate::context::test_helpers::create_test_context;
    use crate::device::soft_suspend::SoftSuspendBackend as _;
    use crate::github::builds::kobo_job_name;
    use crate::github::test_support::{MockGithub, MockResponse};
    use crate::input::FingerStatus;
    use crate::settings::WifiMode;
    use crate::view::component::{AnyComponent, Button};
    use crate::view::{HubReceiver, hub_channel};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum FakeBuild {
        Building,
        Ready,
        Waiting,
        Error,
        Unauthorized,
    }

    type BuildMap = Arc<Mutex<HashMap<u32, FakeBuild>>>;

    fn builds(list: &[(u32, FakeBuild)]) -> BuildMap {
        Arc::new(Mutex::new(list.iter().copied().collect()))
    }

    fn fail_build(map: &BuildMap, update: &[(u32, FakeBuild)]) {
        let mut locked = map.lock().unwrap_or_else(|e| e.into_inner());
        for (number, build) in update {
            locked.insert(*number, *build);
        }
    }

    fn pr_json(number: u32) -> String {
        format!(
            r#"{{"number":{number},"title":"Title {number}","user":{{"login":"author"}},"draft":false,"head":{{"sha":"sha{number}","repo":{{"full_name":"ogkevin/cadmus"}}}},"base":{{"repo":{{"full_name":"ogkevin/cadmus"}}}},"updated_at":"2026-01-01T00:00:00Z","body":null,"html_url":"https://github.com/ogkevin/cadmus/pull/{number}","state":"open","merged_at":null}}"#
        )
    }

    fn pull_request(number: u32) -> PullRequest {
        serde_json::from_str(&pr_json(number)).expect("pull request json")
    }

    fn pr_list_json(numbers: &[u32]) -> String {
        let entries = numbers
            .iter()
            .map(|number| pr_json(*number))
            .collect::<Vec<_>>()
            .join(",");
        format!("[{entries}]")
    }

    fn sha_number(target: &str) -> Option<u32> {
        let rest = target.split("head_sha=sha").nth(1)?;
        rest.split('&').next()?.parse().ok()
    }

    fn run_number(target: &str) -> Option<u32> {
        let rest = target.split("/actions/runs/").nth(1)?;
        rest.split('/').next()?.parse().ok()
    }

    #[cfg(feature = "test")]
    fn artifact_name(number: u32) -> String {
        format!("cadmus-kobo-xz-test-pr{number}-dead")
    }

    #[cfg(not(feature = "test"))]
    fn artifact_name(number: u32) -> String {
        format!("cadmus-kobo-xz-pr{number}-dead")
    }

    fn run_json(number: u32, build: FakeBuild) -> String {
        let (status, conclusion) = match build {
            FakeBuild::Building => ("in_progress", "null"),
            FakeBuild::Ready => ("completed", r#""success""#),
            FakeBuild::Waiting | FakeBuild::Error | FakeBuild::Unauthorized => ("queued", "null"),
        };
        format!(
            r#"{{"name":"Cargo","id":{number},"status":"{status}","conclusion":{conclusion},"head_sha":"sha{number}","updated_at":"2026-01-01T00:10:00Z","head_commit":{{"message":"fix: a thing"}}}}"#
        )
    }

    fn job_json(job_name: &str, build: FakeBuild) -> String {
        let (status, conclusion, completed, steps) = match build {
            FakeBuild::Building => (
                "in_progress",
                "null",
                "null",
                r#"[{"status":"completed"},{"status":"in_progress"}]"#,
            ),
            FakeBuild::Ready => (
                "completed",
                r#""success""#,
                r#""2026-01-01T00:09:00Z""#,
                r#"[{"status":"completed"}]"#,
            ),
            FakeBuild::Waiting | FakeBuild::Error | FakeBuild::Unauthorized => {
                ("queued", "null", "null", "[]")
            }
        };
        format!(
            r#"{{"name":"{job_name}","status":"{status}","conclusion":{conclusion},"started_at":"2026-01-01T00:01:00Z","completed_at":{completed},"steps":{steps}}}"#
        )
    }

    async fn mock_github(
        numbers: Arc<Mutex<Vec<u32>>>,
        builds: BuildMap,
        list_failures: Arc<AtomicUsize>,
    ) -> MockGithub {
        let job_name = kobo_job_name().to_owned();
        MockGithub::start(move |target| {
            if target.contains("/pulls?") {
                if list_failures
                    .try_update(Ordering::SeqCst, Ordering::SeqCst, |left| left.checked_sub(1))
                    .is_ok()
                {
                    return MockResponse {
                        status: 403,
                        body: r#"{"message":"forbidden"}"#.to_owned(),
                        headers: Vec::new(),
                    };
                }
                let listed = numbers.lock().unwrap_or_else(|e| e.into_inner()).clone();
                return MockResponse::json(pr_list_json(&listed));
            }
            if target.contains("/jobs?") {
                let number = run_number(target).unwrap_or(0);
                let build = build_for(&builds, number);
                return MockResponse::json(format!(
                    r#"{{"jobs":[{}]}}"#,
                    job_json(&job_name, build)
                ));
            }
            if target.contains("/artifacts?") {
                let number = run_number(target).unwrap_or(0);
                return MockResponse::json(format!(
                    r#"{{"artifacts":[{{"name":"{}","id":9,"size_in_bytes":100,"expired":false}}]}}"#,
                    artifact_name(number)
                ));
            }
            if target.contains("/actions/runs?") {
                let number = sha_number(target).unwrap_or(0);
                return match build_for(&builds, number) {
                    FakeBuild::Error => MockResponse {
                        status: 404,
                        body: r#"{"message":"Not Found"}"#.to_owned(),
                        headers: Vec::new(),
                    },
                    FakeBuild::Unauthorized => MockResponse {
                        status: 401,
                        body: r#"{"message":"Bad credentials"}"#.to_owned(),
                        headers: Vec::new(),
                    },
                    FakeBuild::Waiting => MockResponse::json(r#"{"workflow_runs":[]}"#),
                    build => MockResponse::json(format!(
                        r#"{{"workflow_runs":[{}]}}"#,
                        run_json(number, build)
                    )),
                };
            }
            MockResponse::not_found()
        })
        .await
    }

    fn build_for(builds: &BuildMap, number: u32) -> FakeBuild {
        builds
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&number)
            .copied()
            .unwrap_or(FakeBuild::Waiting)
    }

    fn view_rect() -> Rectangle {
        Rectangle::new(Point::new(0, 0), Point::new(600, 800))
    }

    async fn online_context() -> AppContext {
        let mut context = create_test_context().await;
        context.release_startup_lease();
        context.wifi_session.set_mode(WifiMode::AlwaysOn).await;
        context.wifi_session.notify_online();
        context
    }

    async fn recv_event(rx: &mut HubReceiver) -> Event {
        tokio::time::timeout(Duration::from_secs(5), rx.recv())
            .await
            .expect("timed out waiting for a hub event")
            .expect("hub event")
            .into_parts()
            .0
    }

    async fn wait_until(mut condition: impl FnMut() -> bool) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !condition() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("condition not reached before timeout");
    }

    fn long_intervals() -> Intervals {
        Intervals {
            check: Duration::from_secs(3600),
            dots: Duration::from_secs(3600),
        }
    }

    fn fast_check_intervals() -> Intervals {
        Intervals {
            check: Duration::from_millis(200),
            dots: Duration::from_secs(3600),
        }
    }

    fn fast_dots_intervals() -> Intervals {
        Intervals {
            check: Duration::from_secs(3600),
            dots: Duration::from_millis(20),
        }
    }

    async fn send_event(
        view: &mut PullRequestsView,
        event: Event,
        hub: &Hub,
        bus: &mut Bus,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) -> bool {
        crate::view::handle_event(view, &event, hub, bus, rq, context).await
    }

    async fn pump_until(
        view: &mut PullRequestsView,
        rx: &mut HubReceiver,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
        mut done: impl FnMut(&PullRequestsView) -> bool,
    ) {
        while !done(view) {
            let event = recv_event(rx).await;
            if matches!(
                &event,
                Event::PullRequestList(PullRequestListEvent(ListMessage::DotsTick { .. }))
            ) {
                continue;
            }
            let mut bus = VecDeque::new();
            send_event(view, event, hub, &mut bus, rq, context).await;
        }
    }

    fn listed(view: &PullRequestsView) -> bool {
        matches!(&view.state, State::Listed(_))
    }

    fn failed_with(view: &PullRequestsView, code: u16) -> bool {
        matches!(&view.state, State::Failed(Failure::Rejected(actual)) if *actual == code)
    }

    async fn pump_visible_settled(
        view: &mut PullRequestsView,
        rx: &mut HubReceiver,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
    ) {
        pump_until(view, rx, hub, rq, context, |view| {
            let State::Listed(listed) = &view.state else {
                return false;
            };
            view.adapter.component().visible_rows().all(|index| {
                listed
                    .entries
                    .get(index)
                    .is_some_and(|entry| !matches!(entry.status, EntryStatus::Checking))
            })
        })
        .await;
    }

    async fn pump_status_count(
        view: &mut PullRequestsView,
        rx: &mut HubReceiver,
        hub: &Hub,
        rq: &mut RenderQueue,
        context: &mut AppContext,
        count: usize,
    ) {
        let mut seen = 0;
        while seen < count {
            let event = recv_event(rx).await;
            if let Event::PullRequestList(PullRequestListEvent(ListMessage::Status(_))) = &event {
                seen += 1;
            }
            if matches!(
                &event,
                Event::PullRequestList(PullRequestListEvent(ListMessage::DotsTick { .. }))
            ) {
                continue;
            }
            let mut bus = VecDeque::new();
            send_event(view, event, hub, &mut bus, rq, context).await;
        }
    }

    async fn open_view_with(
        context: &mut AppContext,
        numbers: Arc<Mutex<Vec<u32>>>,
        builds: BuildMap,
        intervals: Intervals,
    ) -> (PullRequestsView, MockGithub, Hub, HubReceiver) {
        let server = mock_github(numbers, builds, Arc::new(AtomicUsize::new(0))).await;
        let (hub, mut rx) = hub_channel();
        let mut rq = RenderQueue::new();
        let mut view = PullRequestsView::new_for_test(
            view_rect(),
            SecretString::from("test-token"),
            &hub,
            context,
            Some(server.base_uri()),
            intervals,
        );
        pump_until(&mut view, &mut rx, &hub, &mut rq, context, |view| {
            matches!(&view.state, State::Listed(_))
        })
        .await;
        (view, server, hub, rx)
    }

    async fn open_view(
        context: &mut AppContext,
        numbers: Arc<Mutex<Vec<u32>>>,
        builds: BuildMap,
    ) -> (PullRequestsView, MockGithub, Hub, HubReceiver) {
        open_view_with(context, numbers, builds, long_intervals()).await
    }

    fn lease_held(context: &AppContext) -> bool {
        context
            .inhibitor
            .holders()
            .iter()
            .any(|name| name.as_str() == SoftSuspendName::PullRequestStatuses.as_str())
    }

    fn assert_no_sleep_or_full(context: &AppContext) {
        assert!(!context.inhibitor.full_active());
        assert!(!context.inhibitor.sleep_active());
    }

    async fn wait_for_timer_lease(view: &PullRequestsView, context: &AppContext) {
        wait_until(|| view.timer.is_some() && lease_held(context)).await;
    }

    async fn wait_for_timer_slot(view: &PullRequestsView) {
        wait_until(|| {
            view.timer
                .as_ref()
                .is_some_and(|(_, slot)| slot.lock().unwrap_or_else(|e| e.into_inner()).is_some())
        })
        .await;
    }

    fn status_event(generation: u64, number: u32, head_sha: &str, update: StatusUpdate) -> Event {
        Event::PullRequestList(PullRequestListEvent(ListMessage::Status(
            StatusResultMessage {
                generation,
                number,
                head_sha: head_sha.to_owned(),
                update,
            },
        )))
    }

    fn load_event(generation: u64, numbers: &[u32]) -> Event {
        Event::PullRequestList(PullRequestListEvent(ListMessage::Load(LoadResultMessage {
            generation,
            outcome: LoadOutcome::Loaded(numbers.iter().map(|n| pull_request(*n)).collect()),
        })))
    }

    fn button_event(code: ButtonCode) -> Event {
        Event::Device(DeviceEvent::Button {
            time: 0.0,
            code,
            status: crate::input::ButtonStatus::Pressed,
        })
    }

    fn request_count(server: &MockGithub, sha: &str) -> usize {
        server
            .requests()
            .iter()
            .filter(|target| target.contains(&format!("head_sha={sha}")))
            .count()
    }

    fn center(rect: &Rectangle) -> Point {
        Point::new((rect.min.x + rect.max.x) / 2, (rect.min.y + rect.max.y) / 2)
    }

    fn finger_event(status: FingerStatus, position: Point) -> Event {
        Event::Device(DeviceEvent::Finger {
            id: 1,
            time: 0.0,
            status,
            position,
        })
    }

    fn any_captured(node: &dyn AnyComponent) -> bool {
        if node.is_hidden() {
            return false;
        }
        let mut captured = node.captures_pointer();
        node.for_each_child_ref(&mut |child| captured |= any_captured(child));
        captured
    }

    fn button_rects(node: &dyn AnyComponent, out: &mut Vec<Rectangle>) {
        if node.is_hidden() {
            return;
        }
        if node.kind() == std::any::type_name::<Button>() {
            out.push(*node.rect());
        }
        node.for_each_child_ref(&mut |child| button_rects(child, out));
    }

    fn token_invalid_event(generation: u64) -> Event {
        Event::PullRequestList(PullRequestListEvent(ListMessage::TokenInvalid {
            generation,
        }))
    }

    fn sign_in_rejected(event: &Event) -> bool {
        matches!(
            event,
            Event::PullRequestList(PullRequestListEvent(ListMessage::SignInRejected))
        )
    }

    #[tokio::test]
    async fn an_older_generation_answer_is_dropped() {
        let mut context = create_test_context().await;
        let (hub, _rx) = hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();
        let mut view = PullRequestsView::new_for_test(
            view_rect(),
            SecretString::from("test-token"),
            &hub,
            &mut context,
            None,
            long_intervals(),
        );
        let generation = view.current_generation();
        let mut tmp_bus = VecDeque::new();
        assert!(
            send_event(
                &mut view,
                load_event(generation, &[1]),
                &hub,
                &mut tmp_bus,
                &mut rq,
                &mut context,
            )
            .await
        );
        assert!(listed(&view));

        view.handle_output(ScreenOutput::Refresh, &hub, &mut bus, &mut rq, &mut context);
        view.handle_output(ScreenOutput::Refresh, &hub, &mut bus, &mut rq, &mut context);
        let latest = view.current_generation();
        assert!(latest >= generation + 2);

        let mut tmp_bus = VecDeque::new();
        send_event(
            &mut view,
            load_event(latest - 1, &[9]),
            &hub,
            &mut tmp_bus,
            &mut rq,
            &mut context,
        )
        .await;
        let State::Listed(listed) = &view.state else {
            panic!("state must still be listed");
        };
        assert_eq!(listed.entries.len(), 1);
        assert_eq!(listed.entries[0].pull_request.number, 1);

        send_event(
            &mut view,
            load_event(latest, &[2]),
            &hub,
            &mut tmp_bus,
            &mut rq,
            &mut context,
        )
        .await;
        let State::Listed(listed) = &view.state else {
            panic!("the latest load must be listed");
        };
        assert_eq!(listed.entries.len(), 1);
        assert_eq!(listed.entries[0].pull_request.number, 2);
    }

    #[tokio::test]
    async fn answers_for_a_replaced_list_are_dropped() {
        let mut context = create_test_context().await;
        let (hub, _rx) = hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();
        let open = |context: &mut AppContext| {
            PullRequestsView::new_for_test(
                view_rect(),
                SecretString::from("test-token"),
                &hub,
                context,
                None,
                long_intervals(),
            )
        };
        let replaced = open(&mut context).current_generation();
        let mut view = open(&mut context);

        for event in [token_invalid_event(replaced), load_event(replaced, &[1])] {
            send_event(&mut view, event, &hub, &mut bus, &mut rq, &mut context).await;
        }

        assert!(!bus.iter().any(sign_in_rejected));
        assert!(!view.finished);
        assert!(matches!(view.state, State::Loading));
    }

    #[tokio::test]
    async fn back_while_loading_drops_a_late_answer() {
        let mut context = create_test_context().await;
        let (hub, _rx) = hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();
        let mut view = PullRequestsView::new_for_test(
            view_rect(),
            SecretString::from("test-token"),
            &hub,
            &mut context,
            None,
            long_intervals(),
        );
        let generation = view.current_generation();
        view.handle_output(ScreenOutput::Back, &hub, &mut bus, &mut rq, &mut context);
        assert!(bus.iter().any(|event| matches!(
            event,
            Event::PullRequestList(PullRequestListEvent(ListMessage::Back))
        )));
        assert!(view.load_job.is_none());

        let mut tmp_bus = VecDeque::new();
        assert!(
            send_event(
                &mut view,
                load_event(generation, &[1]),
                &hub,
                &mut tmp_bus,
                &mut rq,
                &mut context,
            )
            .await
        );
        assert!(matches!(&view.state, State::Loading));
        assert!(tmp_bus.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_page_requests_its_rows_once_and_a_failure_stays_on_its_row() {
        let mut context = online_context().await;
        let numbers = Arc::new(Mutex::new((1..=30).collect::<Vec<_>>()));
        let mut fake_builds = (1..=30)
            .map(|number| (number, FakeBuild::Waiting))
            .collect::<Vec<_>>();
        fake_builds[1] = (2, FakeBuild::Error);
        let build_map = builds(&fake_builds);
        let (mut view, server, hub, mut rx) =
            open_view(&mut context, numbers, Arc::clone(&build_map)).await;
        let mut rq = RenderQueue::new();
        pump_visible_settled(&mut view, &mut rx, &hub, &mut rq, &mut context).await;

        let first_page = view.adapter.component().visible_rows();
        assert!(
            first_page.end < 30,
            "the test needs clearly more rows than fit, got {first_page:?}"
        );
        let State::Listed(listed) = &view.state else {
            panic!("the list must be shown");
        };
        assert_eq!(
            listed.entries[0].status,
            EntryStatus::Known(BuildStatus::None(
                crate::github::builds::NoBuildReason::Waiting
            ))
        );
        assert_eq!(listed.entries[1].status, EntryStatus::Unavailable);
        for number in first_page.start + 1..=first_page.end {
            assert_eq!(
                request_count(&server, &format!("sha{number}")),
                1,
                "row {number} must be requested once on its first view"
            );
        }
        for number in first_page.end + 1..=30 {
            assert_eq!(
                request_count(&server, &format!("sha{number}")),
                0,
                "rows on another page are not requested yet"
            );
        }

        let mut bus = VecDeque::new();
        assert!(
            send_event(
                &mut view,
                button_event(ButtonCode::Forward),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await
        );
        assert_eq!(view.adapter.component().page(), 1);
        pump_visible_settled(&mut view, &mut rx, &hub, &mut rq, &mut context).await;
        let second_page = view.adapter.component().visible_rows();
        assert!(
            !second_page.is_empty() && second_page.end < 30,
            "the second page must be partial, got {second_page:?}"
        );
        for number in first_page.start + 1..=first_page.end {
            assert_eq!(
                request_count(&server, &format!("sha{number}")),
                1,
                "page one rows are requested exactly once"
            );
        }
        for number in second_page.start + 1..=second_page.end {
            assert_eq!(
                request_count(&server, &format!("sha{number}")),
                1,
                "row {number} must be requested once when its page is first shown"
            );
        }
        assert_eq!(
            request_count(&server, "sha30"),
            0,
            "rows on later pages are not requested yet"
        );

        assert!(
            send_event(
                &mut view,
                button_event(ButtonCode::Backward),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await
        );
        assert_eq!(view.adapter.component().page(), 0);
        for number in first_page.start + 1..=first_page.end {
            assert_eq!(
                request_count(&server, &format!("sha{number}")),
                1,
                "returning to a known page must not request its rows again"
            );
        }
        for number in second_page.start + 1..=second_page.end {
            assert_eq!(
                request_count(&server, &format!("sha{number}")),
                1,
                "page two rows stay requested exactly once"
            );
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn automatic_checks_poll_only_buildings_and_release_the_lease() {
        let mut context = online_context().await;
        let numbers = Arc::new(Mutex::new(vec![1, 2, 3, 4, 5, 6]));
        let build_map = builds(&[
            (1, FakeBuild::Waiting),
            (2, FakeBuild::Waiting),
            (3, FakeBuild::Waiting),
            (4, FakeBuild::Waiting),
            (5, FakeBuild::Waiting),
            (6, FakeBuild::Waiting),
        ]);
        let (mut view, server, hub, mut rx) = open_view_with(
            &mut context,
            numbers,
            Arc::clone(&build_map),
            fast_check_intervals(),
        )
        .await;
        let mut rq = RenderQueue::new();
        let mut bus = VecDeque::new();
        pump_visible_settled(&mut view, &mut rx, &hub, &mut rq, &mut context).await;
        assert!(
            view.timer.is_none(),
            "nothing is building, so no automatic checks run"
        );

        fail_build(
            &build_map,
            &[(1, FakeBuild::Building), (4, FakeBuild::Building)],
        );
        let generation = view.current_generation();
        let building = |run_id: u32| {
            StatusUpdate::Known(BuildStatus::Building {
                run_id: run_id as u64,
                steps_done: 1,
                steps_total: 2,
                started: None,
            })
        };
        send_event(
            &mut view,
            status_event(generation, 4, "sha4", building(4)),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        send_event(
            &mut view,
            status_event(generation, 1, "sha1", building(1)),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        wait_for_timer_lease(&view, &context).await;
        assert_no_sleep_or_full(&context);

        pump_status_count(&mut view, &mut rx, &hub, &mut rq, &mut context, 2).await;
        let first_check_end = server.requests().len();
        pump_status_count(&mut view, &mut rx, &hub, &mut rq, &mut context, 2).await;
        let requests = server.requests();
        let runs = requests[first_check_end..]
            .iter()
            .filter(|target| target.contains("/actions/runs?"))
            .collect::<Vec<_>>();
        assert_eq!(runs.len(), 2, "only the two building entries are checked");
        assert!(runs.iter().any(|target| target.contains("head_sha=sha1")));
        assert!(runs.iter().any(|target| target.contains("head_sha=sha4")));
        assert!(
            lease_held(&context),
            "the lease stays held between automatic checks"
        );
        assert_no_sleep_or_full(&context);

        fail_build(&build_map, &[(1, FakeBuild::Ready), (4, FakeBuild::Ready)]);
        pump_status_count(&mut view, &mut rx, &hub, &mut rq, &mut context, 2).await;
        assert!(view.timer.is_none());
        assert!(
            !lease_held(&context),
            "the lease is released once no loaded entry is building"
        );
        assert_no_sleep_or_full(&context);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn suspend_releases_everything_and_wake_up_checks_immediately() {
        let mut context = online_context().await;
        let numbers = Arc::new(Mutex::new(vec![1, 2]));
        let build_map = builds(&[(1, FakeBuild::Building), (2, FakeBuild::Ready)]);
        let (mut view, server, hub, mut rx) =
            open_view(&mut context, numbers, Arc::clone(&build_map)).await;
        let mut rq = RenderQueue::new();
        let mut bus = VecDeque::new();
        pump_visible_settled(&mut view, &mut rx, &hub, &mut rq, &mut context).await;
        wait_for_timer_lease(&view, &context).await;
        assert_no_sleep_or_full(&context);

        let before = server.requests().len();
        let generation = view.current_generation();
        assert!(
            !send_event(
                &mut view,
                Event::WakeUp,
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await
        );
        assert_eq!(view.current_generation(), generation);
        assert!(view.timer.is_some());
        assert!(lease_held(&context));
        assert_eq!(
            server.requests().len(),
            before,
            "WakeUp without Suspend must change nothing"
        );

        assert!(
            !send_event(
                &mut view,
                Event::Suspend,
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await
        );
        assert!(!lease_held(&context));
        assert!(view.timer.is_none());
        assert!(view.load_job.is_none());
        assert!(view.status_jobs.is_empty());
        assert!(view.dots_job.is_none());
        assert_no_sleep_or_full(&context);

        let before = server.requests().len();
        view.wake_up_with_cycle(&hub, true);
        assert!(
            view.suspended,
            "a stale WakeUp inside a new cycle must stay suspended"
        );
        assert!(view.timer.is_none());
        assert!(!lease_held(&context));
        assert!(view.load_job.is_none());
        assert!(view.status_jobs.is_empty());
        assert!(view.dots_job.is_none());
        assert_eq!(
            server.requests().len(),
            before,
            "a stale WakeUp must not restart jobs"
        );

        assert!(
            !send_event(
                &mut view,
                Event::WakeUp,
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await
        );
        pump_status_count(&mut view, &mut rx, &hub, &mut rq, &mut context, 1).await;
        let requests = server.requests();
        let new_requests = requests[before..]
            .iter()
            .filter(|target| target.contains("/actions/runs?"))
            .collect::<Vec<_>>();
        assert!(
            new_requests
                .iter()
                .any(|target| target.contains("head_sha=sha1")),
            "WakeUp must check building entries immediately"
        );
        assert!(
            !new_requests
                .iter()
                .any(|target| target.contains("head_sha=sha2")),
            "WakeUp must check only building entries"
        );
        wait_for_timer_lease(&view, &context).await;
        assert_no_sleep_or_full(&context);

        drop(view);
        assert!(
            !lease_held(&context),
            "dropping the view releases the Soft suspend lease"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn back_releases_the_timer_lease() {
        let mut context = online_context().await;
        let numbers = Arc::new(Mutex::new(vec![1, 2]));
        let build_map = builds(&[(1, FakeBuild::Building), (2, FakeBuild::Ready)]);
        let (mut view, _server, hub, mut rx) = open_view(&mut context, numbers, build_map).await;
        let mut rq = RenderQueue::new();
        pump_visible_settled(&mut view, &mut rx, &hub, &mut rq, &mut context).await;
        wait_for_timer_lease(&view, &context).await;

        let mut bus = VecDeque::new();
        view.handle_output(ScreenOutput::Back, &hub, &mut bus, &mut rq, &mut context);
        assert!(bus.iter().any(|event| matches!(
            event,
            Event::PullRequestList(PullRequestListEvent(ListMessage::Back))
        )));
        assert!(view.timer.is_none());
        assert!(!lease_held(&context));
        assert_no_sleep_or_full(&context);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn install_after_a_reload_uses_the_confirmed_build_and_releases_the_lease() {
        let mut context = online_context().await;
        let numbers = Arc::new(Mutex::new(vec![1, 2]));
        let build_map = builds(&[(1, FakeBuild::Building), (2, FakeBuild::Ready)]);
        let (mut view, _server, hub, mut rx) =
            open_view(&mut context, Arc::clone(&numbers), Arc::clone(&build_map)).await;
        let mut rq = RenderQueue::new();
        let mut bus = VecDeque::new();
        pump_visible_settled(&mut view, &mut rx, &hub, &mut rq, &mut context).await;
        wait_for_timer_lease(&view, &context).await;

        view.handle_output(
            ScreenOutput::Choose(1),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        );
        let State::Listed(listed) = &view.state else {
            panic!("the list must stay shown");
        };
        let confirmed = listed
            .confirming
            .clone()
            .expect("the ready row opens a box");
        assert_eq!(confirmed.number, 2);
        assert_eq!(confirmed.run_id, 2);
        assert_eq!(confirmed.head_sha, "sha2");
        assert!(lease_held(&context));

        *numbers.lock().unwrap_or_else(|e| e.into_inner()) = vec![3, 4];
        fail_build(
            &build_map,
            &[(3, FakeBuild::Building), (4, FakeBuild::Waiting)],
        );
        view.handle_output(ScreenOutput::Refresh, &hub, &mut bus, &mut rq, &mut context);
        pump_until(&mut view, &mut rx, &hub, &mut rq, &mut context, |view| {
            let State::Listed(listed) = &view.state else {
                return false;
            };
            listed
                .entries
                .first()
                .is_some_and(|entry| entry.pull_request.number == 3)
        })
        .await;
        pump_visible_settled(&mut view, &mut rx, &hub, &mut rq, &mut context).await;
        wait_for_timer_lease(&view, &context).await;
        let State::Listed(listed) = &view.state else {
            panic!("the reloaded list must be shown");
        };
        assert_eq!(
            listed.confirming.as_ref().map(|confirmed| confirmed.number),
            Some(2),
            "the open box is a copy and survives a reload"
        );
        assert!(lease_held(&context));

        view.handle_output(ScreenOutput::Install, &hub, &mut bus, &mut rq, &mut context);
        assert!(bus.iter().any(|event| matches!(
            event,
            Event::PullRequestList(PullRequestListEvent(ListMessage::Install(
                OtaDownloadKind::PullRequestBuild {
                    number: 2,
                    run_id: 2,
                    head_sha,
                }
            ))) if head_sha == "sha2"
        )));
        assert!(view.timer.is_none());
        assert!(!lease_held(&context));
        assert_no_sleep_or_full(&context);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn retry_after_a_failure_loads_the_list_again() {
        let mut context = online_context().await;
        let numbers = Arc::new(Mutex::new(vec![1, 2]));
        let build_map = builds(&[(1, FakeBuild::Waiting), (2, FakeBuild::Waiting)]);
        let server = mock_github(
            numbers,
            Arc::clone(&build_map),
            Arc::new(AtomicUsize::new(1)),
        )
        .await;
        let (hub, mut rx) = hub_channel();
        let mut rq = RenderQueue::new();
        let mut view = PullRequestsView::new_for_test(
            view_rect(),
            SecretString::from("test-token"),
            &hub,
            &mut context,
            Some(server.base_uri()),
            long_intervals(),
        );
        let mut bus = VecDeque::new();
        pump_until(&mut view, &mut rx, &hub, &mut rq, &mut context, |view| {
            failed_with(view, 403)
        })
        .await;
        assert_eq!(
            server
                .requests()
                .iter()
                .filter(|target| target.contains("/pulls?"))
                .count(),
            1
        );

        view.handle_output(ScreenOutput::Retry, &hub, &mut bus, &mut rq, &mut context);
        assert!(matches!(&view.state, State::Loading));
        pump_until(&mut view, &mut rx, &hub, &mut rq, &mut context, listed).await;
        assert_eq!(
            server
                .requests()
                .iter()
                .filter(|target| target.contains("/pulls?"))
                .count(),
            2
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn status_changes_queue_only_the_changed_visible_row() {
        let mut context = online_context().await;
        let numbers = Arc::new(Mutex::new((1..=30).collect::<Vec<_>>()));
        let fake_builds = (1..=30)
            .map(|number| (number, FakeBuild::Waiting))
            .collect::<Vec<_>>();
        let build_map = builds(&fake_builds);
        let (mut view, _server, hub, mut rx) = open_view(&mut context, numbers, build_map).await;
        let mut rq = RenderQueue::new();
        pump_visible_settled(&mut view, &mut rx, &hub, &mut rq, &mut context).await;
        let generation = view.current_generation();
        assert!(
            view.adapter.component().visible_rows().end < 30,
            "the test needs clearly more rows than fit"
        );

        let mut bus = VecDeque::new();
        rq = RenderQueue::new();
        send_event(
            &mut view,
            status_event(
                generation,
                30,
                "sha30",
                StatusUpdate::Known(BuildStatus::Failed { finished: None }),
            ),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        assert_eq!(rq.len(), 0);
        let State::Listed(listed) = &view.state else {
            panic!("the list must stay shown");
        };
        assert_eq!(
            listed.entries[29].status,
            EntryStatus::Known(BuildStatus::Failed { finished: None })
        );

        rq = RenderQueue::new();
        send_event(
            &mut view,
            status_event(
                generation,
                1,
                "sha1",
                StatusUpdate::Known(BuildStatus::Failed { finished: None }),
            ),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        assert_eq!(rq.len(), 1);
        assert!(view.adapter.component().row_rect(0).is_some());
        let State::Listed(listed) = &view.state else {
            panic!("the list must stay shown");
        };
        assert_eq!(
            listed.entries[0].status,
            EntryStatus::Known(BuildStatus::Failed { finished: None })
        );

        rq = RenderQueue::new();
        send_event(
            &mut view,
            status_event(
                generation,
                1,
                "sha1",
                StatusUpdate::Known(BuildStatus::Failed { finished: None }),
            ),
            &hub,
            &mut bus,
            &mut rq,
            &mut context,
        )
        .await;
        assert_eq!(rq.len(), 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn loading_dots_tick_without_piling_up_and_repaint_without_relayout() {
        let mut context = create_test_context().await;
        let (hub, mut rx) = hub_channel();
        let mut view = PullRequestsView::new_for_test(
            view_rect(),
            SecretString::from("test-token"),
            &hub,
            &mut context,
            None,
            fast_dots_intervals(),
        );
        assert!(view.dots_job.is_some());
        let tick = loop {
            let event = recv_event(&mut rx).await;
            if matches!(
                event,
                Event::PullRequestList(PullRequestListEvent(ListMessage::DotsTick { .. }))
            ) {
                break event;
            }
        };
        let pending = view
            .dots_job
            .as_ref()
            .map(|(_, pending)| Arc::clone(pending))
            .expect("the dots job is running");
        assert!(
            pending.load(Ordering::SeqCst),
            "the tick stays pending until the view handles it"
        );
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();
        send_event(&mut view, tick, &hub, &mut bus, &mut rq, &mut context).await;
        assert!(!rq.is_empty(), "a dots tick queues its rectangles");
        assert!(!pending.load(Ordering::SeqCst));
        loop {
            let event = recv_event(&mut rx).await;
            if matches!(
                event,
                Event::PullRequestList(PullRequestListEvent(ListMessage::DotsTick { .. }))
            ) {
                break;
            }
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn restarting_the_timer_keeps_the_new_lease_after_the_old_job_ends() {
        let mut context = online_context().await;
        let numbers = Arc::new(Mutex::new(vec![1, 2]));
        let build_map = builds(&[(1, FakeBuild::Building), (2, FakeBuild::Ready)]);
        let (mut view, _server, hub, mut rx) = open_view(&mut context, numbers, build_map).await;
        let mut rq = RenderQueue::new();
        pump_visible_settled(&mut view, &mut rx, &hub, &mut rq, &mut context).await;
        wait_for_timer_lease(&view, &context).await;

        let (old_job, old_slot) = view.timer.take().expect("the old timer job");
        view.start_timer(false, &hub);
        wait_for_timer_slot(&view).await;
        old_job.cancel();
        let outcome = old_job.join(Duration::from_secs(5)).await;
        assert!(matches!(outcome, crate::runtime::JobOutcome::Finished(())));
        assert!(
            old_slot.lock().unwrap_or_else(|e| e.into_inner()).is_none(),
            "the old job drops its own lease"
        );
        assert!(view.timer.is_some());
        assert!(
            lease_held(&context),
            "the new timer job keeps its lease after the old job ends"
        );
        assert_eq!(
            context
                .inhibitor
                .holders()
                .iter()
                .filter(|name| name.as_str() == SoftSuspendName::PullRequestStatuses.as_str())
                .count(),
            1
        );
        assert_no_sleep_or_full(&context);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn finger_down_on_buttons_and_empty_areas_is_consumed_and_released() {
        let mut context = online_context().await;
        let numbers = Arc::new(Mutex::new((1..=30).collect::<Vec<_>>()));
        let fake_builds = (1..=30)
            .map(|number| (number, FakeBuild::Waiting))
            .collect::<Vec<_>>();
        let build_map = builds(&fake_builds);
        let (mut view, _server, hub, mut rx) = open_view(&mut context, numbers, build_map).await;
        let mut rq = RenderQueue::new();
        let mut bus = VecDeque::new();
        pump_visible_settled(&mut view, &mut rx, &hub, &mut rq, &mut context).await;
        assert!(
            send_event(
                &mut view,
                button_event(ButtonCode::Forward),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await
        );
        assert_eq!(view.adapter.component().page(), 1);
        pump_visible_settled(&mut view, &mut rx, &hub, &mut rq, &mut context).await;

        let mut buttons = Vec::new();
        button_rects(view.adapter.component(), &mut buttons);
        let width = view_rect().width() as i32;
        let height = view_rect().height() as i32;
        let find = |left: bool, top: bool| {
            let mut matching = buttons.iter().copied().filter(|rect| {
                let point = center(rect);
                (point.x < width / 2) == left && (point.y < height / 2) == top
            });
            let found = matching.next().expect("a button in this quadrant");
            assert!(
                matching.next().is_none(),
                "expected one button in each quadrant"
            );
            found
        };
        let previous = find(true, false);
        let back = find(true, true);
        let refresh = find(false, true);

        for rect in [previous, back, refresh] {
            let point = center(&rect);
            assert!(
                send_event(
                    &mut view,
                    finger_event(FingerStatus::Down, point),
                    &hub,
                    &mut bus,
                    &mut rq,
                    &mut context,
                )
                .await,
                "Finger Down on a button must be consumed"
            );
            assert!(
                any_captured(view.adapter.component()),
                "the pressed button captures the pointer"
            );
            assert!(
                send_event(
                    &mut view,
                    finger_event(FingerStatus::Up, point),
                    &hub,
                    &mut bus,
                    &mut rq,
                    &mut context,
                )
                .await,
                "Finger Up on a button must be consumed"
            );
            assert!(
                !any_captured(view.adapter.component()),
                "Finger Up must clear the pressed button"
            );
        }

        let empty = Point::new(width / 2, 2);
        assert!(
            send_event(
                &mut view,
                finger_event(FingerStatus::Down, empty),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await,
            "Finger Down on an empty area must be consumed"
        );
        assert!(!any_captured(view.adapter.component()));
        assert!(
            send_event(
                &mut view,
                finger_event(FingerStatus::Up, empty),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await
        );
        assert!(!any_captured(view.adapter.component()));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn token_invalid_is_dropped_when_stale_and_reported_once_when_current() {
        let mut context = online_context().await;
        let numbers = Arc::new(Mutex::new(vec![1, 2, 3]));
        let fake_builds = (1..=3)
            .map(|number| (number, FakeBuild::Waiting))
            .collect::<Vec<_>>();
        let build_map = builds(&fake_builds);
        let (mut view, _server, hub, mut rx) = open_view(&mut context, numbers, build_map).await;
        let mut rq = RenderQueue::new();
        let mut bus = VecDeque::new();
        pump_visible_settled(&mut view, &mut rx, &hub, &mut rq, &mut context).await;
        let generation = view.current_generation();

        assert!(
            send_event(
                &mut view,
                token_invalid_event(generation.saturating_sub(1)),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await
        );
        assert!(bus.is_empty());
        assert!(!view.finished);

        for _ in 0..3 {
            assert!(
                send_event(
                    &mut view,
                    token_invalid_event(generation),
                    &hub,
                    &mut bus,
                    &mut rq,
                    &mut context,
                )
                .await
            );
        }
        assert_eq!(
            bus.iter().filter(|event| sign_in_rejected(event)).count(),
            1,
            "several rejected statuses must report one sign-in rejection"
        );
        assert!(view.finished);
        assert!(view.load_job.is_none());
        assert!(view.status_jobs.is_empty());
        assert!(view.timer.is_none());
        assert!(view.dots_job.is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_status_401_becomes_a_sign_in_rejection() {
        let mut context = online_context().await;
        let numbers = Arc::new(Mutex::new(vec![1]));
        let build_map = builds(&[(1, FakeBuild::Unauthorized)]);
        let (mut view, _server, hub, mut rx) = open_view(&mut context, numbers, build_map).await;
        let mut rq = RenderQueue::new();
        let mut bus = VecDeque::new();
        tokio::time::timeout(Duration::from_secs(5), async {
            while !view.finished {
                let event = recv_event(&mut rx).await;
                send_event(&mut view, event, &hub, &mut bus, &mut rq, &mut context).await;
            }
        })
        .await
        .expect("the 401 rejection timed out");
        assert_eq!(
            bus.iter().filter(|event| sign_in_rejected(event)).count(),
            1
        );
        assert!(view.finished);
        assert!(view.status_jobs.is_empty());
    }

    #[tokio::test]
    async fn token_invalid_after_back_is_ignored() {
        let mut context = create_test_context().await;
        let (hub, _rx) = hub_channel();
        let mut bus = VecDeque::new();
        let mut rq = RenderQueue::new();
        let mut view = PullRequestsView::new_for_test(
            view_rect(),
            SecretString::from("test-token"),
            &hub,
            &mut context,
            None,
            long_intervals(),
        );
        let generation = view.current_generation();
        view.handle_output(ScreenOutput::Back, &hub, &mut bus, &mut rq, &mut context);
        assert!(bus.iter().any(|event| matches!(
            event,
            Event::PullRequestList(PullRequestListEvent(ListMessage::Back))
        )));
        bus.clear();
        assert!(
            send_event(
                &mut view,
                token_invalid_event(generation),
                &hub,
                &mut bus,
                &mut rq,
                &mut context,
            )
            .await
        );
        assert!(
            bus.is_empty(),
            "a 401 after Back must not report a sign-in rejection"
        );
    }
}
