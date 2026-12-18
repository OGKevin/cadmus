use super::token_store::TokenStore;
use super::{DeviceCodeResponse, GithubClient, TokenPollResult};
use crate::device::wifi::WifiSession;
use crate::runtime::Job;
use secrecy::SecretString;
use std::sync::Arc;
use std::time::{Duration, SystemTime};
use tokio_util::sync::CancellationToken;

/// Debug-build environment variable read by [`token_from_env`].
///
/// Release builds never consult this value.
#[cfg(debug_assertions)]
const DEV_TOKEN_ENV: &str = "GH_TOKEN";

/// Returns a GitHub token from the [`DEV_TOKEN_ENV`] environment variable.
///
/// Only available in debug builds (`debug_assertions`). Release builds always
/// return `None` so PATs cannot be injected via the environment on device.
///
/// Unit tests ignore the real environment so integration tests (for example
/// [`crate::view::ota`]) stay hermetic under parallel `nextest`. Env precedence
/// is covered by [`token_from_env_var`] and [`ResolvedAuth::load_with`].
#[cfg(debug_assertions)]
pub fn token_from_env() -> Option<SecretString> {
    if cfg!(test) {
        return None;
    }
    token_from_env_var(std::env::var(DEV_TOKEN_ENV))
}

#[cfg(debug_assertions)]
fn token_from_env_var(raw: Result<String, std::env::VarError>) -> Option<SecretString> {
    let token = raw.ok()?;
    let token = token.trim();
    if token.is_empty() {
        tracing::warn!(env = DEV_TOKEN_ENV, "Environment variable is set but empty");
        return None;
    }

    tracing::info!(env = DEV_TOKEN_ENV, "Using GitHub token from environment");
    Some(SecretString::from(token.to_owned()))
}

#[cfg(not(debug_assertions))]
pub fn token_from_env() -> Option<SecretString> {
    None
}

/// Origin of the token currently selected for GitHub OTA requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AuthOrigin {
    /// [`DEV_TOKEN_ENV`], captured by [`token_from_env`].
    Environment,
    /// Token from [`TokenStore::load`] / [`TokenStore::save`].
    Saved,
}

/// Combined OTA GitHub credentials: a saved token plus an optional debug
/// [`DEV_TOKEN_ENV`] override.
pub(crate) struct ResolvedAuth {
    /// Token persisted by [`TokenStore::save`] in the `github_token` table.
    saved: Option<SecretString>,
    /// Snapshot of [`DEV_TOKEN_ENV`] taken by [`token_from_env`] when this
    /// session was loaded via [`Self::load`].
    ///
    /// Always `None` in release builds. Kept even after rejection so the
    /// original env value is not re-read mid-session.
    from_env: Option<SecretString>,
    /// When `true`, [`effective`](Self::effective) skips `from_env` and uses
    /// `saved` instead.
    ///
    /// Set by [`reject_effective`](Self::reject_effective) after GitHub
    /// rejects the [`AuthOrigin::Environment`] token, so a later retry can
    /// use the saved credential without deleting it. Starts `false`.
    ignore_env: bool,
}

impl ResolvedAuth {
    /// Loads the token saved in the database and, in debug builds, a
    /// [`DEV_TOKEN_ENV`] override via [`token_from_env`].
    pub(crate) async fn load(store: &TokenStore) -> Result<Self, String> {
        Self::load_with(store, token_from_env()).await
    }

    pub(crate) async fn load_with(
        store: &TokenStore,
        from_env: Option<SecretString>,
    ) -> Result<Self, String> {
        let saved = match store.load().await {
            Ok(token) => token,
            Err(e) if from_env.is_some() => {
                tracing::warn!(error = %e, "Failed to load saved GitHub token");
                None
            }
            Err(e) => return Err(e),
        };
        Ok(Self::from_parts(saved, from_env))
    }

    pub(crate) fn empty() -> Self {
        Self::from_parts(None, None)
    }

    fn from_parts(saved: Option<SecretString>, from_env: Option<SecretString>) -> Self {
        Self {
            saved,
            from_env,
            ignore_env: false,
        }
    }

    /// Token that OTA requests should send, preferring [`DEV_TOKEN_ENV`] until
    /// [`Self::reject_effective`] suppresses it for this session.
    pub(crate) fn effective(&self) -> Option<SecretString> {
        if self.ignore_env {
            self.saved.clone()
        } else {
            self.from_env.clone().or_else(|| self.saved.clone())
        }
    }

    /// Returns whether the effective token is from [`AuthOrigin::Environment`]
    /// or [`AuthOrigin::Saved`].
    pub(crate) fn origin(&self) -> Option<AuthOrigin> {
        if !self.ignore_env && self.from_env.is_some() {
            Some(AuthOrigin::Environment)
        } else if self.saved.is_some() {
            Some(AuthOrigin::Saved)
        } else {
            None
        }
    }

    pub(crate) fn set_saved(&mut self, token: SecretString) {
        self.saved = Some(token);
    }

    /// The token currently saved in the database, if any.
    pub(crate) fn saved_token(&self) -> Option<&SecretString> {
        self.saved.as_ref()
    }

    /// Carries a session's decision to stop using [`DEV_TOKEN_ENV`].
    pub(crate) fn set_ignore_env(&mut self, ignore: bool) {
        self.ignore_env = ignore;
    }

    /// Marks the currently effective token as rejected.
    ///
    /// [`AuthOrigin::Environment`] tokens are ignored for the rest of this
    /// session so a saved credential can still be used. [`AuthOrigin::Saved`]
    /// tokens are cleared from memory; the caller must delete the stored token
    /// with [`TokenStore::delete`] only when this returns [`AuthOrigin::Saved`].
    pub(crate) fn reject_effective(&mut self) -> Option<AuthOrigin> {
        let origin = self.origin()?;
        match origin {
            AuthOrigin::Environment => self.ignore_env = true,
            AuthOrigin::Saved => self.saved = None,
        }
        Some(origin)
    }
}

/// Wi-Fi lease name held for the whole device-flow request sequence.
const DEVICE_AUTH_LEASE: &str = "device-auth";

/// Consecutive failed polls tolerated before the job reports a failure.
const MAX_CONSECUTIVE_POLL_ERRORS: u32 = 8;

/// One report from [`DeviceFlowJob`], for whoever owns the sign-in.
#[derive(Debug, Clone)]
pub(crate) enum DeviceFlowReport {
    /// GitHub issued a code; show it to the user until `expires_at`.
    Started {
        user_code: String,
        verification_uri: String,
        expires_at: SystemTime,
    },
    /// The user authorized and the token was saved.
    Approved { token: SecretString },
    /// The code expired before the user authorized.
    Expired,
    /// The flow could not complete; carries a message for the user.
    Failed(String),
}

/// The GitHub device-flow job, shared by the device screen and other owners.
///
/// Reports through the caller's sink rather than [`crate::view::Event`]s so a
/// non-view owner (the Companion API session) can observe the same flow without
/// a view tree. The job saves the token in the database itself on approval.
pub(crate) struct DeviceFlowJob;

impl DeviceFlowJob {
    /// Starts the initiate-then-poll flow as one [`Job`].
    ///
    /// Holds the [`DEVICE_AUTH_LEASE`] Wi-Fi lease for the whole sequence, as
    /// both halves talk to GitHub.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(crate) fn spawn(
        client: GithubClient,
        store: TokenStore,
        wifi_session: Arc<WifiSession>,
        cancel: CancellationToken,
        mut report: impl FnMut(DeviceFlowReport) + Send + 'static,
    ) -> Job<()> {
        Job::with_token(cancel, move |job_cancel| async move {
            let _wifi = match wifi_session.acquire(DEVICE_AUTH_LEASE).await {
                Ok(lease) => lease,
                Err(error) => {
                    tracing::warn!(error = %error, "device flow could not acquire Wi-Fi");
                    report(DeviceFlowReport::Failed(error.to_string()));
                    return;
                }
            };
            run_flow(&client, &store, &job_cancel, &mut report).await;
        })
    }
}

/// The GitHub calls the flow needs, split out so tests can drive the loop
/// without a network.
trait DeviceFlowApi {
    fn initiate(&self) -> impl Future<Output = Result<DeviceCodeResponse, String>> + Send;
    fn poll(
        &self,
        device_code: &str,
    ) -> impl Future<Output = Result<TokenPollResult, String>> + Send;
}

impl DeviceFlowApi for GithubClient {
    async fn initiate(&self) -> Result<DeviceCodeResponse, String> {
        self.initiate_device_flow()
            .await
            .map_err(|error| error.to_string())
    }

    async fn poll(&self, device_code: &str) -> Result<TokenPollResult, String> {
        self.poll_device_token(device_code)
            .await
            .map_err(|error| error.to_string())
    }
}

/// Initiates and polls, reporting each state and saving the token on approval.
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
async fn run_flow(
    api: &impl DeviceFlowApi,
    store: &TokenStore,
    cancel: &CancellationToken,
    report: &mut impl FnMut(DeviceFlowReport),
) {
    let response = tokio::select! {
        () = cancel.cancelled() => return,
        response = api.initiate() => match response {
            Ok(response) => response,
            Err(error) => {
                tracing::error!(error = %error, "Device flow initiation failed");
                report(DeviceFlowReport::Failed(error));
                return;
            }
        },
    };

    let DeviceCodeResponse {
        device_code,
        user_code,
        verification_uri,
        expires_in,
        interval,
    } = response;
    let mut interval = Duration::from_secs(interval);
    let mut poll_errors = 0u32;

    report(DeviceFlowReport::Started {
        user_code,
        verification_uri,
        expires_at: SystemTime::now() + Duration::from_secs(expires_in),
    });

    loop {
        sleep_until_cancelled(cancel, interval).await;
        if cancel.is_cancelled() {
            tracing::info!("Device flow polling cancelled");
            return;
        }

        let poll = tokio::select! {
            () = cancel.cancelled() => return,
            poll = api.poll(&device_code) => poll,
        };
        match poll {
            Ok(TokenPollResult::Pending) => {
                poll_errors = 0;
                tracing::debug!("Authorization pending, continuing to poll");
            }
            Ok(TokenPollResult::SlowDown) => {
                poll_errors = 0;
                interval += Duration::from_secs(5);
                tracing::debug!(interval_secs = interval.as_secs(), "Slowing down poll");
            }
            Ok(TokenPollResult::Complete(token)) => {
                tracing::info!("Device flow authorization complete");
                match store.save(&token).await {
                    Ok(()) => report(DeviceFlowReport::Approved { token }),
                    Err(error) => {
                        tracing::error!(error = %error, "Failed to save GitHub token");
                        report(DeviceFlowReport::Failed(error));
                    }
                }
                return;
            }
            Ok(TokenPollResult::Expired) => {
                tracing::warn!("Device flow code expired");
                report(DeviceFlowReport::Expired);
                return;
            }
            Ok(TokenPollResult::Cancelled) => {
                tracing::info!("Device flow cancelled by user on GitHub");
                report(DeviceFlowReport::Failed(crate::fl!(
                    "device-auth-cancelled-on-github"
                )));
                return;
            }
            Err(error) => {
                poll_errors += 1;
                if poll_errors > MAX_CONSECUTIVE_POLL_ERRORS {
                    tracing::error!(error = %error, "Device flow poll error");
                    report(DeviceFlowReport::Failed(error));
                    return;
                }
                tracing::warn!(
                    error = %error,
                    attempt = poll_errors,
                    "Device flow poll error, retrying"
                );
                interval = interval.saturating_add(Duration::from_secs(2));
            }
        }
    }
}

/// Waits for `duration` unless the flow is cancelled first.
async fn sleep_until_cancelled(cancel: &CancellationToken, duration: Duration) {
    tokio::select! {
        () = tokio::time::sleep(duration) => {}
        () = cancel.cancelled() => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::encryption::Encryption;
    use secrecy::ExposeSecret;

    async fn test_db() -> Database {
        let mut db = Database::new(":memory:").await.unwrap();
        db.init_for_test(0).await.unwrap();
        db
    }

    #[test]
    #[cfg(debug_assertions)]
    fn token_from_env_var_returns_set_value() {
        let token = token_from_env_var(Ok("env-token".to_owned())).expect("token");
        assert_eq!(token.expose_secret(), "env-token");
    }

    #[test]
    #[cfg(debug_assertions)]
    fn token_from_env_var_rejects_empty_or_whitespace() {
        let empty = token_from_env_var(Ok(String::new()));
        assert!(
            empty.is_none(),
            "an empty token must be rejected: {empty:?}"
        );
        let whitespace = token_from_env_var(Ok("   ".to_owned()));
        assert!(
            whitespace.is_none(),
            "a whitespace-only token must be rejected: {whitespace:?}"
        );
    }

    #[test]
    #[cfg(debug_assertions)]
    fn token_from_env_var_returns_none_when_unset() {
        assert!(token_from_env_var(Err(std::env::VarError::NotPresent)).is_none());
    }

    #[test]
    fn resolve_auth_prefers_env_over_saved_token() {
        let auth = ResolvedAuth::from_parts(
            Some(SecretString::from("file-token".to_owned())),
            Some(SecretString::from("env-token".to_owned())),
        );

        assert_eq!(auth.origin(), Some(AuthOrigin::Environment));
        assert_eq!(
            auth.effective().expect("token").expose_secret(),
            "env-token"
        );
    }

    #[test]
    fn resolve_auth_falls_back_to_saved_token() {
        let auth =
            ResolvedAuth::from_parts(Some(SecretString::from("file-token".to_owned())), None);

        assert_eq!(auth.origin(), Some(AuthOrigin::Saved));
        assert_eq!(
            auth.effective().expect("token").expose_secret(),
            "file-token"
        );
    }

    #[test]
    fn reject_env_token_keeps_saved_credential() {
        let mut auth = ResolvedAuth::from_parts(
            Some(SecretString::from("file-token".to_owned())),
            Some(SecretString::from("env-token".to_owned())),
        );

        assert_eq!(auth.reject_effective(), Some(AuthOrigin::Environment));
        assert_eq!(auth.origin(), Some(AuthOrigin::Saved));
        assert_eq!(
            auth.effective().expect("token").expose_secret(),
            "file-token"
        );
    }

    #[test]
    fn reject_env_token_without_saved_credential_leaves_none() {
        let mut auth =
            ResolvedAuth::from_parts(None, Some(SecretString::from("env-token".to_owned())));

        assert_eq!(auth.reject_effective(), Some(AuthOrigin::Environment));
        assert_eq!(auth.origin(), None);
        assert!(auth.effective().is_none());
    }

    #[tokio::test]
    async fn reject_saved_token_clears_memory_only() {
        let db = test_db().await;
        let store = TokenStore::new(&db, &Encryption::development());
        store
            .save(&SecretString::from("file-token".to_owned()))
            .await
            .unwrap();

        let mut auth =
            ResolvedAuth::from_parts(Some(SecretString::from("file-token".to_owned())), None);

        assert_eq!(auth.reject_effective(), Some(AuthOrigin::Saved));
        assert!(auth.effective().is_none());
        assert!(
            store
                .load()
                .await
                .expect("load")
                .is_some_and(|token| token.expose_secret() == "file-token")
        );
    }

    async fn pool_without_token_table() -> Database {
        let db = test_db().await;
        sqlx::query("DROP TABLE github_token")
            .execute(db.pool())
            .await
            .expect("drop github_token");
        db
    }

    #[tokio::test]
    async fn load_with_env_token_ignores_saved_token_read_error() {
        let db = pool_without_token_table().await;
        let store = TokenStore::new(&db, &Encryption::development());
        let auth =
            ResolvedAuth::load_with(&store, Some(SecretString::from("env-token".to_owned())))
                .await
                .expect("load");

        assert_eq!(auth.origin(), Some(AuthOrigin::Environment));
        assert_eq!(
            auth.effective().expect("token").expose_secret(),
            "env-token"
        );
    }

    #[tokio::test]
    async fn load_without_env_token_preserves_saved_token_read_error() {
        let db = pool_without_token_table().await;
        let store = TokenStore::new(&db, &Encryption::development());
        assert!(ResolvedAuth::load_with(&store, None).await.is_err());
    }

    struct ApprovalApi {
        token: SecretString,
    }

    impl DeviceFlowApi for ApprovalApi {
        async fn initiate(&self) -> Result<DeviceCodeResponse, String> {
            Ok(DeviceCodeResponse {
                device_code: "device-code".to_owned(),
                user_code: "WDJB-MJHT".to_owned(),
                verification_uri: "https://github.com/login/device".to_owned(),
                expires_in: 900,
                interval: 0,
            })
        }

        fn poll(
            &self,
            _device_code: &str,
        ) -> impl Future<Output = Result<TokenPollResult, String>> + Send {
            let token = self.token.clone();
            async move { Ok(TokenPollResult::Complete(token)) }
        }
    }

    #[tokio::test]
    async fn approval_saves_the_token_and_reports_approved() {
        let db = test_db().await;
        let store = TokenStore::new(&db, &Encryption::development());
        let api = ApprovalApi {
            token: SecretString::from("gho_approved".to_owned()),
        };
        let cancel = CancellationToken::new();
        let mut reports = Vec::new();

        run_flow(&api, &store, &cancel, &mut |report| reports.push(report)).await;

        assert!(matches!(
            reports.first(),
            Some(DeviceFlowReport::Started {
                user_code,
                expires_at,
                ..
            }) if user_code == "WDJB-MJHT" && *expires_at > SystemTime::now()
        ));
        assert!(matches!(
            reports.last(),
            Some(DeviceFlowReport::Approved { token })
                if token.expose_secret() == "gho_approved"
        ));
        assert!(
            store
                .load()
                .await
                .expect("load")
                .is_some_and(|token| token.expose_secret() == "gho_approved")
        );
    }
}
