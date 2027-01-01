//! On-demand public companion listener (LAN, port 80 / ephemeral on emulator).

use super::{ApiSession, Command, JOIN_TIMEOUT, LEASE_NAME, serve};
use crate::device::DevicePaths;
use crate::device::inhibitor::{InhibitorGuard, Kind};
use crate::device::wifi::{WifiLease, WifiSession, WifiSessionError};
use crate::device::{AppContext, EventOutcome};
use crate::dictionary::source::reader_dict::license::ReaderDictLicense;
use crate::fl;
use crate::runtime::Job;
use crate::settings::WifiMode;
use crate::view::{Event, Hub, NotificationEvent, ViewId};
use cadmus_api_proto::cadmus::api::public::v1::GoodbyeReason;
use cadmus_api_proto::cadmus::api::shared::v1::{FileOpsExt, SettingsExt};
use secrecy::SecretString;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use thiserror::Error;
use tokio::sync::{Semaphore, oneshot, watch};
use tokio_util::sync::CancellationToken;

/// Listen address for the public API.
///
/// The Kobo binds a dual-stack port 80, so IPv4 and IPv6 clients both reach it.
/// The emulator is not root, so it binds IPv4 port 0 and asks the kernel for a
/// free port. Tests bind port 0 because resuming needs a port an unprivileged
/// process may take.
pub(super) const BIND: SocketAddr = if cfg!(test) {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
} else if cfg!(feature = "emulator") {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0)
} else {
    SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 80)
};

/// How long a stop waits for open Connection watches to send their Goodbye.
const GOODBYE_DRAIN: Duration = Duration::from_millis(500);

/// Why the public listener did not stay up.
#[derive(Debug, Error)]
pub(super) enum StartError {
    /// Wi-Fi mode is Off, so no lease was taken.
    #[error("wifi is off")]
    WifiOff,
    /// The lease could not be acquired.
    #[error("wifi lease failed")]
    Wifi(#[source] WifiSessionError),
    /// The listen port is not available.
    #[error("bind failed")]
    Bind(#[source] std::io::Error),
    /// The OS random source refused to produce a token.
    #[error("os randomness unavailable: {0}")]
    Rng(getrandom::Error),
    /// The dictionary service could not be constructed.
    #[error("dictionary service failed: {0}")]
    Dictionaries(String),
    /// A stop or suspend superseded the start before it finished.
    #[error("start cancelled")]
    Cancelled,
}

/// Companion Wi-Fi lease and bound port handed back to the main loop.
pub(super) struct BoundListener {
    pub(super) addr: SocketAddr,
    pub(super) lease: WifiLease,
    pub(super) listener: serve::AcceptIo,
}

/// Listener start that has not reported back yet.
///
/// The job takes the Wi-Fi lease and binds the port. It exists only between
/// [`turn_on`] and the [`Command::ListenerReady`] command; dropping it cancels
/// the job, so a stop or suspend never races the start. The bound listener
/// travels through `result`, not the command queue, so a superseded start
/// drops its lease and listener as soon as its receiver goes away.
pub(super) struct PendingStart {
    pub(super) job: Job<()>,
    pub(super) result: oneshot::Receiver<Result<BoundListener, StartError>>,
}

/// Public listener job, companion leases, optional mDNS, and site locale.
pub(super) struct Running {
    pub(super) job: Job<()>,
    pub(super) lease: WifiLease,
    /// Keeps autosleep and Auto Suspend from taking the device away from a
    /// phone that is using Companion. The power button, the cover and the
    /// menu's Suspend still sleep it, and every way the listener stops drops
    /// this lease with it.
    pub(super) awake: Option<InhibitorGuard>,
    pub(super) mdns: Option<crate::mdns::Registration>,
    pub(super) local_addr: SocketAddr,
    pub(super) locale: cadmus_api_proto::cadmus::api::shared::v1::Locale,
    pub(super) ip: Option<IpAddr>,
    /// Stop reason announced to open Connection watches before the listener closes.
    pub(super) goodbye: watch::Sender<Option<GoodbyeReason>>,
    pub(super) watches: Arc<Semaphore>,
    /// Owns the Dictionaries install queue for this listener session.
    pub(super) dictionaries_session: super::dictionaries::DictionariesSession,
    /// Owns the running dictionary upload for this listener session.
    pub(super) dictionary_uploads_session: super::dictionary_uploads::UploadSession,
    /// Owns the reader.dict license check for this listener session.
    pub(super) reader_dict_session: super::reader_dict::PurchasesSession,
}

impl Running {
    /// Whether Companion holds the Sleep lease that keeps the device awake.
    ///
    /// `false` when the battery was too low or unreadable at start, because
    /// [`acquire_awake_lease`] then returned `None`.
    pub(super) fn keeps_awake(&self) -> bool {
        self.awake.is_some()
    }
}

/// Open Companion from the main-menu entry.
///
/// Ignored while a start is in flight. Otherwise any running or debug session
/// is stopped first, so the new session gets a fresh PIN.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) async fn open(hub: &Hub, context: &mut AppContext) -> EventOutcome {
    if context.api.pending_start.is_some() {
        return EventOutcome::Handled;
    }
    #[cfg(all(debug_assertions, not(test)))]
    if !site_root(context).exists() {
        tracing::warn!(
            path = %site_root(context).display(),
            "companion site is missing; run 'cadmuscli docs' to serve the pages the QR code advertises"
        );
    }
    turn_off(context, GoodbyeReason::Stopped).await;
    if let Err(error) = turn_on(hub, context, BIND, true).await {
        if matches!(error, StartError::WifiOff) {
            notify_not_online(hub);
        }
        tracing::warn!(error = %error, "public api did not start");
    }
    EventOutcome::Handled
}

/// Tell the user the companion listener needs Wi-Fi to be on.
fn notify_not_online(hub: &Hub) {
    hub.send(Event::Notification(NotificationEvent::Show(fl!("notification-not-online"))).into())
        .ok();
}

/// Start a job that takes the companion Wi-Fi lease and binds the listener.
///
/// On Kobo the lease only completes once the main-loop `NetUp` handler runs the
/// Wi-Fi bring-up, so awaiting it here would park the main loop for the whole
/// acquire timeout. The job reports back through [`Command::ListenerReady`],
/// and the loop finishes the start in [`finish_start`].
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(addr = %addr, fresh_token = fresh_token)))]
pub(super) async fn turn_on(
    hub: &Hub,
    context: &mut AppContext,
    addr: SocketAddr,
    fresh_token: bool,
) -> Result<(), StartError> {
    if context.api.pending_start.is_some() {
        return Ok(());
    }
    if context.settings.wifi == WifiMode::Off {
        return Err(StartError::WifiOff);
    }
    if fresh_token || context.api.token.is_none() {
        context.api.token = Some(SecretString::from(new_token()?));
        context.api.auth_failures.store(0, Ordering::Relaxed);
    }
    let generation = context.api.begin_start();
    let tx = context.api.sender();
    let hub_for_job = hub.clone();
    let session = context.wifi_session.clone();
    let (result_tx, result) = oneshot::channel();
    let job = Job::spawn(move |cancel| async move {
        let bound = bind_and_lease(session, addr, cancel).await;
        if result_tx.send(bound).is_ok() && tx.send(Command::ListenerReady { generation }).is_ok() {
            hub_for_job.send(Event::Api.into()).ok();
        }
    });
    context.api.public_bind = Some(addr);
    context.api.pending_start = Some(PendingStart { job, result });
    Ok(())
}

/// Take the lease and bind the port away from the main loop.
async fn bind_and_lease(
    session: std::sync::Arc<WifiSession>,
    addr: SocketAddr,
    cancel: CancellationToken,
) -> Result<BoundListener, StartError> {
    let lease = tokio::select! {
        _ = cancel.cancelled() => return Err(StartError::Cancelled),
        result = session.acquire(LEASE_NAME) => match result {
            Ok(lease) => lease,
            Err(WifiSessionError::ModeOff) => return Err(StartError::WifiOff),
            Err(error) => return Err(StartError::Wifi(error)),
        },
    };
    let listener = serve::bind(addr).await.map_err(StartError::Bind)?;
    Ok(BoundListener {
        addr,
        lease,
        listener,
    })
}

/// Finish a start reported by [`Command::ListenerReady`].
///
/// A start that a stop or suspend superseded is ignored. A missing result means
/// the job ended without reporting, so the start counts as cancelled.
pub(super) async fn finish_start(hub: &Hub, context: &mut AppContext, generation: u64) {
    if context.api.start_generation != generation {
        return;
    }
    let Some(mut pending) = context.api.pending_start.take() else {
        return;
    };
    let bound = match pending
        .result
        .try_recv()
        .unwrap_or(Err(StartError::Cancelled))
    {
        Ok(bound) => bound,
        Err(error) => {
            context.api.token = None;
            context.api.auth_failures.store(0, Ordering::Relaxed);
            if matches!(error, StartError::WifiOff) {
                notify_not_online(hub);
            }
            tracing::warn!(error = %error, "public api did not start");
            hub.send((Event::Close(ViewId::Companion)).into()).ok();
            return;
        }
    };
    if let Err(error) = complete_start(hub, context, bound).await {
        context.api.token = None;
        context.api.auth_failures.store(0, Ordering::Relaxed);
        tracing::warn!(error = %error, "public api did not start");
        hub.send((Event::Close(ViewId::Companion)).into()).ok();
    }
}

/// URL the on-device [`CompanionView`](crate::view::companion::CompanionView) encodes: the companion page the listener serves.
///
/// `None` until the listener has bound, because the URL names the bound port.
/// Uses the locale resolved when the listener started, so the view always
/// advertises a page the listener serves.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) fn companion_url(context: &AppContext) -> Option<String> {
    let running = context.api.public.as_ref()?;
    let port = running.local_addr.port();
    let locale = running.locale;
    Some(crate::view::companion::companion_url(
        &context.mdns.hostname(),
        port,
        locale,
    ))
}

/// Whether Companion holds the Sleep lease that keeps the device awake.
///
/// `false` until the listener has bound, and whenever the battery refused the
/// lease at start. The [`CompanionView`](crate::view::companion::CompanionView)
/// says so, because the device may then sleep by itself while Companion runs.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) fn companion_keeps_awake(context: &AppContext) -> bool {
    context
        .api
        .public
        .as_ref()
        .is_some_and(Running::keeps_awake)
}

/// Number-based companion page URL, shown on the [`CompanionView`](crate::view::companion::CompanionView) beside the name URL.
///
/// `None` until the listener has bound and the device has an IP address.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) fn companion_ip_url(context: &AppContext) -> Option<String> {
    let running = context.api.public.as_ref()?;
    let ip = running.ip?;
    Some(crate::view::companion::companion_ip_url(
        ip,
        running.local_addr.port(),
        running.locale,
    ))
}

/// Re-reads the Wi-Fi address when the listener started before DHCP assigned one.
///
/// Companion captures the address once at start, because the view and the mDNS
/// record need it without blocking on Wi-Fi. A slow DHCP handshake can leave it
/// unset for the whole session; refreshing when the running view appears gives
/// the number address a second chance.
pub(super) async fn refresh_ip(context: &mut AppContext) {
    if !context
        .api
        .public
        .as_ref()
        .is_some_and(|running| running.ip.is_none())
    {
        return;
    }
    let ip = device_ip(context).await;
    if let Some(ip) = ip
        && let Some(running) = context.api.public.as_mut()
    {
        running.ip = Some(ip);
    }
}

/// Register mDNS, serve the site, and store the running listener.
async fn complete_start(
    hub: &Hub,
    context: &mut AppContext,
    bound: BoundListener,
) -> Result<(), StartError> {
    let BoundListener {
        addr,
        lease,
        listener,
    } = bound;
    let local_addr = listener.local_addr().map_err(StartError::Bind)?;
    let token = context
        .api
        .token
        .clone()
        .ok_or_else(|| StartError::Bind(std::io::Error::other("missing token")))?;
    let root = site_root(context);
    let locale = serve::site_locale(&root, context.settings.locale.as_ref()).await;
    let ip = device_ip(context).await;
    let tx = context.api.sender();
    let hub_for_job = hub.clone();
    let inhibitor = std::sync::Arc::clone(&context.inhibitor);
    let path = format!("/{}/companion/", serve::locale_dir(locale));
    context.mdns.start();
    let mdns = if addr.ip().is_unspecified() {
        match crate::mdns::Subsystem::parse("companion") {
            Ok(subsystem) => context.mdns.register(crate::mdns::Service {
                ty: crate::mdns::ServiceType::tcp(subsystem),
                instance: crate::mdns::Instance::Hostname,
                port: local_addr.port(),
                txt: crate::mdns::TxtRecords::from_pairs([
                    ("vers".into(), "1".into()),
                    ("path".into(), path),
                ]),
                ip,
            }),
            Err(error) => {
                tracing::warn!(error = %error, "invalid mdns subsystem for the public api");
                None
            }
        }
    } else {
        None
    };
    let file_root = super::file_root(context);
    let awake = acquire_awake_lease(context).await;
    let auth_failures = std::sync::Arc::clone(&context.api.auth_failures);
    let logs = log_sources(context);
    let ota = super::ota::OtaRpc::new(
        context.device.install_dir(),
        crate::github::token_store::TokenStore::new(&context.database, &context.encryption),
        context.device.tmp_dir(),
        std::sync::Arc::clone(&context.wifi_session),
        tx.clone(),
        hub.clone(),
        std::sync::Arc::clone(&context.inhibitor),
    );
    #[cfg(test)]
    let ota = ota.with_api_base(context.api.github_api_base.clone());
    let dictionaries_dir = context
        .device
        .data_path(crate::context::DICTIONARIES_DIRNAME);
    let dictionary_lookup =
        super::dictionary_lookup::DictionaryLookupRpc::new(context.dictionaries.clone());
    let languages =
        super::DictionaryLanguages::new(tx.clone(), hub.clone(), std::sync::Arc::clone(&inhibitor));
    let reader_dict_license = ReaderDictLicense::new(&context.database, &context.encryption)
        .map_err(|error| StartError::Dictionaries(error.to_string()))?;
    let (dictionaries, dictionaries_session) = super::dictionaries::DictionariesRpc::new(
        &context.database,
        context.dictionary_pool(),
        dictionaries_dir.clone(),
        hub.clone(),
        Some(languages.clone()),
        reader_dict_license.clone(),
    )
    .map_err(|error| StartError::Dictionaries(error.to_string()))?;
    let (reader_dict, reader_dict_session) =
        super::reader_dict::ReaderDictRpc::new(reader_dict_license);
    let (dictionary_uploads, dictionary_uploads_session) =
        super::dictionary_uploads::UploadRpc::new(dictionaries_dir, hub.clone(), Some(languages));
    let (goodbye, goodbye_rx) = watch::channel(None);
    let watches = Arc::new(Semaphore::new(super::status::MAX_WATCHES));
    let register_rpcs = register(
        super::public_rpc::Services {
            logs,
            ota,
            dictionaries,
            dictionary_lookup,
            dictionary_uploads,
            reader_dict,
        },
        goodbye_rx,
        Arc::clone(&watches),
    );
    let job = Job::spawn(move |cancel| async move {
        serve::listen(
            cancel,
            listener,
            serve::ListenConfig {
                token: Some(token),
                locale,
                site_root: Some(root),
                scope: serve::Scope::Public,
                file_root,
                auth_failures,
                register: register_rpcs,
            },
            tx,
            hub_for_job,
            inhibitor,
        )
        .await;
    });
    context.api.public = Some(Running {
        awake,
        job,
        lease,
        mdns,
        local_addr,
        locale,
        ip,
        goodbye,
        watches,
        dictionaries_session,
        dictionary_uploads_session,
        reader_dict_session,
    });
    tracing::info!(
        port = local_addr.port(),
        locale = serve::locale_dir(locale),
        ip = ?ip,
        "public api listening"
    );
    Ok(())
}

/// Stop the public listener and forget the token.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) async fn turn_off(context: &mut AppContext, reason: GoodbyeReason) {
    context.api.token = None;
    context.api.starting_view = None;
    stop(&mut context.api, reason).await;
    context.api.auth_failures.store(0, Ordering::Relaxed);
}

/// Close the public listener and drop the companion Wi-Fi lease. The token stays for resume.
///
/// The job is joined so the listen port is free before the device sleeps.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) async fn suspend(context: &mut AppContext) {
    if context.api.token.is_none() {
        return;
    }
    stop(&mut context.api, GoodbyeReason::Sleep).await;
    tracing::info!("public api listener closed for suspend");
}

/// Rebind the public listener after suspend, keeping the same token.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) async fn resume(hub: &Hub, context: &mut AppContext) -> EventOutcome {
    if context.api.token.is_none() || context.api.public.is_some() {
        return EventOutcome::Handled;
    }
    let addr = context.api.public_bind.unwrap_or(BIND);
    if let Err(error) = turn_on(hub, context, addr, false).await {
        context.api.token = None;
        context.api.auth_failures.store(0, Ordering::Relaxed);
        if matches!(error, StartError::WifiOff) {
            notify_not_online(hub);
        }
        hub.send(Event::Close(ViewId::Companion).into()).ok();
        tracing::warn!(error = %error, "public api did not resume");
    }
    EventOutcome::Handled
}

/// Cancel the public job, join it, then drop the companion Wi-Fi lease and
/// mDNS record. Cancelling first frees the port without waiting out the join
/// deadline, so suspend and shutdown never stall the main loop.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) async fn stop(session: &mut ApiSession, reason: GoodbyeReason) {
    if let Some(pending) = session.take_pending_start() {
        pending.job.cancel();
        let _ = pending.job.join(JOIN_TIMEOUT).await;
    }
    if let Some(running) = session.public.take() {
        let Running {
            job,
            lease,
            mdns,
            goodbye,
            watches,
            dictionaries_session,
            dictionary_uploads_session,
            reader_dict_session,
            ..
        } = running;
        goodbye.send_replace(Some(reason));
        let _ = tokio::time::timeout(
            GOODBYE_DRAIN,
            watches.acquire_many(super::status::MAX_WATCHES as u32),
        )
        .await;
        job.cancel();
        let _ = job.join(JOIN_TIMEOUT).await;
        drop(dictionaries_session);
        dictionary_uploads_session.stop().await;
        drop(reader_dict_session);
        drop(mdns);
        drop(lease);
    }
}

/// Site directory for this process.
///
/// A debug build reads `website/out` in the workspace. Release builds and
/// tests read `website/` in the install directory.
#[cfg(all(debug_assertions, not(test)))]
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
fn site_root(_context: &AppContext) -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../website/out")
}

#[cfg(any(not(debug_assertions), test))]
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
fn site_root(context: &AppContext) -> std::path::PathBuf {
    context.device.install_path("website")
}

/// Adds the Companion RPCs to the shared router: Settings and FileOps, which
/// only the public listener serves, and the Companion-only `Logs`, `Ota`,
/// `Dictionaries`, `DictionaryLookup`, `DictionaryUploads`,
/// `ReaderDict`, and `Status` services.
fn register(
    services: super::public_rpc::Services,
    goodbye: watch::Receiver<Option<GoodbyeReason>>,
    watches: Arc<Semaphore>,
) -> serve::Register {
    Box::new(move |shared, router| {
        let router = SettingsExt::register(std::sync::Arc::clone(shared), router);
        let router = FileOpsExt::register(std::sync::Arc::clone(shared), router);
        let status = Arc::new(super::status::CompanionStatus {
            shared: Arc::clone(shared),
            goodbye,
            watches,
        });
        super::public_rpc::register(router, services, status)
    })
}

/// Where the Companion-only `Logs` service reads from.
///
/// Run logs live in the configured logging directory. Kobo also holds the
/// launcher script's `info.log` and `archive.log` in the install directory.
fn log_sources(context: &AppContext) -> super::logs::LogSources {
    super::logs::LogSources::new(
        context
            .device
            .data_path(&context.settings.logging.directory),
        launcher_log_dir(context),
        crate::logging::get_run_id().to_owned(),
    )
}

#[cfg(feature = "kobo")]
fn launcher_log_dir(context: &AppContext) -> Option<std::path::PathBuf> {
    Some(context.device.install_path(""))
}

#[cfg(not(feature = "kobo"))]
fn launcher_log_dir(_context: &AppContext) -> Option<std::path::PathBuf> {
    None
}

/// Six decimal digits the user types into the companion client.
///
/// The value is the bearer token for the public listener, drawn from the OS
/// CSPRNG so it cannot be predicted from a seed. The auth failure limit closes
/// the guessing window that a six-digit space would otherwise leave open.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
fn new_token() -> Result<String, StartError> {
    let mut bytes = [0u8; 4];
    getrandom::fill(&mut bytes).map_err(StartError::Rng)?;
    Ok(format!("{:06}", u32::from_le_bytes(bytes) % 1_000_000))
}

/// Takes the Sleep lease that keeps the device awake while Companion listens.
///
/// A failure is logged and Companion still starts: the device may then sleep
/// by itself, but a phone can still reach it.
async fn acquire_awake_lease(context: &AppContext) -> Option<InhibitorGuard> {
    match context.inhibitor.acquire(Kind::Sleep, LEASE_NAME).await {
        Ok(guard) => Some(guard),
        Err(error) => {
            tracing::warn!(error = %error, "failed to hold the device awake for companion");
            None
        }
    }
}

/// Address to put in the mDNS A record, if Wi-Fi has one.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
async fn device_ip(context: &AppContext) -> Option<IpAddr> {
    context
        .wifi_session
        .wifi_manager()
        .network_info()
        .await
        .ok()
        .flatten()
        .map(|info| info.ip)
}

#[cfg(test)]
mod tests {
    use super::new_token;

    #[test]
    fn tokens_are_six_decimal_digits() {
        for _ in 0..8 {
            let token = new_token().expect("os randomness");
            assert_eq!(token.len(), 6);
            assert!(token.bytes().all(|byte| byte.is_ascii_digit()));
        }
    }
}
