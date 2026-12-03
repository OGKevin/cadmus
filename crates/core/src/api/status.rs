//! Companion Status RPCs: `cadmus.api.public.v1.Status`, served on the Companion listener only.

use super::shared_rpc::{SharedRpc, ask};
use crate::device::AppContext;
use crate::version::BuildKind;
use cadmus_api_proto::cadmus::api::public::v1::{
    CheckPinRequest, CheckPinResponse, DeviceStatus, GetStatusRequest, Goodbye, GoodbyeReason,
    KeepAlive, Status, Version, WatchEvent, WatchRequest, watch_event,
};
use cadmus_api_proto::cadmus::api::shared::v1::Locale;
use connectrpc::{
    ConnectError, Encodable, RequestContext, ServiceRequest, ServiceResult, ServiceStream,
};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, oneshot, watch};

/// Connection watches that may be open at once.
pub(super) const MAX_WATCHES: usize = 4;

/// Gap between Keep-alive messages on a Connection watch.
const KEEP_ALIVE_EVERY: Duration = Duration::from_secs(5);

/// Status work a listener asks the main loop to do.
pub(super) enum Command {
    /// Locale, hostname, and compile-time version.
    Get {
        reply: oneshot::Sender<Result<DeviceStatus, ConnectError>>,
    },
}

/// The Companion `Status` service. `GetStatus` and `Watch` need no PIN, while
/// `CheckPin` runs behind the PIN check like every other Companion RPC.
pub(super) struct CompanionStatus {
    pub(super) shared: Arc<SharedRpc>,
    /// Stop reason set by the main loop when the listener goes down.
    pub(super) goodbye: watch::Receiver<Option<GoodbyeReason>>,
    /// Permits for open Connection watches, at most [`MAX_WATCHES`].
    pub(super) watches: Arc<Semaphore>,
}

impl Status for CompanionStatus {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn get_status<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, GetStatusRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<DeviceStatus> + Send + use<'a>>> + Send
    {
        let _ = request.to_owned_message();
        let tx = self.shared.tx.clone();
        let hub = self.shared.hub.clone();
        let inhibitor = Arc::clone(&self.shared.inhibitor);
        async move {
            ask(&tx, &hub, &inhibitor, |reply| {
                super::Command::Status(Command::Get { reply })
            })
            .await
            .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn watch(
        &self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, WatchRequest>,
    ) -> impl Future<
        Output = ServiceResult<ServiceStream<impl Encodable<WatchEvent> + Send + use<>>>,
    > + Send {
        let _ = request.to_owned_message();
        let tx = self.shared.tx.clone();
        let hub = self.shared.hub.clone();
        let inhibitor = Arc::clone(&self.shared.inhibitor);
        let goodbye = self.goodbye.clone();
        let watches = Arc::clone(&self.watches);
        async move {
            let permit = watches.try_acquire_owned().map_err(|_| {
                ConnectError::resource_exhausted("too many Connection watches are open")
            })?;
            let status = ask(&tx, &hub, &inhibitor, |reply| {
                super::Command::Status(Command::Get { reply })
            })
            .await?;
            let state = WatchState {
                status: Some(status),
                ticks: tokio::time::interval_at(
                    tokio::time::Instant::now() + KEEP_ALIVE_EVERY,
                    KEEP_ALIVE_EVERY,
                ),
                goodbye,
                ended: false,
                _permit: permit,
            };
            let stream: ServiceStream<WatchEvent> =
                Box::pin(futures_lite::stream::unfold(state, next_message));
            connectrpc::Response::stream_ok(stream)
        }
    }

    /// Does nothing itself: the `Auth` middleware in `serve.rs` already
    /// checked the PIN before routing here (this method is not in
    /// `open_status`), so reaching the handler means the PIN is valid. A wrong
    /// PIN is answered `unauthenticated` and counted as a strike by `Auth`.
    #[cfg_attr(
        not(feature = "tracing"),
        expect(
            clippy::manual_async_fn,
            reason = "an async fn cannot satisfy the generated trait's capture set"
        )
    )]
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn check_pin<'a>(
        &'a self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, CheckPinRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<CheckPinResponse> + Send + use<'a>>> + Send
    {
        async { connectrpc::Response::ok(CheckPinResponse::default()) }
    }
}

/// One open Connection watch between messages.
struct WatchState {
    status: Option<DeviceStatus>,
    ticks: tokio::time::Interval,
    goodbye: watch::Receiver<Option<GoodbyeReason>>,
    ended: bool,
    _permit: OwnedSemaphorePermit,
}

/// The next message of a Connection watch: status first, then Keep-alive
/// every [`KEEP_ALIVE_EVERY`], then one Goodbye and the end of the stream.
async fn next_message(
    mut state: WatchState,
) -> Option<(Result<WatchEvent, ConnectError>, WatchState)> {
    if state.ended {
        return None;
    }
    if let Some(status) = state.status.take() {
        let event = WatchEvent {
            event: Some(watch_event::Event::Status(status.into())),
            ..Default::default()
        };
        return Some((Ok(event), state));
    }
    loop {
        let goodbye = *state.goodbye.borrow_and_update();
        if let Some(reason) = goodbye {
            state.ended = true;
            let event = WatchEvent {
                event: Some(watch_event::Event::Goodbye(
                    Goodbye {
                        reason: reason.into(),
                        ..Default::default()
                    }
                    .into(),
                )),
                ..Default::default()
            };
            return Some((Ok(event), state));
        }
        let ticked = tokio::select! {
            _ = state.ticks.tick() => true,
            changed = state.goodbye.changed() => {
                if changed.is_err() {
                    return None;
                }
                false
            }
        };
        if ticked {
            let event = WatchEvent {
                event: Some(watch_event::Event::KeepAlive(KeepAlive::default().into())),
                ..Default::default()
            };
            return Some((Ok(event), state));
        }
    }
}

/// Locale from the public listener if it is up, otherwise English. Version from get_version.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) fn current(context: &AppContext) -> DeviceStatus {
    let locale = context
        .api
        .public
        .as_ref()
        .map(|running| running.locale)
        .unwrap_or(Locale::LOCALE_EN);
    let version = crate::version::get_version();
    let git = version.git();
    DeviceStatus {
        locale: locale.into(),
        hostname: context.mdns.hostname(),
        version: Version {
            major: git.major(),
            minor: git.minor(),
            patch: git.patch(),
            commits_ahead: git.commits_ahead(),
            commit: git.hash().unwrap_or_default().to_string(),
            dirty: git.is_dirty(),
            pull_request: version
                .pull_request()
                .map(|pr| pr.as_str().to_string())
                .unwrap_or_default(),
            build_user: version.build().user.to_string(),
            build_host: version.build().host.to_string(),
            build_timestamp: version
                .build()
                .timestamp
                .unix_seconds()
                .map(|seconds| buffa_types::google::protobuf::Timestamp {
                    seconds,
                    ..Default::default()
                })
                .into(),
            test: matches!(version.build_kind(), BuildKind::Test),
            ..Default::default()
        }
        .into(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::{KEEP_ALIVE_EVERY, WatchState, current, next_message};
    use crate::context::test_helpers::create_test_context;
    use cadmus_api_proto::cadmus::api::public::v1::{DeviceStatus, GoodbyeReason, watch_event};
    use cadmus_api_proto::cadmus::api::shared::v1::Locale;
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::sync::{Semaphore, watch};
    use tokio::time::{Instant, interval_at};

    #[tokio::test]
    async fn current_uses_english_locale_without_public_listener() {
        let context = create_test_context().await;
        let status = current(&context);
        assert_eq!(status.locale.as_known(), Some(Locale::LOCALE_EN));
        assert!(!status.hostname.is_empty());
        let expected = crate::version::get_current_version();
        assert_eq!(status.version.major, expected.major());
        assert_eq!(status.version.minor, expected.minor());
        assert_eq!(status.version.patch, expected.patch());
        assert_eq!(status.version.commit, expected.hash().unwrap_or_default());
    }

    fn watch_state(
        status: Option<DeviceStatus>,
        goodbye: watch::Receiver<Option<GoodbyeReason>>,
        every: Duration,
    ) -> WatchState {
        let permit = Arc::new(Semaphore::new(1)).try_acquire_owned().unwrap();
        WatchState {
            status,
            ticks: interval_at(Instant::now() + every, every),
            goodbye,
            ended: false,
            _permit: permit,
        }
    }

    #[tokio::test]
    async fn watch_sends_status_then_keep_alives() {
        assert_eq!(KEEP_ALIVE_EVERY, Duration::from_secs(5));
        let (_goodbye, rx) = watch::channel(None);
        let (first, state) = next_message(watch_state(
            Some(DeviceStatus::default()),
            rx,
            Duration::from_millis(10),
        ))
        .await
        .unwrap();
        assert!(matches!(
            first.unwrap().event,
            Some(watch_event::Event::Status(_))
        ));
        let (second, state) = next_message(state).await.unwrap();
        assert!(matches!(
            second.unwrap().event,
            Some(watch_event::Event::KeepAlive(_))
        ));
        let (third, _) = next_message(state).await.unwrap();
        assert!(matches!(
            third.unwrap().event,
            Some(watch_event::Event::KeepAlive(_))
        ));
    }

    #[tokio::test]
    async fn goodbye_carries_its_reason_and_is_the_last_message() {
        for reason in [
            GoodbyeReason::Stopped,
            GoodbyeReason::Sleep,
            GoodbyeReason::PinLockout,
            GoodbyeReason::UsbShare,
            GoodbyeReason::OtaHandOff,
        ] {
            let (goodbye, rx) = watch::channel(None);
            goodbye.send(Some(reason)).unwrap();
            let (event, state) = next_message(watch_state(None, rx, KEEP_ALIVE_EVERY))
                .await
                .unwrap();
            match event.unwrap().event {
                Some(watch_event::Event::Goodbye(sent)) => {
                    assert_eq!(sent.reason.as_known(), Some(reason));
                }
                _ => panic!("expected Goodbye for {reason:?}"),
            }
            assert!(next_message(state).await.is_none());
        }
    }
}
