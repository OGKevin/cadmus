use cadmus_http::{HttpError, reqwest_error};
use chrono::{DateTime, Utc};
use secrecy::SecretString;
use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum GithubError {
    #[error(transparent)]
    Http(#[from] HttpError),
    #[error(transparent)]
    Request(#[from] crate::github::GithubRequestError),
    #[error("GitHub API error: {0}")]
    Api(String),
}

/// Error returned when a GitHub token lacks required OAuth scopes.
///
/// OAuth scopes are required for certain GitHub API operations. When a token
/// doesn't have the necessary scopes, this error indicates which ones are missing.
///
/// # Example
///
/// ```
/// use cadmus_core::github::ScopeError;
///
/// let missing = vec!["public_repo".to_string(), "repo_deployment".to_string()];
/// let error = ScopeError::new(missing);
/// eprintln!("Missing scopes: {}", error);
/// ```
#[derive(Debug, Clone)]
pub struct ScopeError {
    missing: Vec<String>,
}

impl ScopeError {
    /// Creates a new scope error with the given list of missing scopes.
    pub fn new(missing: Vec<String>) -> Self {
        ScopeError { missing }
    }

    /// Returns a reference to the list of missing scopes.
    pub fn missing_scopes(&self) -> &[String] {
        &self.missing
    }
}

impl std::fmt::Display for ScopeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "GitHub token missing required scopes: {}",
            self.missing.join(", ")
        )
    }
}

impl std::error::Error for ScopeError {}

/// Error returned by [`crate::github::GithubClient::verify_token_scopes`].
///
/// Distinguishes between a transport/HTTP failure during the scope check and a
/// token that was accepted by GitHub but is missing required OAuth scopes.
#[derive(Debug, thiserror::Error)]
pub enum VerifyScopesError {
    /// The HTTP request to GitHub failed (network error or non-2xx status).
    #[error("scope check request failed: {0}")]
    Request(#[from] reqwest::Error),

    /// The HTTP request failed in middleware that did not carry a reqwest error.
    #[error("scope check request failed: {0}")]
    Transport(String),

    /// GitHub returned a non-success status for the scope check.
    #[error("scope check request failed: HTTP {status}")]
    HttpStatus { status: http::StatusCode },

    /// The token was accepted but lacks one or more required OAuth scopes.
    #[error(transparent)]
    InsufficientScopes(#[from] ScopeError),
}

impl From<reqwest_middleware::Error> for VerifyScopesError {
    fn from(error: reqwest_middleware::Error) -> Self {
        match reqwest_error(error) {
            Ok(error) => Self::Request(error),
            Err(message) => Self::Transport(message),
        }
    }
}

// ── GitHub REST API response types ───────────────────────────────────────────

#[derive(Debug, Deserialize)]
pub(crate) struct PullRequest {
    pub number: u32,
    pub title: String,
    #[serde(default)]
    pub user: Option<PrUser>,
    #[serde(default)]
    pub draft: bool,
    pub head: PrHead,
    pub base: PrBase,
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub body: Option<String>,
    pub html_url: String,
    pub state: String,
    #[serde(default)]
    pub merged_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PrUser {
    pub login: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PrHead {
    pub sha: String,
    #[serde(default)]
    pub repo: Option<PrRepo>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PrBase {
    #[serde(default)]
    pub repo: Option<PrRepo>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PrRepo {
    pub full_name: String,
}

/// One page of open Pull requests, plus whether GitHub has another page.
pub(crate) struct PullRequestPage {
    pub pull_requests: Vec<PullRequest>,
    pub has_more: bool,
}

/// Where a Pull request sits in its lifecycle, as the device reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PullRequestState {
    Open,
    Closed,
    Merged,
}

impl PullRequest {
    pub(crate) fn author(&self) -> &str {
        self.user.as_ref().map_or("", |user| user.login.as_str())
    }

    /// The head repository differs from the base repository.
    pub(crate) fn is_fork(&self) -> bool {
        self.head.repo.as_ref().map(|repo| repo.full_name.as_str())
            != self.base.repo.as_ref().map(|repo| repo.full_name.as_str())
    }

    pub(crate) fn state(&self) -> PullRequestState {
        if self.merged_at.is_some() {
            PullRequestState::Merged
        } else if self.state == "open" {
            PullRequestState::Open
        } else {
            PullRequestState::Closed
        }
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct WorkflowRunsResponse {
    pub workflow_runs: Vec<WorkflowRun>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct WorkflowRun {
    pub name: String,
    pub id: u64,
    pub status: String,
    #[serde(default)]
    pub conclusion: Option<String>,
    #[serde(default)]
    pub head_sha: Option<String>,
}

/// A page of workflow runs carrying the commit and completion time the Build
/// status needs. Kept apart from [`WorkflowRun`] so the OTA download path keeps
/// its minimal projection.
#[derive(Debug, Deserialize)]
pub(crate) struct BuildRunsResponse {
    pub workflow_runs: Vec<BuildRun>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct BuildRun {
    pub name: String,
    pub id: u64,
    pub status: String,
    #[serde(default)]
    pub head_sha: Option<String>,
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub head_commit: Option<BuildCommit>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct BuildCommit {
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct WorkflowJobsResponse {
    pub jobs: Vec<WorkflowJob>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct WorkflowJob {
    pub name: String,
    pub status: String,
    #[serde(default)]
    pub conclusion: Option<String>,
    #[serde(default)]
    pub started_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub completed_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub steps: Vec<WorkflowStep>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct WorkflowStep {
    pub status: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Repository {
    pub default_branch: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ArtifactsResponse {
    pub artifacts: Vec<Artifact>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Artifact {
    pub name: String,
    pub id: u64,
    pub size_in_bytes: u64,
    #[serde(default)]
    pub expired: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Release {
    pub tag_name: String,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
}

// ── Device flow types ─────────────────────────────────────────────────────────

/// Response from the GitHub device code endpoint.
///
/// Contains the codes to display to the user and the polling parameters.
#[derive(Debug, Deserialize)]
pub struct DeviceCodeResponse {
    /// Opaque code passed back to the poll endpoint — do not display to the user.
    pub device_code: String,
    /// Short code the user types at `verification_uri` (e.g. `WDJB-MJHT`).
    pub user_code: String,
    /// URL the user must visit to authorize (always `https://github.com/login/device`).
    pub verification_uri: String,
    /// Seconds until both codes expire (default 900 = 15 minutes).
    pub expires_in: u64,
    /// Minimum seconds to wait between poll attempts.
    pub interval: u64,
}

/// Result of a single poll attempt during device flow.
#[derive(Debug)]
pub enum TokenPollResult {
    /// User has not yet authorized — keep polling after `interval` seconds.
    Pending,
    /// GitHub is being polled too fast — caller must add 5 s to the poll interval.
    SlowDown,
    /// User authorized successfully; token is ready to use.
    Complete(SecretString),
    /// The device code expired before the user authorized.
    Expired,
    /// User explicitly cancelled the authorization on GitHub.
    Cancelled,
}

#[derive(Debug, Deserialize)]
pub(crate) struct AccessTokenResponse {
    pub access_token: Option<String>,
    pub error: Option<String>,
}

// ── OTA progress ──────────────────────────────────────────────────────────────

/// Progress states during an OTA download operation.
#[derive(Debug, Clone)]
pub enum OtaProgress {
    /// Verifying the pull request exists and fetching its metadata.
    CheckingPr,
    /// Searching for the latest successful build on the default branch.
    FindingLatestBuild,
    /// Searching for the associated GitHub Actions workflow run.
    FindingWorkflow,
    /// Actively downloading the artifact with optional progress tracking.
    DownloadingArtifact { downloaded: u64, total: u64 },
    /// Decoding the xz payload and re-compressing it into `KoboRoot.tgz`.
    ///
    /// `done` and `total` count compressed (xz) bytes consumed and in the payload.
    Decompressing { done: u64, total: u64 },
    /// Download completed successfully.
    Complete,
}
