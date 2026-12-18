//! Companion-only Ota service: listing Update sources and the GitHub sign-in.
//!
//! Registered by [`super::register`] on the Companion listener only. The
//! handlers call GitHub directly and resolve the sign-in from the database,
//! so the state is created per listener start.

use crate::device::inhibitor::Inhibitor;
use crate::device::wifi::WifiSession;
use crate::device::{AppContext, DeviceRuntime};
use crate::github::GithubClient;
use crate::github::builds::{
    Build, BuildStatus as GithubBuildStatus, MainBranchStatus, NoBuildReason,
};
use crate::github::device_flow::{AuthOrigin, DeviceFlowJob, DeviceFlowReport, ResolvedAuth};
use crate::github::token_store::TokenStore;
use crate::github::types::{PullRequest as GithubPullRequest, PullRequestState};
use crate::ota::{InstallTarget, OtaClient, OtaError};
use crate::runtime::Job;
use crate::version::{VersionComparison, get_current_version};
use crate::view::ota::OtaDownloadKind;
use crate::view::{Event, Hub};
use buffa_types::google::protobuf::Timestamp;
use cadmus_api_proto::cadmus::api::public::v1::{
    Build as ProtoBuild, BuildState, BuildStatus as ProtoBuildStatus, Comparison,
    GetBuildStatusRequest, GetOverviewRequest, GetPullRequestRequest, GetSignInRequest,
    InstallRequest, InstallResponse, InstallResult, ListPullRequestsRequest, MainBranch,
    NoBuildReason as ProtoNoBuildReason, Ota, Overview, PullRequest as ProtoPullRequest,
    PullRequestList, PullRequestState as ProtoPullRequestState, SignIn, SignInState, StableRelease,
    StartSignInRequest,
};
use chrono::{DateTime, Utc};
use connectrpc::{ConnectError, Encodable, RequestContext, ServiceRequest, ServiceResult};
use gix_hash::ObjectId;
use http::StatusCode;
use secrecy::{ExposeSecret, SecretString};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;

/// Answer from the main loop before a Build is handed off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CheckOutcome {
    Allowed,
    BatteryTooLow,
    OtaRunning,
}

/// Work an `Install` handler asks the main loop to do.
pub(crate) enum Command {
    /// Check the battery floor and that no OTA screen is open.
    CheckInstall {
        target: OtaDownloadKind,
        reply: oneshot::Sender<Result<CheckOutcome, ConnectError>>,
    },
}

/// Reports one device-flow state to the Companion sign-in slot.
pub(crate) type FlowSink = Arc<dyn Fn(DeviceFlowReport) + Send + Sync>;

/// Starts one device-flow job for a Companion sign-in.
pub(crate) type FlowSpawner =
    Arc<dyn Fn(TokenStore, Arc<WifiSession>, FlowSink) -> Job<()> + Send + Sync>;

#[cfg(test)]
type AuthLoadHook =
    Arc<dyn Fn() -> std::pin::Pin<Box<dyn Future<Output = ()> + Send>> + Send + Sync>;

/// Current state of the one sign-in a Companion session may run.
#[derive(Clone)]
enum SignInStatus {
    Idle,
    Pending {
        /// Monotonic identity of the flow that owns this slot.
        attempt: u64,
        user_code: String,
        verification_uri: String,
        expires_at: SystemTime,
    },
    Approved,
    Expired,
    Failed(String),
}

impl SignInStatus {
    /// The attempt that owns the slot, while a flow is running.
    fn pending_attempt(&self) -> Option<u64> {
        match self {
            Self::Pending { attempt, .. } => Some(*attempt),
            _ => None,
        }
    }
}

/// Session-scoped GitHub credential choice.
///
/// A token saved or deleted from elsewhere does not bump the generation on its
/// own; [`OtaRpc::load_auth`] notices the change when it next reads the
/// database, so a request that loaded an older token cannot clear a newer one.
struct SessionCredentials {
    /// Bumped whenever the saved credential changes or is rejected.
    generation: u64,
    /// `GH_TOKEN` was rejected this session, so requests use the saved token.
    ignore_env: bool,
    /// Last saved token seen, to detect a sign-in saved by another view.
    saved: Option<SecretString>,
}

impl SessionCredentials {
    fn new() -> Self {
        Self {
            generation: 0,
            ignore_env: false,
            saved: None,
        }
    }
}

/// The credential one request selected, and the generation it belongs to.
pub(crate) struct SessionToken {
    token: SecretString,
    origin: AuthOrigin,
    generation: u64,
}

/// Credentials loaded for one request, with the session generation they saw.
struct LoadedAuth {
    auth: ResolvedAuth,
    generation: u64,
}

/// Companion Ota handler state.
///
/// The completed-status cache and the sign-in slot live for the Companion
/// session: dropping the listener drops them, which cancels a pending sign-in.
pub(crate) struct OtaRpc {
    install_dir: PathBuf,
    /// Database holding the saved GitHub sign-in.
    token_store: TokenStore,
    tmp_dir: PathBuf,
    wifi_session: Arc<WifiSession>,
    flow: FlowSpawner,
    /// A completed run's Build status cannot change for a Pull request's head
    /// commit, so a refresh reuses it instead of calling GitHub again.
    completed: Mutex<HashMap<(u32, String), GithubBuildStatus>>,
    /// Shared with the flow job so its reports reach the handlers. It never
    /// holds the job, which would keep the job alive from inside its own task.
    sign_in: Arc<Mutex<SignInStatus>>,
    /// The job for the attempt named by the first field, if it is still owned.
    sign_in_job: Mutex<Option<(u64, Job<()>)>>,
    /// Monotonic source of sign-in attempt identities.
    next_attempt: AtomicU64,
    /// Saved token, the session's `GH_TOKEN` decision, and the generation.
    credentials: Arc<Mutex<SessionCredentials>>,
    tx: mpsc::UnboundedSender<super::Command>,
    hub: Hub,
    inhibitor: Arc<Inhibitor>,
    /// Set once a Build was accepted, before its response body is dropped.
    /// Companion stops when the hand-off runs, so a later request is refused.
    hand_off_pending: AtomicBool,
    #[cfg(test)]
    api_base: Option<http::Uri>,
    #[cfg(test)]
    auth_load_hook: Mutex<Option<AuthLoadHook>>,
}

/// Drain one Ota command on the main loop.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub(super) async fn handle(
    command: Command,
    context: &mut AppContext,
    runtime: &mut DeviceRuntime<'_>,
) {
    match command {
        Command::CheckInstall { target, reply } => {
            tracing::debug!(?target, "checking companion install hand-off");
            let outcome = if !context.inhibitor.battery_allows_lease().await {
                CheckOutcome::BatteryTooLow
            } else if crate::view::common::locate::<crate::view::ota::OtaView>(
                runtime.view.as_ref(),
            )
            .is_some()
            {
                CheckOutcome::OtaRunning
            } else {
                CheckOutcome::Allowed
            };
            let _ = reply.send(Ok(outcome));
        }
    }
}

impl OtaRpc {
    pub(crate) fn new(
        install_dir: PathBuf,
        token_store: TokenStore,
        tmp_dir: PathBuf,
        wifi_session: Arc<WifiSession>,
        tx: mpsc::UnboundedSender<super::Command>,
        hub: Hub,
        inhibitor: Arc<Inhibitor>,
    ) -> Self {
        #[cfg(test)]
        let flow = test_flow_override().unwrap_or_else(default_flow);
        #[cfg(not(test))]
        let flow = default_flow();
        Self::from_parts(
            install_dir,
            token_store,
            tmp_dir,
            wifi_session,
            flow,
            tx,
            hub,
            inhibitor,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn from_parts(
        install_dir: PathBuf,
        token_store: TokenStore,
        tmp_dir: PathBuf,
        wifi_session: Arc<WifiSession>,
        flow: FlowSpawner,
        tx: mpsc::UnboundedSender<super::Command>,
        hub: Hub,
        inhibitor: Arc<Inhibitor>,
    ) -> Self {
        Self {
            install_dir,
            token_store,
            tmp_dir,
            wifi_session,
            flow,
            completed: Mutex::new(HashMap::new()),
            sign_in: Arc::new(Mutex::new(SignInStatus::Idle)),
            sign_in_job: Mutex::new(None),
            next_attempt: AtomicU64::new(0),
            credentials: Arc::new(Mutex::new(SessionCredentials::new())),
            tx,
            hub,
            inhibitor,
            hand_off_pending: AtomicBool::new(false),
            #[cfg(test)]
            api_base: None,
            #[cfg(test)]
            auth_load_hook: Mutex::new(None),
        }
    }

    /// Points the clients this handler builds at a loopback server.
    #[cfg(test)]
    pub(crate) fn with_api_base(mut self, base: Option<http::Uri>) -> Self {
        self.api_base = base;
        self
    }

    #[cfg(test)]
    pub(crate) fn set_auth_load_hook<F, Fut>(&self, hook: Option<F>)
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = ()> + Send + 'static,
    {
        *lock(&self.auth_load_hook) = hook.map(|hook| {
            let hook: AuthLoadHook = Arc::new(move || Box::pin(hook()));
            hook
        });
    }

    #[cfg(test)]
    pub(crate) fn test(
        install_dir: PathBuf,
        token_store: TokenStore,
        tmp_dir: PathBuf,
        wifi_session: Arc<WifiSession>,
        api_base: Option<http::Uri>,
        flow: Option<FlowSpawner>,
    ) -> Self {
        let (tx, _rx) = mpsc::unbounded_channel();
        let (hub, _hub_rx) = crate::view::hub_channel();
        Self::from_parts(
            install_dir,
            token_store,
            tmp_dir,
            wifi_session,
            flow.unwrap_or_else(default_flow),
            tx,
            hub,
            Inhibitor::noop(),
        )
        .with_api_base(api_base)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn client(&self, token: Option<SecretString>) -> Result<GithubClient, ConnectError> {
        let client = GithubClient::new(token)
            .map_err(|_| ConnectError::unavailable("GitHub client unavailable"))?;
        #[cfg(test)]
        let client = match &self.api_base {
            Some(base) => client.with_api_base(base.clone()),
            None => client,
        };
        Ok(client)
    }

    /// Loads the session's credential choice and records a saved-token change.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn load_auth(&self) -> Result<LoadedAuth, ConnectError> {
        let mut auth = ResolvedAuth::load(&self.token_store)
            .await
            .map_err(|_| ConnectError::unavailable("GitHub sign-in unavailable"))?;
        #[cfg(test)]
        {
            let hook = lock(&self.auth_load_hook).clone();
            if let Some(hook) = hook {
                hook().await;
            }
        }
        let mut credentials = lock(&self.credentials);
        let saved = auth.saved_token();
        let unchanged = match (&credentials.saved, saved) {
            (None, None) => true,
            (Some(seen), Some(loaded)) => seen.expose_secret() == loaded.expose_secret(),
            _ => false,
        };
        if !unchanged {
            credentials.generation = credentials.generation.wrapping_add(1);
            credentials.saved = saved.cloned();
        }
        auth.set_ignore_env(credentials.ignore_env);
        let generation = credentials.generation;
        drop(credentials);
        Ok(LoadedAuth { auth, generation })
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(crate) async fn require_token(&self) -> Result<SessionToken, ConnectError> {
        let loaded = self.load_auth().await?;
        match (loaded.auth.effective(), loaded.auth.origin()) {
            (Some(token), Some(origin)) => Ok(SessionToken {
                token,
                origin,
                generation: loaded.generation,
            }),
            _ => Err(ConnectError::failed_precondition("GitHub sign-in required")),
        }
    }

    /// Maps a failed GitHub call, deleting the sign-in when GitHub rejects it.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn map_github<T, E>(
        &self,
        result: Result<T, E>,
        status: impl FnOnce(&E) -> Option<StatusCode>,
        detail: impl FnOnce(&E) -> String,
        not_found: Option<&'static str>,
        auth: &SessionToken,
    ) -> Result<T, ConnectError> {
        match result {
            Ok(value) => Ok(value),
            Err(error) => match status(&error) {
                Some(StatusCode::UNAUTHORIZED) => {
                    self.reject_sign_in(auth).await;
                    Err(ConnectError::failed_precondition(
                        "GitHub sign-in is no longer valid",
                    ))
                }
                Some(StatusCode::NOT_FOUND) => {
                    Err(ConnectError::not_found(not_found.unwrap_or("not found")))
                }
                _ => {
                    tracing::warn!(error = %detail(&error), "GitHub request failed");
                    Err(ConnectError::unavailable("GitHub request failed"))
                }
            },
        }
    }

    /// Clears the credential a request used, unless a newer one replaced it.
    ///
    /// A rejected `GH_TOKEN` is ignored for the rest of the session without
    /// touching the saved token, so `StartSignIn` can still recover.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(crate) async fn reject_sign_in(&self, auth: &SessionToken) {
        if auth.origin == AuthOrigin::Environment {
            lock(&self.credentials).ignore_env = true;
            tracing::warn!("GH_TOKEN was rejected; ignoring it for this session");
            return;
        }

        {
            let credentials = lock(&self.credentials);
            if credentials.generation != auth.generation {
                tracing::debug!("ignoring a 401 for a replaced credential");
                return;
            }
        }

        match self.token_store.load().await {
            Ok(Some(current)) if current.expose_secret() != auth.token.expose_secret() => {
                tracing::debug!("ignoring a 401 for a replaced saved token");
                return;
            }
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(error = %error, "Failed to read the GitHub sign-in");
            }
        }

        if let Err(error) = self.token_store.delete().await {
            tracing::warn!(error = %error, "Failed to delete the GitHub sign-in");
        }

        {
            let mut credentials = lock(&self.credentials);
            if credentials.generation != auth.generation {
                return;
            }
            credentials.generation = credentials.generation.wrapping_add(1);
            credentials.saved = None;
        }
        *lock(&self.sign_in_job) = None;
        *lock(&self.sign_in) = SignInStatus::Idle;
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(crate) async fn overview(&self) -> Result<Overview, ConnectError> {
        let loaded = self.load_auth().await.ok();
        let (effective, origin, saved_present, generation) = match &loaded {
            Some(loaded) => (
                loaded.auth.effective(),
                loaded.auth.origin(),
                loaded.auth.saved_token().is_some(),
                loaded.generation,
            ),
            None => (None, None, false, lock(&self.credentials).generation),
        };
        let mut signed_in = effective.is_some();
        let (stable, main_branch) = tokio::join!(self.stable_release(), async {
            match (effective, origin) {
                (Some(token), Some(origin)) => {
                    let auth = SessionToken {
                        token,
                        origin,
                        generation,
                    };
                    self.main_branch(&auth).await.map(Some)
                }
                _ => Ok(None),
            }
        });
        let main_branch = match main_branch {
            Ok(branch) => branch,
            Err(error) => {
                if error.code == connectrpc::ErrorCode::FailedPrecondition {
                    signed_in = origin == Some(AuthOrigin::Environment) && saved_present;
                } else {
                    tracing::warn!(error = %error, "Main branch lookup failed");
                }
                None
            }
        };
        let mut overview = Overview {
            installed_version: get_current_version().to_string(),
            signed_in,
            ..Default::default()
        };
        overview.stable = stable.into();
        overview.main_branch = main_branch.into();
        Ok(overview)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn main_branch(&self, auth: &SessionToken) -> Result<MainBranch, ConnectError> {
        let client = self.client(Some(auth.token.clone()))?;
        let branch = self
            .map_github(
                client.default_branch().await,
                |error| error.status_code(),
                |error| error.to_string(),
                None,
                auth,
            )
            .await?;
        let status = self
            .map_github(
                client.main_branch_status(&branch).await,
                |error| error.status_code(),
                |error| error.to_string(),
                None,
                auth,
            )
            .await?;
        Ok(main_branch_proto(status))
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn stable_release(&self) -> Option<StableRelease> {
        let client = match self.client(None) {
            Ok(client) => client,
            Err(_) => return None,
        };
        let ota = OtaClient::new(client, self.tmp_dir.clone(), self.install_dir.clone());
        match ota.stable_release().await {
            Ok((tag, comparison)) => Some(StableRelease {
                tag,
                comparison: comparison_proto(comparison).into(),
                ..Default::default()
            }),
            Err(error) => {
                tracing::warn!(error = %error, "Stable release lookup failed");
                None
            }
        }
    }

    /// One page of Pull requests without their Build status, so the page can
    /// show it after a single GitHub call.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(crate) async fn pull_requests(&self, page: u32) -> Result<PullRequestList, ConnectError> {
        let auth = self.require_token().await?;
        let client = self.client(Some(auth.token.clone()))?;
        let page = page.max(1);
        let listed = self
            .map_github(
                client.list_pull_requests(page).await,
                |error| error.status_code(),
                |error| error.to_string(),
                None,
                &auth,
            )
            .await?;
        Ok(PullRequestList {
            pull_requests: listed
                .pull_requests
                .into_iter()
                .map(pull_request_proto)
                .collect(),
            has_more: listed.has_more,
            ..Default::default()
        })
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(crate) async fn build_status(
        &self,
        number: u32,
        head_sha: &str,
        force_renew_cache: bool,
    ) -> Result<ProtoBuildStatus, ConnectError> {
        if head_sha.is_empty() || !head_sha.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(ConnectError::invalid_argument(
                "head_sha must be a hexadecimal commit",
            ));
        }
        let auth = self.require_token().await?;
        let client = self.client(Some(auth.token.clone()))?;
        let status = self
            .pull_request_status(&client, number, head_sha, force_renew_cache, &auth)
            .await?;
        Ok(build_status_proto(&status))
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn pull_request_status(
        &self,
        client: &GithubClient,
        number: u32,
        head_sha: &str,
        force_renew_cache: bool,
        auth: &SessionToken,
    ) -> Result<GithubBuildStatus, ConnectError> {
        let key = (number, head_sha.to_owned());
        if !force_renew_cache && let Some(status) = lock(&self.completed).get(&key) {
            return Ok(status.clone());
        }
        if force_renew_cache {
            lock(&self.completed).remove(&key);
        }
        let status = self
            .map_github(
                client.pull_request_build_status(number, head_sha).await,
                |error| error.status_code(),
                |error| error.to_string(),
                None,
                auth,
            )
            .await?;
        if status_is_completed(&status) {
            lock(&self.completed).insert(key, status.clone());
        }
        Ok(status)
    }

    /// Reports the sign-in slot and saved credential.
    ///
    /// Read the slot before auth: approval saves the token before publishing
    /// `Approved`, so pairing a stale auth read with a later `Approved`
    /// snapshot must not report signed out.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(crate) async fn sign_in(&self) -> SignIn {
        let status = lock(&self.sign_in).clone();
        let saved = self
            .load_auth()
            .await
            .ok()
            .and_then(|loaded| loaded.auth.effective());
        if saved.is_some() {
            return signed_in_proto();
        }
        match status {
            SignInStatus::Idle | SignInStatus::Approved => signed_out_proto(),
            SignInStatus::Pending {
                user_code,
                verification_uri,
                expires_at,
                ..
            } => pending_proto(&user_code, &verification_uri, expires_at),
            SignInStatus::Expired => SignIn {
                state: SignInState::Expired.into(),
                ..Default::default()
            },
            SignInStatus::Failed(message) => SignIn {
                state: SignInState::Failed.into(),
                message,
                ..Default::default()
            },
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(crate) async fn start_sign_in(&self) -> SignIn {
        if self
            .load_auth()
            .await
            .ok()
            .and_then(|loaded| loaded.auth.effective())
            .is_some()
        {
            return signed_in_proto();
        }
        let attempt = self
            .next_attempt
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1);
        {
            let mut status = lock(&self.sign_in);
            if let SignInStatus::Pending {
                user_code,
                verification_uri,
                expires_at,
                ..
            } = status.clone()
            {
                return pending_proto(&user_code, &verification_uri, expires_at);
            }
            *status = SignInStatus::Pending {
                attempt,
                user_code: String::new(),
                verification_uri: String::new(),
                expires_at: UNIX_EPOCH,
            };
        }
        let sink = flow_sink(
            Arc::clone(&self.sign_in),
            Arc::clone(&self.credentials),
            attempt,
        );
        let job = (self.flow)(
            self.token_store.clone(),
            Arc::clone(&self.wifi_session),
            sink,
        );
        {
            let mut job_slot = lock(&self.sign_in_job);
            let owner = lock(&self.sign_in).pending_attempt();
            match owner {
                Some(owner) if owner == attempt => *job_slot = Some((attempt, job)),
                Some(_) => {}
                None => {
                    if matches!(*lock(&self.sign_in), SignInStatus::Pending { .. }) {
                        *lock(&self.sign_in) = SignInStatus::Idle;
                    }
                }
            }
        }
        self.sign_in().await
    }

    /// Turns a failed pre-download check into its `InstallResult`.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn map_install_error(
        &self,
        error: OtaError,
        auth: Option<&SessionToken>,
    ) -> Result<InstallResponse, ConnectError> {
        match error {
            OtaError::ArtifactsNotFound(_) | OtaError::PrNotFound(_) => {
                Ok(install_response(InstallResult::BuildUnavailable))
            }
            OtaError::Api(message) if message.contains("(404)") => {
                Ok(install_response(InstallResult::BuildUnavailable))
            }
            OtaError::InsufficientSpace {
                required_mb,
                available_mb,
                ..
            } => Ok(InstallResponse {
                result: InstallResult::InsufficientSpace.into(),
                required_bytes: required_mb.saturating_mul(1024 * 1024),
                available_bytes: available_mb.saturating_mul(1024 * 1024),
                ..Default::default()
            }),
            OtaError::Unauthorized => {
                if let Some(auth) = auth {
                    self.reject_sign_in(auth).await;
                }
                Err(ConnectError::failed_precondition(
                    "GitHub sign-in is no longer valid",
                ))
            }
            error => {
                tracing::warn!(error = %error, "install check failed");
                Err(ConnectError::unavailable("GitHub request failed"))
            }
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn check_hand_off(&self, target: &OtaDownloadKind) -> Result<CheckOutcome, ConnectError> {
        let target = target.clone();
        crate::api::shared_rpc::ask(&self.tx, &self.hub, &self.inhibitor, move |reply| {
            super::Command::Ota(Command::CheckInstall { target, reply })
        })
        .await
    }

    /// Queues `Event::OtaHandOff` for when the response body is dropped.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn attach_hand_off(&self, ctx: &RequestContext, target: OtaDownloadKind) {
        let Some(after) = ctx.extensions().get::<super::serve::AfterResponse>() else {
            return;
        };
        let hub = self.hub.clone();
        after.set(move || {
            hub.send(Event::OtaHandOff(target).into()).ok();
        });
    }
}

/// A full Git commit SHA, the only form the OTA client can prefix safely.
fn validate_head_sha(head_sha: &str) -> Result<(), ConnectError> {
    ObjectId::from_hex(head_sha.as_bytes())
        .map(|_| ())
        .map_err(|_| {
            ConnectError::invalid_argument("head_sha must be a 40-character hexadecimal commit SHA")
        })
}

fn install_target(request: &InstallRequest) -> Result<OtaDownloadKind, ConnectError> {
    use cadmus_api_proto::cadmus::api::public::v1::install_request;

    match request.target.as_ref() {
        Some(install_request::Target::Stable(stable)) => Ok(OtaDownloadKind::StableRelease {
            tag: stable.tag.clone(),
        }),
        Some(install_request::Target::PullRequest(build)) => {
            validate_head_sha(&build.head_sha)?;
            Ok(OtaDownloadKind::PullRequestBuild {
                number: build.number,
                run_id: build.run_id,
                head_sha: build.head_sha.clone(),
            })
        }
        Some(install_request::Target::MainBranch(build)) => {
            validate_head_sha(&build.head_sha)?;
            Ok(OtaDownloadKind::MainBranchBuild {
                run_id: build.run_id,
                head_sha: build.head_sha.clone(),
            })
        }
        None => Err(ConnectError::invalid_argument("install target is required")),
    }
}

fn install_check_target(target: &OtaDownloadKind) -> InstallTarget<'_> {
    match target {
        OtaDownloadKind::PullRequestBuild { number, run_id, .. } => {
            InstallTarget::PullRequestBuild {
                number: *number,
                run_id: *run_id,
            }
        }
        OtaDownloadKind::MainBranchBuild { run_id, head_sha } => InstallTarget::MainBranchBuild {
            run_id: *run_id,
            head_sha,
        },
        OtaDownloadKind::StableRelease { tag } => InstallTarget::StableRelease { tag },
        OtaDownloadKind::Pr(_) | OtaDownloadKind::DefaultBranch => {
            unreachable!("Install only accepts exact Build targets")
        }
    }
}

fn install_response(result: InstallResult) -> InstallResponse {
    InstallResponse {
        result: result.into(),
        ..Default::default()
    }
}

fn signed_in_proto() -> SignIn {
    SignIn {
        state: SignInState::SignedIn.into(),
        ..Default::default()
    }
}

fn signed_out_proto() -> SignIn {
    SignIn {
        state: SignInState::SignedOut.into(),
        ..Default::default()
    }
}

fn pending_proto(user_code: &str, verification_uri: &str, expires_at: SystemTime) -> SignIn {
    SignIn {
        state: SignInState::Pending.into(),
        user_code: user_code.to_owned(),
        verification_uri: verification_uri.to_owned(),
        expires_at: system_time_timestamp(expires_at).into(),
        ..Default::default()
    }
}

fn flow_sink(
    slot: Arc<Mutex<SignInStatus>>,
    credentials: Arc<Mutex<SessionCredentials>>,
    attempt: u64,
) -> FlowSink {
    Arc::new(move |report| {
        let mut status = lock(&slot);
        if status.pending_attempt() != Some(attempt) {
            tracing::debug!(attempt, "ignoring a stale sign-in report");
            return;
        }
        match report {
            DeviceFlowReport::Started {
                user_code,
                verification_uri,
                expires_at,
            } => {
                *status = SignInStatus::Pending {
                    attempt,
                    user_code,
                    verification_uri,
                    expires_at,
                };
            }
            DeviceFlowReport::Approved { token } => {
                *status = SignInStatus::Approved;
                drop(status);
                let mut credentials = lock(&credentials);
                credentials.generation = credentials.generation.wrapping_add(1);
                credentials.saved = Some(token);
            }
            DeviceFlowReport::Expired => *status = SignInStatus::Expired,
            DeviceFlowReport::Failed(message) => *status = SignInStatus::Failed(message),
        }
    })
}

fn default_flow() -> FlowSpawner {
    Arc::new(
        |token_store, wifi_session, sink| match GithubClient::new(None) {
            Ok(client) => DeviceFlowJob::spawn(
                client,
                token_store,
                wifi_session,
                CancellationToken::new(),
                move |report| sink(report),
            ),
            Err(error) => Job::spawn(move |_| async move {
                sink(DeviceFlowReport::Failed(error.to_string()));
            }),
        },
    )
}

#[cfg(test)]
static FLOW_OVERRIDE: Mutex<Option<FlowSpawner>> = Mutex::new(None);

#[cfg(test)]
pub(crate) fn set_flow_override(flow: Option<FlowSpawner>) {
    *lock(&FLOW_OVERRIDE) = flow;
}

#[cfg(test)]
fn test_flow_override() -> Option<FlowSpawner> {
    lock(&FLOW_OVERRIDE).clone()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn status_is_completed(status: &GithubBuildStatus) -> bool {
    match status {
        GithubBuildStatus::Ready { .. } | GithubBuildStatus::Failed { .. } => true,
        GithubBuildStatus::None(reason) => !matches!(reason, NoBuildReason::Waiting),
        GithubBuildStatus::Building { .. } => false,
    }
}

fn pull_request_proto(pull_request: GithubPullRequest) -> ProtoPullRequest {
    let author = pull_request.author().to_owned();
    let fork = pull_request.is_fork();
    let state = pull_request.state();
    ProtoPullRequest {
        number: pull_request.number,
        title: pull_request.title,
        author,
        fork,
        draft: pull_request.draft,
        state: pull_request_state_proto(state).into(),
        updated: timestamp(pull_request.updated_at).into(),
        head_sha: pull_request.head.sha,
        description: pull_request.body.unwrap_or_default(),
        url: pull_request.html_url,
        ..Default::default()
    }
}

fn pull_request_state_proto(state: PullRequestState) -> ProtoPullRequestState {
    match state {
        PullRequestState::Open => ProtoPullRequestState::Open,
        PullRequestState::Closed => ProtoPullRequestState::Closed,
        PullRequestState::Merged => ProtoPullRequestState::Merged,
    }
}

fn main_branch_proto(status: MainBranchStatus) -> MainBranch {
    let mut main_branch = MainBranch {
        head_sha: status.head_sha.unwrap_or_default(),
        commit: status.commit.unwrap_or_default(),
        ..Default::default()
    };
    main_branch.status = build_status_proto(&status.status).into();
    if let Some(build) = status.latest_ready {
        main_branch.latest_ready = build_proto(build).into();
    }
    main_branch
}

fn build_proto(build: Build) -> ProtoBuild {
    ProtoBuild {
        run_id: build.run_id,
        head_sha: build.head_sha,
        finished: timestamp(build.finished).into(),
        ..Default::default()
    }
}

fn build_status_proto(status: &GithubBuildStatus) -> ProtoBuildStatus {
    let mut status_proto = ProtoBuildStatus::default();
    match status {
        GithubBuildStatus::Ready { run_id, finished } => {
            status_proto.state = BuildState::Ready.into();
            status_proto.run_id = *run_id;
            status_proto.finished = timestamp(*finished).into();
        }
        GithubBuildStatus::Building {
            steps_done,
            steps_total,
            started,
            ..
        } => {
            status_proto.state = BuildState::Building.into();
            status_proto.steps_done = *steps_done;
            status_proto.steps_total = *steps_total;
            status_proto.started = timestamp(*started).into();
        }
        GithubBuildStatus::Failed { finished } => {
            status_proto.state = BuildState::Failed.into();
            status_proto.finished = timestamp(*finished).into();
        }
        GithubBuildStatus::None(reason) => {
            status_proto.state = BuildState::None.into();
            status_proto.reason = no_build_reason_proto(*reason).into();
        }
    }
    status_proto
}

fn no_build_reason_proto(reason: NoBuildReason) -> ProtoNoBuildReason {
    match reason {
        NoBuildReason::Skipped => ProtoNoBuildReason::Skipped,
        NoBuildReason::Expired => ProtoNoBuildReason::Expired,
        NoBuildReason::Waiting => ProtoNoBuildReason::Waiting,
    }
}

fn comparison_proto(comparison: VersionComparison) -> Comparison {
    match comparison {
        VersionComparison::Newer => Comparison::Older,
        VersionComparison::Older => Comparison::Newer,
        VersionComparison::Equal => Comparison::Equal,
        VersionComparison::Incomparable => Comparison::Incomparable,
    }
}

fn timestamp(value: Option<DateTime<Utc>>) -> Option<Timestamp> {
    let value = value?;
    Some(Timestamp {
        seconds: value.timestamp(),
        nanos: value.timestamp_subsec_nanos() as i32,
        ..Default::default()
    })
}

fn system_time_timestamp(time: SystemTime) -> Option<Timestamp> {
    let elapsed = time.duration_since(UNIX_EPOCH).ok()?;
    if elapsed.is_zero() {
        return None;
    }
    Some(Timestamp {
        seconds: elapsed.as_secs() as i64,
        nanos: elapsed.subsec_nanos() as i32,
        ..Default::default()
    })
}

impl Ota for OtaRpc {
    #[cfg_attr(
        not(feature = "tracing"),
        expect(
            clippy::manual_async_fn,
            reason = "an async fn cannot satisfy the generated trait's capture set"
        )
    )]
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn get_overview<'a>(
        &'a self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, GetOverviewRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<Overview> + Send + use<'a>>> + Send {
        async move { self.overview().await.and_then(connectrpc::Response::ok) }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn list_pull_requests<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, ListPullRequestsRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<PullRequestList> + Send + use<'a>>> + Send
    {
        let page = request.page;
        async move {
            self.pull_requests(page)
                .await
                .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn get_build_status<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, GetBuildStatusRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<ProtoBuildStatus> + Send + use<'a>>> + Send
    {
        let number = request.number;
        let head_sha = request.head_sha.to_owned();
        let force_renew_cache = request.force_renew_cache;
        async move {
            self.build_status(number, &head_sha, force_renew_cache)
                .await
                .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn get_pull_request<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, GetPullRequestRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<ProtoPullRequest> + Send + use<'a>>> + Send
    {
        let number = request.number;
        async move {
            let auth = self.require_token().await?;
            let client = self.client(Some(auth.token.clone()))?;
            let pull_request = self
                .map_github(
                    client.pull_request(number).await,
                    |error| error.status_code(),
                    |error| error.to_string(),
                    Some("pull request not found"),
                    &auth,
                )
                .await?;
            connectrpc::Response::ok(pull_request_proto(pull_request))
        }
    }

    #[cfg_attr(
        not(feature = "tracing"),
        expect(
            clippy::manual_async_fn,
            reason = "an async fn cannot satisfy the generated trait's capture set"
        )
    )]
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn start_sign_in<'a>(
        &'a self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, StartSignInRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<SignIn> + Send + use<'a>>> + Send {
        async move {
            Ok::<SignIn, ConnectError>(self.start_sign_in().await)
                .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(
        not(feature = "tracing"),
        expect(
            clippy::manual_async_fn,
            reason = "an async fn cannot satisfy the generated trait's capture set"
        )
    )]
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn get_sign_in<'a>(
        &'a self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, GetSignInRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<SignIn> + Send + use<'a>>> + Send {
        async move {
            Ok::<SignIn, ConnectError>(self.sign_in().await).and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn install<'a>(
        &'a self,
        ctx: RequestContext,
        request: ServiceRequest<'_, InstallRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<InstallResponse> + Send + use<'a>>> + Send
    {
        let request = request.to_owned_message();
        async move {
            let target = install_target(&request)?;
            if self.hand_off_pending.load(Ordering::SeqCst) {
                return connectrpc::Response::ok(install_response(InstallResult::OtaRunning));
            }
            let auth = match target {
                OtaDownloadKind::StableRelease { .. } => None,
                _ => Some(self.require_token().await?),
            };
            let client = self.client(auth.as_ref().map(|auth| auth.token.clone()))?;
            let ota = OtaClient::new(client, self.tmp_dir.clone(), self.install_dir.clone());
            if let Err(error) = ota
                .check_install_target(install_check_target(&target))
                .await
            {
                return self
                    .map_install_error(error, auth.as_ref())
                    .await
                    .and_then(connectrpc::Response::ok);
            }
            let outcome = self.check_hand_off(&target).await?;
            match outcome {
                CheckOutcome::Allowed => {}
                CheckOutcome::BatteryTooLow => {
                    return connectrpc::Response::ok(install_response(
                        InstallResult::BatteryTooLow,
                    ));
                }
                CheckOutcome::OtaRunning => {
                    return connectrpc::Response::ok(install_response(InstallResult::OtaRunning));
                }
            }
            if self.hand_off_pending.swap(true, Ordering::SeqCst) {
                return connectrpc::Response::ok(install_response(InstallResult::OtaRunning));
            }
            self.attach_hand_off(&ctx, target);
            connectrpc::Response::ok(install_response(InstallResult::Ok))
        }
    }
}
