//! Public and private Cadmus APIs.
//!
//! Shared command dispatch, settings catalog, file ops, and status live here.
//! The public listener is on-demand (see [`CompanionView`](crate::view::companion::CompanionView)). The private
//! loopback listener starts with the process. Handlers do not touch
//! [`AppContext`]. They queue a command and wake the main loop, which replies
//! on a oneshot.

mod dictionaries;
mod dictionary_lookup;
mod dictionary_uploads;
mod files;
mod internal_rpc;
mod reader_dict;
cfg_select! {
    feature = "bench" => { pub mod logs; }
    _ => { mod logs; }
}
mod ota;
mod private;
mod public;
mod public_rpc;
mod redirects;
mod serve;
mod settings;
mod shared_rpc;
mod status;

#[cfg(test)]
mod tests;

use crate::device::{AppContext, DeviceRuntime, EventOutcome};
use crate::framebuffer::UpdateMode;
use crate::runtime::Job;
use crate::view::{Bus, Event, Hub, Id, RenderData, RenderQueue, View, ViewId};
use secrecy::{ExposeSecret, SecretString};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;
use tokio::sync::mpsc;

use std::net::SocketAddr;

use cadmus_api_proto::cadmus::api::public::v1::GoodbyeReason;
use cadmus_api_proto::cadmus::api::shared::v1 as proto;

const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const JOIN_TIMEOUT: Duration = Duration::from_secs(2);
pub(crate) const LEASE_NAME: &str = "public-api";

/// Bad-token requests the public listener tolerates before it shuts down.
///
/// Three consecutive bad credentials are enough to cover a mistyped
/// six-digit token, and few enough that guessing the whole space is
/// hopeless. A matching credential clears the count, so re-entering the
/// code starts over instead of compounding earlier mistakes. Debug builds
/// skip the bearer check entirely, so this only guards devices an attacker
/// can reach.
const MAX_AUTH_FAILURES: u32 = 3;

/// Commands one [`Event::Api`] drains before yielding to the event loop.
///
/// A drain that stops at the cap posts another [`Event::Api`], so a burst of
/// commands never holds up the loop.
const MAX_COMMANDS_PER_DRAIN: usize = 16;

/// Work a listener asks the main loop to do.
enum Command {
    /// Locale, hostname, and compile-time version.
    Status(status::Command),
    /// Settings catalog or a setting change.
    Settings(settings::Command),
    /// A request presented a bearer credential the listener rejected.
    AuthFailed,
    /// Checks and hand-off requested by the Companion `Ota` service.
    Ota(ota::Command),
    /// The public start job finished; its result waits in [`public::PendingStart`].
    ListenerReady { generation: u64 },
    /// Sets or removes the languages of a dictionary in the settings.
    DictionaryLanguage {
        dictionary: String,
        language: Option<String>,
        reply: tokio::sync::oneshot::Sender<Result<(), connectrpc::ConnectError>>,
    },
}

/// Queues dictionary language changes on the main loop.
#[derive(Clone)]
pub(in crate::api) struct DictionaryLanguages {
    tx: mpsc::UnboundedSender<Command>,
    hub: Hub,
    inhibitor: Arc<crate::device::inhibitor::Inhibitor>,
}

impl DictionaryLanguages {
    pub(in crate::api) fn new(
        tx: mpsc::UnboundedSender<Command>,
        hub: Hub,
        inhibitor: Arc<crate::device::inhibitor::Inhibitor>,
    ) -> Self {
        Self { tx, hub, inhibitor }
    }

    pub(in crate::api) async fn set(
        &self,
        dictionary: String,
        language: Option<String>,
    ) -> Result<(), connectrpc::ConnectError> {
        shared_rpc::ask(&self.tx, &self.hub, &self.inhibitor, |reply| {
            Command::DictionaryLanguage {
                dictionary,
                language,
                reply,
            }
        })
        .await
    }
}

/// Listeners, Wi-Fi lease, and in-memory token for this process.
pub(crate) struct ApiSession {
    /// Public listener, companion Wi-Fi lease, and mDNS record while on.
    public: Option<public::Running>,
    /// Always-on loopback listener.
    private: Option<Job<()>>,
    /// Bearer token for the public listener. Kept across suspend.
    token: Option<SecretString>,
    /// Rejected credentials since the public listener last minted a token.
    ///
    /// Listeners increment this synchronously before answering, so a locked
    /// out listener rejects requests before the main loop drains the notice.
    auth_failures: Arc<AtomicU32>,
    /// Job that is taking the Wi-Fi lease and binding the port, if any.
    pending_start: Option<public::PendingStart>,
    /// Id of the [`CompanionStartingView`](crate::view::companion::CompanionStartingView) shown while a start the
    /// user requested from the main menu is pending.
    ///
    /// The listener binds asynchronously, so the running view can only show the
    /// real URL (including a non-80 emulator port) after `Command::ListenerReady`
    /// arrives. The matching bind result swaps this view for the running one.
    /// Closing the Companion view clears it. The emulator's automatic startup
    /// session never sets it, so it never opens a view.
    starting_view: Option<Id>,
    /// Bumped per start attempt so a superseded result is ignored.
    start_generation: u64,
    /// Address the last public start asked for, so a resume rebinds it.
    public_bind: Option<SocketAddr>,
    /// Listeners queue commands here and then wake the main loop.
    tx: mpsc::UnboundedSender<Command>,
    /// Main loop drains queued commands from here.
    rx: mpsc::UnboundedReceiver<Command>,
    /// Port the loopback listener bound. Tests only.
    #[cfg(test)]
    private_addr: Option<SocketAddr>,
    /// Loopback GitHub API base the Companion handlers use. Tests only.
    #[cfg(test)]
    github_api_base: Option<http::Uri>,
}

impl ApiSession {
    /// Empty session: no listeners, no token.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(crate) fn new() -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Self {
            public: None,
            private: None,
            token: None,
            auth_failures: Arc::new(AtomicU32::new(0)),
            pending_start: None,
            starting_view: None,
            start_generation: 0,
            public_bind: None,
            tx,
            rx,
            #[cfg(test)]
            private_addr: None,
            #[cfg(test)]
            github_api_base: None,
        }
    }

    /// True while the companion token is held, including during suspend.
    pub(crate) fn is_on(&self) -> bool {
        self.token.is_some()
    }

    /// The bearer token, shown once in the on-device [`CompanionView`](crate::view::companion::CompanionView). Never log it.
    pub(crate) fn token(&self) -> Option<String> {
        self.token
            .as_ref()
            .map(|token| token.expose_secret().to_string())
    }

    #[cfg(test)]
    pub(crate) fn local_addr(&self) -> Option<SocketAddr> {
        self.public.as_ref().map(|running| running.local_addr)
    }

    /// Bump the start generation and return the new value.
    fn begin_start(&mut self) -> u64 {
        self.start_generation = self.start_generation.wrapping_add(1);
        self.start_generation
    }

    /// Abandon a pending start and return it so the caller can join it.
    fn take_pending_start(&mut self) -> Option<public::PendingStart> {
        self.start_generation = self.start_generation.wrapping_add(1);
        self.pending_start.take()
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn sender(&self) -> mpsc::UnboundedSender<Command> {
        self.tx.clone()
    }
}

/// Menu, hub, suspend, and resume events. Called from the binary event loop
/// before [`crate::device::DeviceLifecycle::handle_event`].
///
/// [`EventOutcome::Continue`] means the API did not consume the event, so the
/// caller must still run the device handler. Any other outcome means the API
/// consumed it and the device handler must be skipped.
#[cfg_attr(
    feature = "tracing",
    tracing::instrument(
        skip(hub, bus, rq, context, runtime),
        fields(event = ?event),
        ret(level = tracing::Level::TRACE)
    )
)]
pub async fn handle_event(
    event: &Event,
    hub: &Hub,
    bus: &mut Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) -> EventOutcome {
    match event {
        Event::Select(crate::view::EntryId::OpenCompanion) => {
            let outcome = public::open(hub, context).await;
            if context.api.pending_start.is_some() {
                push_starting_view(rq, context, runtime.view);
            }
            outcome
        }
        Event::Api => {
            drain(hub, bus, rq, context, runtime).await;
            EventOutcome::Handled
        }
        Event::ApiResume => public::resume(hub, context).await,
        Event::PrepareSuspend | Event::Suspend => {
            public::suspend(context).await;
            EventOutcome::Continue
        }
        Event::PrepareShare | Event::Share => {
            private::stop(&mut context.api).await;
            if context.api.is_on() {
                public::turn_off(context, GoodbyeReason::UsbShare).await;
                hub.send(Event::Close(ViewId::Companion).into()).ok();
            }
            EventOutcome::Continue
        }
        Event::Close(ViewId::Companion) => {
            public::turn_off(context, GoodbyeReason::Stopped).await;
            EventOutcome::Continue
        }
        _ => EventOutcome::Continue,
    }
}

/// Pushes the full-screen [`CompanionStartingView`](crate::view::companion::CompanionStartingView) after the menu
/// entry left a start pending, and records its id in [`ApiSession::starting_view`].
///
/// The view is pushed at the root view level, like `AboutDialog`, so
/// `Event::Close` reaches it: `locate_by_id` only searches direct children.
/// Nothing is pushed when a Companion view is already open.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
fn push_starting_view(rq: &mut RenderQueue, context: &mut AppContext, view: &mut Box<dyn View>) {
    if crate::view::common::locate_by_id(view.as_ref(), ViewId::Companion).is_some() {
        return;
    }
    let dialog = crate::view::companion::CompanionStartingView::new(context);
    rq.add(RenderData::new(
        dialog.id(),
        *dialog.rect(),
        UpdateMode::Full,
    ));
    context.api.starting_view = Some(dialog.id());
    view.children_mut().push(Box::new(dialog) as Box<dyn View>);
}

/// Swaps the starting screen for the running
/// [`CompanionView`](crate::view::companion::CompanionView) once the listener bound.
///
/// The running view takes the starting view's place among the root children and
/// a full render is queued. A Companion view that is already open (resume) keeps
/// its place and only has its awake line refreshed, and nothing is pushed when
/// no starting view is open: the debug emulator's automatic startup session
/// never shows the view.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
async fn show_running_view(
    hub: &Hub,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    view: &mut Box<dyn View>,
) {
    public::refresh_ip(context).await;
    let awake = public::companion_keeps_awake(context);
    if let Some(index) = crate::view::common::locate_by_id(view.as_ref(), ViewId::Companion)
        && let Some(companion) =
            view.children_mut()[index].downcast_mut::<crate::view::companion::CompanionView>()
    {
        companion.set_awake(awake, rq);
        return;
    }
    let Some(starting) = context.api.starting_view.take() else {
        return;
    };
    let Some(index) = view
        .children()
        .iter()
        .position(|child| child.id() == starting)
    else {
        return;
    };
    let dialog = match (context.api.token(), public::companion_url(context)) {
        (Some(pin), Some(url)) => {
            let ip_url = public::companion_ip_url(context);
            crate::view::companion::CompanionView::new(
                context,
                &url,
                ip_url.as_deref(),
                &pin,
                awake,
            )
        }
        _ => None,
    };
    let Some(dialog) = dialog else {
        tracing::warn!("companion view could not be built");
        hub.send(Event::Close(ViewId::Companion).into()).ok();
        return;
    };
    rq.add(RenderData::new(
        dialog.id(),
        *dialog.rect(),
        UpdateMode::Full,
    ));
    view.children_mut()[index] = Box::new(dialog) as Box<dyn View>;
}

/// Start the public listener on loopback with a fresh token.
///
/// The debug emulator turns the companion on at startup instead of through
/// the menu entry. It binds loopback only, so a dev machine never exposes
/// file and settings RPCs to the LAN, and the loopback address skips mDNS.
#[cfg(feature = "emulator")]
pub(crate) async fn turn_on_default(hub: &Hub, context: &mut AppContext) {
    if let Err(error) = public::turn_on(hub, context, DEBUG_BIND, true).await {
        tracing::warn!(error = %error, "debug emulator companion did not start");
    }
}

#[cfg(feature = "emulator")]
const DEBUG_BIND: std::net::SocketAddr =
    std::net::SocketAddr::new(std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 0);

/// Uppermost directory the file RPCs may read on this device.
///
/// Kobo builds confine browsing to `/mnt/onboard`, where books, default
/// libraries, and user sleep images live. Tests keep the temporary install
/// root so they never touch a real card. Other builds stay inside the device
/// install directory so a LAN client can never read the host filesystem.
#[cfg(feature = "kobo")]
fn file_root(_context: &AppContext) -> Option<std::path::PathBuf> {
    cfg_select! {
        test => {
            use crate::device::DevicePaths as _;

            _context
                .device
                .install_dir()
                .parent()
                .map(std::path::Path::to_path_buf)
        }
        _ => Some(std::path::PathBuf::from(crate::settings::INTERNAL_CARD_ROOT)),
    }
}

/// Uppermost directory the file RPCs may read on this device.
///
/// Kobo builds confine browsing to `/mnt/onboard`; other builds stay inside
/// the device install directory so a LAN client can never read the host
/// filesystem.
#[cfg(not(feature = "kobo"))]
fn file_root(context: &AppContext) -> Option<std::path::PathBuf> {
    use crate::device::DevicePaths as _;

    Some(context.device.install_dir())
}

/// Start the always-on loopback listener. Safe to call more than once.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub async fn start_private(hub: &Hub, context: &mut AppContext) {
    private::start(hub, context).await;
}

/// Cancel both listeners and drop the companion Wi-Fi lease.
///
/// Called from the binary event loop before mDNS shutdown, not from
/// [`crate::device::DeviceLifecycle::on_shutdown`].
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub async fn shutdown(context: &mut AppContext) {
    context.api.token = None;
    public::stop(&mut context.api, GoodbyeReason::Stopped).await;
    private::stop(&mut context.api).await;
    context.api.auth_failures.store(0, Ordering::Relaxed);
}

/// Stop the public listener for an OTA hand-off, so open Companion pages get a
/// Goodbye with [`GoodbyeReason::OtaHandOff`] before the OTA view takes over.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub async fn hand_off(context: &mut AppContext) {
    public::turn_off(context, GoodbyeReason::OtaHandOff).await;
}

/// Reply to queued listener commands on the main loop.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
async fn drain(
    hub: &Hub,
    bus: &mut Bus,
    rq: &mut RenderQueue,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) {
    for _ in 0..MAX_COMMANDS_PER_DRAIN {
        let Ok(command) = context.api.rx.try_recv() else {
            return;
        };
        match command {
            Command::Status(status::Command::Get { reply }) => {
                let _ = reply.send(Ok(status::current(context)));
            }
            Command::Settings(command) if command.reply_is_closed() => {}
            Command::Settings(command) => {
                settings::handle(command, hub, bus, context, runtime).await;
            }
            Command::ListenerReady { generation } => {
                let current = generation == context.api.start_generation;
                public::finish_start(hub, context, generation).await;
                if current && context.api.is_on() {
                    show_running_view(hub, rq, context, runtime.view).await;
                }
            }
            Command::Ota(command) => {
                ota::handle(command, context, runtime).await;
            }
            Command::AuthFailed => {
                let failures = context.api.auth_failures.load(Ordering::Relaxed);
                if failures >= MAX_AUTH_FAILURES {
                    tracing::warn!(failures, "public api disabled after repeated bad tokens");
                    public::turn_off(context, GoodbyeReason::PinLockout).await;
                    hub.send((Event::Close(ViewId::Companion)).into()).ok();
                }
            }
            Command::DictionaryLanguage {
                dictionary,
                language,
                reply,
            } => {
                let result = match dictionary.parse::<crate::dictionary::DictionaryId>() {
                    Ok(id) => {
                        crate::view::dictionary::set_languages(
                            context,
                            &id,
                            language.as_deref().unwrap_or(""),
                        );
                        settings::save(context, runtime).await;
                        Ok(())
                    }
                    Err(_) => Err(connectrpc::ConnectError::not_found("dictionary not found")),
                };
                let _ = reply.send(result);
            }
        }
    }
    hub.send(Event::Api.into()).ok();
}
