use super::xz::{self, XzSource};
use crate::github::types::{
    Artifact, ArtifactsResponse, Release, ReleaseAsset, WorkflowRun, WorkflowRunsResponse,
};
use crate::github::{GithubClient, OtaProgress};
use crate::version::{GitVersion, VersionComparison, get_current_version};
use async_zip::base::read1::ZipFileReader;
use async_zip::base::read1::seek::ZipArchiveReader;
use async_zip::error::ZipError;
use async_zip::spec::constructs::CDR;
use cadmus_http::{CancelFlag, CancelFunc, ChunkedDownloadError, reqwest_error};
use futures_lite::io::{AsyncBufRead, AsyncRead, AsyncReadExt, AsyncSeek, Cursor};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use std::io::{Error, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio_util::compat::TokioAsyncReadCompatExt;

#[cfg(test)]
use std::cell::{Cell, RefCell};

#[cfg(all(not(test), not(feature = "emulator")))]
use crate::settings::INTERNAL_CARD_ROOT;

/// Downloads and deploys OTA updates from GitHub.
///
/// Delegates all HTTP communication to [`GithubClient`] and focuses solely on
/// the OTA-specific workflow: finding artifacts, chunked downloading, ZIP
/// extraction, and deploying `KoboRoot.tgz` to the Kobo device.
pub struct OtaClient {
    github: GithubClient,
    tmp_dir: PathBuf,
    install_dir: PathBuf,
}

/// Indicates where artifacts were expected but not found.
#[derive(Debug, Clone)]
pub enum ArtifactSource {
    /// No artifacts found for a specific pull request
    PullRequest(u32),
    /// No artifacts found for the default branch
    DefaultBranch,
    /// No artifact matching the expected name pattern in a workflow run
    WorkflowRun(String),
    /// No release asset found with the expected name
    ReleaseAsset(String),
}

impl std::fmt::Display for ArtifactSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ArtifactSource::PullRequest(pr) => write!(f, "No build artifacts found for PR #{}", pr),
            ArtifactSource::DefaultBranch => {
                write!(f, "No build artifacts found for default branch")
            }
            ArtifactSource::WorkflowRun(pattern) => {
                write!(
                    f,
                    "No artifact matching '{}' found in workflow run",
                    pattern
                )
            }
            ArtifactSource::ReleaseAsset(name) => write!(f, "No release asset '{}' found", name),
        }
    }
}

/// The exact Build or release an install request names.
#[derive(Debug, Clone, Copy)]
pub(crate) enum InstallTarget<'a> {
    /// The confirmed workflow run of a pull request.
    PullRequestBuild { number: u32, run_id: u64 },
    /// The confirmed workflow run of the default branch.
    MainBranchBuild { run_id: u64, head_sha: &'a str },
    /// A release tag.
    StableRelease { tag: &'a str },
}

/// What a [`DownloadPlan`] fetches.
enum DownloadAsset {
    /// A CI artifact ZIP, fetched by id.
    Artifact { id: u64 },
    /// A release asset at its public URL.
    ReleaseAsset { url: String },
}

/// One resolved OTA download: the asset, its payload size, and the space it
/// needs before and while it is written.
///
/// [`OtaClient::prepare_download`] resolves this once for both the pre-download
/// check and the download itself, so the two cannot disagree about the format
/// or the temporary bytes.
pub(crate) struct DownloadPlan {
    asset: DownloadAsset,
    format: PayloadFormat,
    size: u64,
    /// Bytes written under `tmp_dir`; zero for an in-memory download.
    tmp_bytes: u64,
    /// Whether the payload stays in RAM instead of being written to `tmp_dir`.
    in_memory: bool,
    /// Path the payload is written to when it is not kept in memory.
    download_path: PathBuf,
}

/// Error types that can occur during OTA operations.
#[derive(thiserror::Error, Debug)]
pub enum OtaError {
    /// GitHub API returned an error response
    #[error("GitHub API error: {0}")]
    Api(String),

    /// HTTP request failed during communication with GitHub
    #[error("HTTP request error: {0}")]
    Request(#[from] reqwest::Error),

    /// The specified pull request number was not found in the repository
    #[error("PR #{0} not found")]
    PrNotFound(u32),

    /// No build artifacts found for the specified source
    #[error("{0}")]
    ArtifactsNotFound(ArtifactSource),

    /// GitHub token was not provided
    #[error("GitHub token not configured")]
    NoToken,

    /// GitHub token is invalid or has been revoked — re-authentication required
    #[error("GitHub token is invalid or revoked")]
    Unauthorized,

    /// GitHub token is missing one or more required OAuth scopes
    ///
    /// The token was accepted by GitHub but lacks the permissions needed for
    /// OTA operations. Re-authentication with the correct scopes is required.
    #[error(transparent)]
    InsufficientScopes(#[from] crate::github::ScopeError),

    /// A filesystem does not have enough free space for the update
    #[error(
        "Insufficient disk space on {}: need {required_mb}MB, have {available_mb}MB",
        path.display()
    )]
    InsufficientSpace {
        /// Directory whose filesystem is too full
        path: PathBuf,
        /// Space the step needs there, including headroom, rounded up to whole megabytes
        required_mb: u64,
        /// Space available there, rounded down to whole megabytes
        available_mb: u64,
    },

    /// File system I/O operation failed
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// System-level error from nix library
    #[error("System error: {0}")]
    Nix(#[from] nix::errno::Errno),

    /// TLS/SSL configuration failed when setting up HTTPS client
    #[error("TLS configuration error: {0}")]
    TlsConfig(String),

    /// Failed to extract files from ZIP archive
    #[error("ZIP extraction error: {0}")]
    ZipError(String),

    /// Deployment process failed after successful download
    #[error("Deployment error: {0}")]
    DeploymentError(String),

    /// Failed to parse version string
    #[error(transparent)]
    VersionParse(#[from] crate::version::VersionError),

    /// OTA download or deploy was cancelled by the user
    #[error("OTA download cancelled")]
    Cancelled,

    /// The xz payload is corrupt, fails its integrity check or exceeds the
    /// decoder memory limit
    #[error("Decompression error: {0}")]
    Decompress(String),
}

/// Result of committing `KoboRoot.tgz` to the deploy path.
///
/// Rename publishes the bundle to Nickel. A later parent-directory sync
/// failure does not undo that publication, so callers must treat
/// [`DeployOutcome::CommittedNotDurable`] as a successful install and still
/// schedule reboot.
#[derive(Debug)]
pub enum DeployOutcome {
    /// The bundle is at this path and the parent directory was synced.
    Durable(PathBuf),
    /// The bundle was renamed into place, but the parent directory could not
    /// be synced. The new file is visible to Nickel; durability is not
    /// guaranteed across a crash before the next successful directory sync.
    CommittedNotDurable {
        /// Path of the published bundle.
        path: PathBuf,
        /// Error returned by the parent-directory sync.
        error: OtaError,
    },
}

impl DeployOutcome {
    /// Returns the path where the bundle was published.
    pub fn path(&self) -> &Path {
        match self {
            Self::Durable(path) | Self::CommittedNotDurable { path, .. } => path,
        }
    }

    /// Consumes the outcome and returns the published path.
    pub fn into_path(self) -> PathBuf {
        match self {
            Self::Durable(path) | Self::CommittedNotDurable { path, .. } => path,
        }
    }
}

/// Where a downloaded OTA payload lives before it is deployed.
///
/// Build artifacts ship as a ZIP wrapping `KoboRoot.tgz`. When the archive fits
/// in RAM it is buffered whole ([`Self::InMemory`]) so the ZIP never touches
/// flash; otherwise it is downloaded to `tmp_dir` and streamed from disk
/// ([`Self::Zipped`]). Stable releases ship a bare `KoboRoot.tgz` and are always
/// on disk ([`Self::Bundle`]). Newer builds and releases also ship an xz copy
/// ([`Self::Xz`]) that is decoded into `KoboRoot.tgz` on the device.
#[derive(Debug)]
pub enum DownloadedArtifact {
    /// The artifact ZIP, held entirely in memory.
    InMemory(Vec<u8>),
    /// Path to the artifact ZIP on disk, used when it does not fit in RAM.
    Zipped(PathBuf),
    /// Path to a bare `KoboRoot.tgz` release asset.
    Bundle(PathBuf),
    /// An xz copy of the bundle, decoded and re-compressed during deploy.
    Xz(XzSource),
}

impl From<crate::runtime::Cancelled> for OtaError {
    fn from(_: crate::runtime::Cancelled) -> Self {
        OtaError::Cancelled
    }
}

impl From<ChunkedDownloadError> for OtaError {
    fn from(e: ChunkedDownloadError) -> Self {
        match e {
            ChunkedDownloadError::Cancelled => OtaError::Cancelled,
            ChunkedDownloadError::Request(r) if r.status().is_some() => api_error(r),
            ChunkedDownloadError::RetryLater { error, .. } => api_error(error),
            ChunkedDownloadError::Request(r) => OtaError::Request(r),
            ChunkedDownloadError::Failed(message) => OtaError::Api(message),
            ChunkedDownloadError::Io(e) => OtaError::Io(e),
        }
    }
}

impl From<reqwest_middleware::Error> for OtaError {
    fn from(error: reqwest_middleware::Error) -> Self {
        match reqwest_error(error) {
            Ok(error) => Self::Request(error),
            Err(message) => Self::Api(message),
        }
    }
}

impl From<crate::github::GithubRequestError> for OtaError {
    fn from(error: crate::github::GithubRequestError) -> Self {
        match error {
            crate::github::GithubRequestError::Middleware(error) => Self::from(error),
            crate::github::GithubRequestError::Message(message) => Self::Api(message),
        }
    }
}

impl From<serde_json::Error> for OtaError {
    fn from(error: serde_json::Error) -> Self {
        Self::Api(error.to_string())
    }
}

impl OtaClient {
    /// Creates a new OTA client wrapping the provided GitHub client.
    ///
    /// `install_dir` is the Cadmus install directory. Its bundled files are
    /// removed before the reboot that unpacks an update, so the space they
    /// occupy counts as free when checking that an update fits.
    ///
    /// # Errors
    ///
    /// Returns `OtaError::TlsConfig` if the underlying HTTP client fails to build.
    pub fn new(github: GithubClient, tmp_dir: PathBuf, install_dir: PathBuf) -> Self {
        Self {
            github,
            tmp_dir,
            install_dir,
        }
    }

    /// Downloads the build artifact from a GitHub pull request.
    ///
    /// This performs the complete download workflow:
    /// 1. Fetches PR metadata to get the commit SHA
    /// 2. Finds the associated "Cargo" workflow run
    /// 3. Locates the `cadmus-kobo-xz-pr*` artifact, falling back to `cadmus-kobo-pr*`
    /// 4. Verifies the artifact fits on the temp and deploy filesystems
    /// 5. Downloads the artifact ZIP file to `tmp_dir/cadmus-ota-{pr_number}.zip`
    ///
    /// GitHub authentication is required for this operation.
    ///
    /// # Arguments
    ///
    /// * `pr_number` - The pull request number from ogkevin/cadmus repository
    /// * `progress_callback` - Function called with progress updates during download
    ///
    /// # Returns
    ///
    /// The downloaded artifact, buffered in memory when it fits.
    ///
    /// # Errors
    ///
    /// * `OtaError::InsufficientSpace` - The temp or deploy filesystem cannot hold the artifact
    /// * `OtaError::NoToken` - GitHub token not configured
    /// * `OtaError::PrNotFound` - PR number doesn't exist in repository
    /// * `OtaError::ArtifactsNotFound` - No matching build artifacts found for the PR
    /// * `OtaError::Api` - GitHub API request failed
    /// * `OtaError::Request` - Network communication failed
    /// * `OtaError::Io` - Failed to write the streaming-fallback file to disk
    pub async fn download_pr_artifact<F>(
        &self,
        pr_number: u32,
        mut progress_callback: F,
        should_cancel: Option<&CancelFlag>,
    ) -> Result<DownloadedArtifact, OtaError>
    where
        F: FnMut(OtaProgress),
    {
        if should_cancel.is_some_and(CancelFlag::is_cancelled) {
            return Err(OtaError::Cancelled);
        }

        verify_scopes(&self.github).await?;

        progress_callback(OtaProgress::CheckingPr);
        tracing::info!(pr_number, "Starting PR build download");
        tracing::debug!(pr_number, "Checking PR");

        tracing::debug!(pr_number, "Fetching PR");

        let pr = match self.github.pull_request(pr_number).await {
            Ok(pr) => pr,
            Err(error) => {
                tracing::error!(pr_number, status = ?error.status_code(), error = %error, "PR fetch failed");
                return Err(
                    if error.status_code() == Some(http::StatusCode::UNAUTHORIZED) {
                        OtaError::Unauthorized
                    } else {
                        OtaError::PrNotFound(pr_number)
                    },
                );
            }
        };
        let head_sha = pr.head.sha;
        tracing::debug!(pr_number, head_sha = %head_sha, "Retrieved PR head SHA");

        progress_callback(OtaProgress::FindingWorkflow);
        tracing::debug!(head_sha = %head_sha, "Finding workflow runs");

        let runs_url = self.github.repo_url(&format!(
            "/actions/runs?head_sha={head_sha}&event=pull_request"
        ));
        tracing::debug!(url = %runs_url, "Fetching workflow runs");

        let runs: WorkflowRunsResponse = self
            .github
            .api_get(&runs_url)
            .send().await?
            .error_for_status()
            .map_err(|e| {
                tracing::error!(head_sha = %head_sha, status = ?e.status_code(), error = %e, "Workflow runs fetch failed");
                api_error(e)
            })?
            .json()?;

        tracing::debug!(count = runs.workflow_runs.len(), "Found workflow runs");

        if tracing::enabled!(tracing::Level::TRACE) {
            for (idx, run) in runs.workflow_runs.iter().enumerate() {
                tracing::trace!(
                    index = idx,
                    name = %run.name,
                    id = run.id,
                    status = %run.status,
                    conclusion = ?run.conclusion,
                    head_sha = ?run.head_sha,
                    candidate = is_ota_candidate_run(run),
                    "Workflow run"
                );
            }
        }

        let candidate_count = runs
            .workflow_runs
            .iter()
            .filter(|r| is_ota_candidate_run(r))
            .count();
        tracing::debug!(
            total = runs.workflow_runs.len(),
            candidates = candidate_count,
            "Filtered workflow runs to OTA candidates"
        );

        let prefixes = ArtifactPrefixes::for_pr(pr_number);

        let mut artifact = None;
        for run in runs
            .workflow_runs
            .iter()
            .filter(|r| is_ota_candidate_run(r))
        {
            tracing::debug!(
                run_id = run.id,
                status = %run.status,
                conclusion = ?run.conclusion,
                "Checking Cargo workflow run for artifacts"
            );
            match self.find_ota_artifact_in_run(run.id, &prefixes).await {
                Ok(found) => {
                    tracing::debug!(run_id = run.id, "Selected Cargo workflow run");
                    artifact = Some(found);
                    break;
                }
                Err(OtaError::ArtifactsNotFound(_)) => {
                    tracing::debug!(
                        run_id = run.id,
                        conclusion = ?run.conclusion,
                        "No matching artifact in run; trying next"
                    );
                }
                Err(e) => return Err(e),
            }
        }

        let (artifact, format) = artifact.ok_or_else(|| {
            tracing::error!(
                pr_number,
                head_sha = %head_sha,
                total_runs = runs.workflow_runs.len(),
                candidate_runs = candidate_count,
                cargo_runs = ?cargo_run_summaries(&runs.workflow_runs),
                "No Cargo workflow run with matching artifacts found"
            );
            OtaError::ArtifactsNotFound(ArtifactSource::PullRequest(pr_number))
        })?;

        tracing::debug!(
            name = %artifact.name,
            id = artifact.id,
            size_bytes = artifact.size_in_bytes,
            "Found artifact"
        );

        let download_path = self.tmp_dir.join(format!("cadmus-ota-{}.zip", pr_number));
        let plan = self
            .prepare_artifact_download(artifact, format, download_path)
            .await?;
        let artifact = self
            .download_planned(plan, &mut progress_callback, should_cancel)
            .await?;

        progress_callback(OtaProgress::Complete);

        tracing::info!(pr_number, "PR build download completed");
        Ok(artifact)
    }

    /// Downloads the build artifact of one exact Pull request workflow run.
    ///
    /// The run id was confirmed by the caller. Only that run's artifacts are
    /// listed, so a newer run of the same Pull request can never replace it.
    ///
    /// # Errors
    ///
    /// * `OtaError::InsufficientSpace` - The temp or deploy filesystem cannot hold the artifact
    /// * `OtaError::ArtifactsNotFound` - The run's artifact is missing or expired
    /// * `OtaError::Unauthorized` - The GitHub token is invalid or revoked
    /// * `OtaError::Api` - GitHub API request failed
    /// * `OtaError::Request` - Network communication failed
    /// * `OtaError::Io` - Failed to write the streaming-fallback file to disk
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub async fn download_pull_request_build_artifact<F>(
        &self,
        pr_number: u32,
        run_id: u64,
        head_sha: &str,
        mut progress_callback: F,
        should_cancel: Option<&CancelFlag>,
    ) -> Result<DownloadedArtifact, OtaError>
    where
        F: FnMut(OtaProgress),
    {
        if should_cancel.is_some_and(CancelFlag::is_cancelled) {
            return Err(OtaError::Cancelled);
        }

        verify_scopes(&self.github).await?;

        progress_callback(OtaProgress::FindingWorkflow);
        tracing::info!(
            pr_number,
            run_id,
            head_sha,
            "Starting exact Pull request build download"
        );

        let plan = self
            .prepare_download(InstallTarget::PullRequestBuild {
                number: pr_number,
                run_id,
            })
            .await?;

        let artifact = self
            .download_planned(plan, &mut progress_callback, should_cancel)
            .await?;

        progress_callback(OtaProgress::Complete);

        tracing::info!(pr_number, run_id, "Pull request build download completed");
        Ok(artifact)
    }

    /// Downloads the build artifact of one exact default-branch workflow run.
    ///
    /// The run id and head commit were confirmed by the caller. Only that run's
    /// artifacts are listed and the artifact prefix comes from `head_sha`, so a
    /// later run on the default branch can never replace it.
    ///
    /// # Errors
    ///
    /// * `OtaError::InsufficientSpace` - The temp or deploy filesystem cannot hold the artifact
    /// * `OtaError::ArtifactsNotFound` - The run's artifact is missing or expired
    /// * `OtaError::Unauthorized` - The GitHub token is invalid or revoked
    /// * `OtaError::Api` - GitHub API request failed
    /// * `OtaError::Request` - Network communication failed
    /// * `OtaError::Io` - Failed to write the streaming-fallback file to disk
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub async fn download_main_branch_build_artifact<F>(
        &self,
        run_id: u64,
        head_sha: &str,
        mut progress_callback: F,
        should_cancel: Option<&CancelFlag>,
    ) -> Result<DownloadedArtifact, OtaError>
    where
        F: FnMut(OtaProgress),
    {
        if should_cancel.is_some_and(CancelFlag::is_cancelled) {
            return Err(OtaError::Cancelled);
        }

        verify_scopes(&self.github).await?;

        progress_callback(OtaProgress::FindingWorkflow);
        tracing::info!(
            run_id,
            head_sha,
            "Starting exact Main branch build download"
        );

        let plan = self
            .prepare_download(InstallTarget::MainBranchBuild { run_id, head_sha })
            .await?;

        let artifact = self
            .download_planned(plan, &mut progress_callback, should_cancel)
            .await?;

        progress_callback(OtaProgress::Complete);

        tracing::info!(run_id, "Main branch build download completed");
        Ok(artifact)
    }

    /// Confirms an install target exists and its payload fits both filesystems.
    ///
    /// Resolves the same [`DownloadPlan`] the download consumes, but touches
    /// no file: [`Self::find_ota_artifact_in_run`] filters expired artifacts
    /// and a missing release asset fails the same way.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(crate) async fn check_install_target(
        &self,
        target: InstallTarget<'_>,
    ) -> Result<(), OtaError> {
        self.prepare_download(target).await.map(|_| ())
    }

    /// Resolves the artifact or release asset a target names and the space it
    /// needs, then verifies both filesystems can hold it.
    ///
    /// Both the install preflight and the download use this, so the artifact
    /// selection, the memory decision and the space math cannot drift apart.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(crate) async fn prepare_download(
        &self,
        target: InstallTarget<'_>,
    ) -> Result<DownloadPlan, OtaError> {
        let plan = match target {
            InstallTarget::PullRequestBuild { number, run_id } => {
                let prefixes = ArtifactPrefixes::for_pr(number);
                let (artifact, format) = self
                    .find_ota_artifact_in_run(run_id, &prefixes)
                    .await
                    .map_err(|error| match error {
                        OtaError::ArtifactsNotFound(_) => {
                            OtaError::ArtifactsNotFound(ArtifactSource::PullRequest(number))
                        }
                        other => other,
                    })?;
                let download_path = self.tmp_dir.join(format!("cadmus-ota-{number}.zip"));
                self.artifact_plan(artifact, format, download_path)
            }
            InstallTarget::MainBranchBuild { run_id, head_sha } => {
                let short_sha = &head_sha[..7.min(head_sha.len())];
                let prefixes = ArtifactPrefixes::for_commit(short_sha);
                let (artifact, format) = self
                    .find_ota_artifact_in_run(run_id, &prefixes)
                    .await
                    .map_err(|error| match error {
                        OtaError::ArtifactsNotFound(_) => {
                            OtaError::ArtifactsNotFound(ArtifactSource::DefaultBranch)
                        }
                        other => other,
                    })?;
                let download_path = self.tmp_dir.join(format!("cadmus-ota-{short_sha}.zip"));
                self.artifact_plan(artifact, format, download_path)
            }
            InstallTarget::StableRelease { tag } => {
                let release = self.fetch_release_by_tag(tag).await?;
                return self.prepare_release_download(&release).await;
            }
        };
        self.ensure_space_for_download(plan.tmp_bytes, plan.size)
            .await?;
        Ok(plan)
    }

    /// Prepares a release's asset and verifies both filesystems can hold it.
    async fn prepare_release_download(&self, release: &Release) -> Result<DownloadPlan, OtaError> {
        let plan = self.release_plan(release)?;
        self.ensure_space_for_download(plan.tmp_bytes, plan.size)
            .await?;
        Ok(plan)
    }

    /// Prepares an already-selected artifact and verifies both filesystems.
    async fn prepare_artifact_download(
        &self,
        artifact: Artifact,
        format: PayloadFormat,
        download_path: PathBuf,
    ) -> Result<DownloadPlan, OtaError> {
        let plan = self.artifact_plan(artifact, format, download_path);
        self.ensure_space_for_download(plan.tmp_bytes, plan.size)
            .await?;
        Ok(plan)
    }

    /// Resolves a release's asset into a download plan without touching the
    /// filesystem.
    fn release_plan(&self, release: &Release) -> Result<DownloadPlan, OtaError> {
        let (asset, format) = select_release_asset(&release.assets).ok_or_else(|| {
            tracing::error!(
                target_asset = GZIP_RELEASE_ASSET,
                tag = %release.tag_name,
                "Asset not found in release"
            );
            OtaError::ArtifactsNotFound(ArtifactSource::ReleaseAsset(GZIP_RELEASE_ASSET.to_owned()))
        })?;
        Ok(self.release_asset_plan(asset, format))
    }

    /// Builds the plan for one artifact, using the same memory decision the
    /// download makes.
    fn artifact_plan(
        &self,
        artifact: Artifact,
        format: PayloadFormat,
        download_path: PathBuf,
    ) -> DownloadPlan {
        let size = artifact.size_in_bytes;
        let in_memory = payload_fits_in_memory(format, size);
        DownloadPlan {
            asset: DownloadAsset::Artifact { id: artifact.id },
            format,
            size,
            tmp_bytes: if in_memory { 0 } else { size },
            in_memory,
            download_path,
        }
    }

    /// Builds the plan for one release asset.
    ///
    /// A gzip release is always written out as the deployable bundle, while an
    /// xz asset is buffered when it fits in RAM.
    fn release_asset_plan(&self, asset: &ReleaseAsset, format: PayloadFormat) -> DownloadPlan {
        let size = asset.size;
        let in_memory = match format {
            PayloadFormat::Gzip => false,
            PayloadFormat::Xz => xz::fits_in_memory(size),
        };
        let download_path = match format {
            PayloadFormat::Gzip => self.tmp_dir.join("cadmus-ota-stable-release.tgz"),
            PayloadFormat::Xz => self.tmp_dir.join("cadmus-ota-stable-release.tar.xz"),
        };
        DownloadPlan {
            asset: DownloadAsset::ReleaseAsset {
                url: asset.browser_download_url.clone(),
            },
            format,
            size,
            tmp_bytes: if in_memory { 0 } else { size },
            in_memory,
            download_path,
        }
    }

    /// Downloads and unpacks the asset a prepared plan names.
    ///
    /// The plan already proved the asset exists and both filesystems have room.
    async fn download_planned<F>(
        &self,
        plan: DownloadPlan,
        progress_callback: &mut F,
        should_cancel: Option<&CancelFlag>,
    ) -> Result<DownloadedArtifact, OtaError>
    where
        F: FnMut(OtaProgress),
    {
        match plan.asset {
            DownloadAsset::Artifact { id } => {
                let download_url = self
                    .github
                    .repo_url(&format!("/actions/artifacts/{id}/zip"));
                let mut progress = |downloaded, total| {
                    progress_callback(OtaProgress::DownloadingArtifact { downloaded, total })
                };

                if plan.in_memory {
                    tracing::debug!(
                        artifact_id = id,
                        size_bytes = plan.size,
                        "Buffering artifact in memory"
                    );
                    let bytes = self
                        .github
                        .download_to_vec(
                            &download_url,
                            Some(plan.size),
                            |url| self.github.get(url),
                            &mut progress,
                            should_cancel,
                        )
                        .await?;
                    return Ok(match plan.format {
                        PayloadFormat::Gzip => DownloadedArtifact::InMemory(bytes),
                        PayloadFormat::Xz => DownloadedArtifact::Xz(XzSource::ZipBytes(bytes)),
                    });
                }

                self.github
                    .download(
                        &download_url,
                        Some(plan.size),
                        &plan.download_path,
                        |url| self.github.get(url),
                        &mut progress,
                        should_cancel,
                    )
                    .await?;
                Ok(match plan.format {
                    PayloadFormat::Gzip => DownloadedArtifact::Zipped(plan.download_path),
                    PayloadFormat::Xz => {
                        DownloadedArtifact::Xz(XzSource::ZipFile(plan.download_path))
                    }
                })
            }
            DownloadAsset::ReleaseAsset { url } => match plan.format {
                PayloadFormat::Gzip => {
                    self.download_release_asset(
                        &url,
                        plan.size,
                        &plan.download_path,
                        progress_callback,
                        should_cancel,
                    )
                    .await?;
                    Ok(DownloadedArtifact::Bundle(plan.download_path))
                }
                PayloadFormat::Xz => {
                    if plan.in_memory {
                        tracing::debug!(
                            size_bytes = plan.size,
                            "Buffering release asset in memory"
                        );
                        let bytes = self
                            .github
                            .download_to_vec(
                                &url,
                                Some(plan.size),
                                |url| self.github.get_unauthenticated(url),
                                &mut |downloaded, total| {
                                    progress_callback(OtaProgress::DownloadingArtifact {
                                        downloaded,
                                        total,
                                    })
                                },
                                should_cancel,
                            )
                            .await?;
                        return Ok(DownloadedArtifact::Xz(XzSource::RawBytes(bytes)));
                    }

                    self.download_release_asset(
                        &url,
                        plan.size,
                        &plan.download_path,
                        progress_callback,
                        should_cancel,
                    )
                    .await?;
                    Ok(DownloadedArtifact::Xz(XzSource::RawFile(
                        plan.download_path,
                    )))
                }
            },
        }
    }

    /// Downloads the latest build artifact from the default branch.
    ///
    /// This performs the complete download workflow for default branch builds:
    /// 1. Queries GitHub API for the latest successful `cargo.yml` workflow run on the default branch
    /// 2. Locates artifacts matching "cadmus-kobo-{sha}" pattern (or "cadmus-kobo-test-{sha}" with `test` feature)
    /// 3. Verifies the artifact fits on the temp and deploy filesystems
    /// 4. Downloads the artifact ZIP file to `tmp_dir/cadmus-ota-{sha}.zip`
    ///
    /// GitHub authentication is required for this operation.
    ///
    /// # Arguments
    ///
    /// * `progress_callback` - Function called with progress updates during download
    ///
    /// # Returns
    ///
    /// The downloaded artifact, buffered in memory when it fits.
    ///
    /// # Errors
    ///
    /// * `OtaError::InsufficientSpace` - The temp or deploy filesystem cannot hold the artifact
    /// * `OtaError::NoToken` - GitHub token not configured
    /// * `OtaError::ArtifactsNotFound` - No matching build artifacts found for default branch
    /// * `OtaError::Api` - GitHub API request failed
    /// * `OtaError::Request` - Network communication failed
    /// * `OtaError::Io` - Failed to write the streaming-fallback file to disk
    pub async fn download_default_branch_artifact<F>(
        &self,
        mut progress_callback: F,
        should_cancel: Option<&CancelFlag>,
    ) -> Result<DownloadedArtifact, OtaError>
    where
        F: FnMut(OtaProgress),
    {
        if should_cancel.is_some_and(CancelFlag::is_cancelled) {
            return Err(OtaError::Cancelled);
        }

        verify_scopes(&self.github).await?;

        progress_callback(OtaProgress::FindingLatestBuild);
        tracing::info!("Starting main branch build download");
        tracing::debug!("Finding latest default branch build");

        let default_branch = self.fetch_default_branch().await?;

        let encoded_branch = utf8_percent_encode(&default_branch, NON_ALPHANUMERIC);
        let runs_url = self.github.repo_url(&format!(
            "/actions/workflows/cargo.yml/runs?branch={encoded_branch}&event=push&status=success&per_page=1"
        ));
        tracing::debug!(url = %runs_url, "Fetching Cargo workflow runs on default branch");

        let runs: WorkflowRunsResponse = self
            .github
            .api_get(&runs_url)
            .send().await?
            .error_for_status()
            .map_err(|e| {
                tracing::error!(status = ?e.status_code(), error = %e, "Cargo workflow runs fetch failed");
                api_error(e)
            })?
            .json()?;

        let cargo_run = runs.workflow_runs.first().ok_or_else(|| {
            tracing::error!("No successful Cargo workflow run found on default branch");
            OtaError::ArtifactsNotFound(ArtifactSource::DefaultBranch)
        })?;

        tracing::debug!(run_id = cargo_run.id, "Found Cargo workflow run");

        let head_sha = cargo_run.head_sha.as_deref().ok_or_else(|| {
            tracing::error!(run_id = cargo_run.id, "Workflow run missing head_sha");
            OtaError::Api(format!("Workflow run {} missing head_sha", cargo_run.id))
        })?;
        let short_sha = &head_sha[..7.min(head_sha.len())];

        let prefixes = ArtifactPrefixes::for_commit(short_sha);

        tracing::debug!(xz = %prefixes.xz, legacy = %prefixes.legacy, "Looking for artifact");

        progress_callback(OtaProgress::FindingWorkflow);

        let (artifact, format) = self
            .find_ota_artifact_in_run(cargo_run.id, &prefixes)
            .await
            .map_err(|e| match e {
                OtaError::ArtifactsNotFound(ArtifactSource::WorkflowRun(pattern)) => {
                    tracing::error!(pattern = %pattern, "No matching artifact found on default branch");
                    OtaError::ArtifactsNotFound(ArtifactSource::DefaultBranch)
                }
                other => other,
            })?;

        tracing::debug!(
            name = %artifact.name,
            id = artifact.id,
            size_bytes = artifact.size_in_bytes,
            "Found default branch artifact"
        );

        let download_path = self.tmp_dir.join(format!("cadmus-ota-{}.zip", short_sha));
        let plan = self
            .prepare_artifact_download(artifact, format, download_path)
            .await?;
        let artifact = self
            .download_planned(plan, &mut progress_callback, should_cancel)
            .await?;

        progress_callback(OtaProgress::Complete);

        tracing::info!(sha = %short_sha, "Main branch build download completed");
        Ok(artifact)
    }

    /// Downloads the latest stable release artifact from GitHub releases.
    ///
    /// This performs the complete download workflow for stable releases:
    /// 1. Fetches the latest release from GitHub API
    /// 2. Locates the `KoboRoot.tar.xz` asset in the release, falling back to `KoboRoot.tgz`
    /// 3. Verifies the asset fits on the temp and deploy filesystems
    /// 4. Downloads the asset into memory when it fits, otherwise to `tmp_dir`
    ///
    /// GitHub authentication is not required for this operation as release
    /// assets are downloaded from public URLs without Authorization headers.
    ///
    /// # Arguments
    ///
    /// * `progress_callback` - Function called with progress updates during download
    ///
    /// # Returns
    ///
    /// The downloaded bundle: xz in memory or on disk when the release ships one,
    /// otherwise the bare `KoboRoot.tgz` on disk.
    ///
    /// # Errors
    ///
    /// * `OtaError::InsufficientSpace` - The temp or deploy filesystem cannot hold the asset
    /// * `OtaError::Api` - GitHub API request failed
    /// * `OtaError::Request` - Network communication failed
    /// * `OtaError::ArtifactsNotFound` - KoboRoot.tgz not found in latest release
    /// * `OtaError::Io` - Failed to write downloaded file to disk
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub async fn download_stable_release_artifact<F>(
        &self,
        mut progress_callback: F,
        should_cancel: Option<&CancelFlag>,
    ) -> Result<DownloadedArtifact, OtaError>
    where
        F: FnMut(OtaProgress),
    {
        if should_cancel.is_some_and(CancelFlag::is_cancelled) {
            return Err(OtaError::Cancelled);
        }

        progress_callback(OtaProgress::FindingLatestBuild);
        tracing::info!("Starting stable release download");
        tracing::debug!("Finding latest stable release");

        let release = self.fetch_latest_release().await?;
        let plan = self.prepare_release_download(&release).await?;
        let downloaded = self
            .download_planned(plan, &mut progress_callback, should_cancel)
            .await?;

        progress_callback(OtaProgress::Complete);

        tracing::info!("Stable release download completed");
        Ok(downloaded)
    }

    /// Downloads the stable release with the given tag.
    ///
    /// The version was compared before the user confirmed the release, so this
    /// path trusts the tag and does not resolve `/releases/latest` again.
    ///
    /// GitHub authentication is not required for this operation as release
    /// assets are downloaded from public URLs without Authorization headers.
    ///
    /// # Errors
    ///
    /// * `OtaError::InsufficientSpace` - The temp or deploy filesystem cannot hold the asset
    /// * `OtaError::Api` - GitHub API request failed
    /// * `OtaError::Request` - Network communication failed
    /// * `OtaError::ArtifactsNotFound` - KoboRoot.tgz not found in the release
    /// * `OtaError::Io` - Failed to write downloaded file to disk
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub async fn download_stable_release_artifact_for_tag<F>(
        &self,
        tag: &str,
        mut progress_callback: F,
        should_cancel: Option<&CancelFlag>,
    ) -> Result<DownloadedArtifact, OtaError>
    where
        F: FnMut(OtaProgress),
    {
        if should_cancel.is_some_and(CancelFlag::is_cancelled) {
            return Err(OtaError::Cancelled);
        }

        progress_callback(OtaProgress::FindingLatestBuild);
        tracing::info!(tag, "Starting stable release download");
        tracing::debug!(tag, "Finding stable release by tag");

        let release = self.fetch_release_by_tag(tag).await?;
        let plan = self.prepare_release_download(&release).await?;
        let downloaded = self
            .download_planned(plan, &mut progress_callback, should_cancel)
            .await?;

        progress_callback(OtaProgress::Complete);

        tracing::info!(tag, "Stable release download completed");
        Ok(downloaded)
    }

    /// Fetches the latest stable release version from GitHub.
    ///
    /// Retrieves and parses the version from the most recent stable release.
    /// Returns the version as a `GitVersion` struct for easy comparison and display.
    ///
    /// GitHub authentication is not required for this operation as releases are public.
    ///
    /// # Errors
    ///
    /// * `OtaError::Api` - GitHub API request failed
    /// * `OtaError::Request` - Network communication failed
    /// * `OtaError::VersionParse` - Failed to parse the release tag as a valid version
    ///
    /// # Example
    ///
    /// ```no_run
    /// use cadmus_core::github::GithubClient;
    /// use cadmus_core::ota::OtaClient;
    ///
    /// # async fn example() -> Result<(), Box<dyn std::error::Error>> {
    /// # rustls::crypto::ring::default_provider().install_default().ok();
    /// # let github = GithubClient::new(None)?;
    /// # let client = OtaClient::new(
    /// #     github,
    /// #     std::path::PathBuf::from("/tmp"),
    /// #     std::path::PathBuf::from("/mnt/onboard/.adds/cadmus"),
    /// # );
    /// let version = client.fetch_latest_release_version().await?;
    /// println!("Latest version: {}", version);
    /// # Ok(())
    /// # }
    /// ```
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub async fn fetch_latest_release_version(&self) -> Result<GitVersion, OtaError> {
        Ok(self.fetch_latest_release_version_and_tag().await?.0)
    }

    /// Fetches the latest stable release version and its tag.
    ///
    /// The tag is carried into the download so the confirmed release is fetched
    /// by tag instead of resolving `/releases/latest` a second time.
    ///
    /// # Errors
    ///
    /// * `OtaError::Api` - GitHub API request failed
    /// * `OtaError::Request` - Network communication failed
    /// * `OtaError::VersionParse` - Failed to parse the release tag as a valid version
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub async fn fetch_latest_release_version_and_tag(
        &self,
    ) -> Result<(GitVersion, String), OtaError> {
        let release = self.fetch_latest_release().await?;
        tracing::info!(version = %release.tag_name, "Fetched latest release version");
        let version: GitVersion = release.tag_name.parse()?;
        Ok((version, release.tag_name))
    }

    /// The latest Stable release tag and how it compares with the running version.
    ///
    /// Both the OTA screen's release check and the Companion overview use this,
    /// so the lookup and the comparison cannot drift apart.
    ///
    /// # Errors
    ///
    /// Returns the failure that stopped the lookup or the comparison.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub(crate) async fn stable_release(&self) -> Result<(String, VersionComparison), OtaError> {
        let (remote, tag) = self.fetch_latest_release_version_and_tag().await?;
        let comparison = get_current_version().compare(&remote).await?;
        Ok((tag, comparison))
    }

    async fn fetch_latest_release(&self) -> Result<Release, OtaError> {
        let releases_url = self.github.repo_url("/releases/latest");
        tracing::debug!(url = %releases_url, "Fetching latest release");

        self.github
            .api_get_unauthenticated(&releases_url)
            .send()
            .await?
            .error_for_status()
            .map_err(|e| {
                tracing::error!(status = ?e.status_code(), error = %e, "Latest release fetch failed");
                api_error(e)
            })?
            .json()
            .map_err(OtaError::from)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn fetch_release_by_tag(&self, tag: &str) -> Result<Release, OtaError> {
        let encoded_tag = utf8_percent_encode(tag, NON_ALPHANUMERIC);
        let release_url = self
            .github
            .repo_url(&format!("/releases/tags/{encoded_tag}"));
        tracing::debug!(url = %release_url, "Fetching release by tag");

        self.github
            .api_get_unauthenticated(&release_url)
            .send()
            .await?
            .error_for_status()
            .map_err(|e| {
                tracing::error!(tag, status = ?e.status_code(), error = %e, "Release fetch failed");
                api_error(e)
            })?
            .json()
            .map_err(OtaError::from)
    }

    /// Deploys KoboRoot.tgz from the specified path directly without extraction.
    ///
    /// Used when the artifact is already in the correct format (e.g., stable releases
    /// that are distributed as bare KoboRoot.tgz files).
    ///
    /// On success, the source file is deleted as a best-effort cleanup step.
    ///
    /// # Arguments
    ///
    /// * `kobo_root_path` - Path to the KoboRoot.tgz file to deploy
    ///
    /// # Returns
    ///
    /// The deploy outcome, or an error if the bundle was not published.
    ///
    /// # Errors
    ///
    /// * `OtaError::Io` - Failed to read or write files before the bundle was renamed
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub async fn deploy(
        &self,
        kobo_root_path: PathBuf,
        should_cancel: CancelFunc<'_>,
    ) -> Result<DeployOutcome, OtaError> {
        tracing::info!(path = ?kobo_root_path, "Deploying KoboRoot.tgz");

        let cancel = should_cancel;
        let src_path = kobo_root_path.clone();
        let mut src = tokio::fs::File::open(&src_path).await?;
        let (deploy_path, staging_path, mut unpublished, mut staging) =
            self.begin_staging(src.metadata().await?.len()).await?;
        copy_file_to_file(&mut src, &mut staging, cancel).await?;
        let outcome = self
            .commit_staging(
                deploy_path,
                staging_path,
                &mut unpublished,
                &mut staging,
                cancel,
            )
            .await?;

        if kobo_root_path != outcome.path()
            && let Err(e) = tokio::fs::remove_file(&kobo_root_path).await
        {
            tracing::error!(path = ?kobo_root_path, error = %e, "Failed to remove source file");
        }

        tracing::info!(path = ?outcome.path(), "Update deployed successfully");
        Ok(outcome)
    }

    /// Returns the platform-specific deployment path for KoboRoot.tgz.
    ///
    /// | Build context        | Path                                              |
    /// |----------------------|---------------------------------------------------|
    /// | During `cargo test`  | `{tmp_dir}/.kobo/KoboRoot.tgz`                    |
    /// | Emulator builds      | `/tmp/.kobo/KoboRoot.tgz`                         |
    /// | Kobo builds          | `{INTERNAL_CARD_ROOT}/.kobo/KoboRoot.tgz`         |
    pub(crate) fn deploy_path(&self) -> PathBuf {
        let path = cfg_select! {
            test => {
                self.tmp_dir.join(".kobo").join("KoboRoot.tgz")
            }
            feature = "emulator" => { PathBuf::from("/tmp/.kobo/KoboRoot.tgz") }
            _ => { PathBuf::from(format!("{}/.kobo/KoboRoot.tgz", INTERNAL_CARD_ROOT)) }
        };

        tracing::debug!(path = ?path, "Deploy destination");
        path
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub(crate) fn staging_path(&self) -> PathBuf {
        let deploy_path = self.deploy_path();
        let deploy_name = deploy_path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "KoboRoot.tgz".to_owned());
        let staging_name = format!("{deploy_name}.{}.partial", uuid::Uuid::now_v7());
        let path = deploy_path.with_file_name(staging_name);
        tracing::debug!(path = ?path, "Staging destination");
        path
    }

    /// Verifies that the temp and deploy filesystems can hold an update.
    ///
    /// `tmp_bytes` is what the download writes under `tmp_dir`; `deploy_bytes`
    /// is what staging writes next to the deploy path. The two are added when
    /// both directories sit on the same filesystem, because the download is
    /// still on disk while the bundle is staged.
    async fn ensure_space_for_download(
        &self,
        tmp_bytes: u64,
        deploy_bytes: u64,
    ) -> Result<(), OtaError> {
        let deploy_path = self.deploy_path();
        self.ensure_deploy_dir(&deploy_path).await?;
        let deploy_dir = deploy_dir(&deploy_path)?;
        check_download_space(&self.tmp_dir, tmp_bytes, &deploy_dir, deploy_bytes).await
    }

    async fn begin_staging(
        &self,
        expected_len: u64,
    ) -> Result<
        (
            PathBuf,
            PathBuf,
            cadmus_fs::RemovePathOnDrop,
            tokio::fs::File,
        ),
        OtaError,
    > {
        let deploy_path = self.deploy_path();
        let staging_path = self.staging_path();
        self.ensure_deploy_dir(&deploy_path).await?;
        let deploy_dir = deploy_dir(&deploy_path)?;
        check_disk_space(&deploy_dir, expected_len).await?;
        let unpublished = cadmus_fs::RemovePathOnDrop::file(staging_path.clone());
        let staging = tokio::fs::File::create(&staging_path).await?;
        Ok((deploy_path, staging_path, unpublished, staging))
    }

    /// Verifies that the staged bundle fits on the deploy filesystem once unpacked.
    ///
    /// Nickel unpacks `KoboRoot.tgz` on the next boot. Files Cadmus already
    /// installed are removed first, so their size counts as free space. A bundle
    /// that does not fit would leave a half-written install.
    ///
    /// The credit is only a prediction. [`Self::ensure_committed_bundle_fits`]
    /// checks it against the space that is actually free once the cleanup ran.
    async fn ensure_bundle_fits(
        &self,
        staging_path: &Path,
        deploy_path: &Path,
        should_cancel: CancelFunc<'_>,
    ) -> Result<(), OtaError> {
        let deploy_dir = deploy_dir(deploy_path)?;
        let unpacked_bytes =
            unpacked_bundle_bytes(staging_path, &deploy_dir, should_cancel).await?;
        let freed_bytes = crate::ota::cleanup::bundled_files_size(&self.install_dir).await;
        tracing::debug!(
            unpacked_bytes,
            freed_bytes,
            "Checking that the bundle fits once unpacked"
        );
        check_disk_space(&deploy_dir, unpacked_bytes.saturating_sub(freed_bytes)).await
    }

    /// Verifies that a published bundle fits in the space that is free now.
    ///
    /// Run this after [`crate::ota::clean_bundled_files`] failed: the space
    /// [`Self::ensure_bundle_fits`] credited for it may not have been freed, and
    /// the reboot would then unpack into a full filesystem. Nothing is credited
    /// here, because whatever the cleanup removed is already free.
    ///
    /// # Errors
    ///
    /// Returns [`OtaError::InsufficientSpace`] when the bundle does not fit, and
    /// [`OtaError::DeploymentError`] when it cannot be read, since an
    /// unreadable bundle cannot be shown to fit.
    pub async fn ensure_committed_bundle_fits(deploy_path: &Path) -> Result<(), OtaError> {
        let deploy_dir = deploy_dir(deploy_path)?;
        let unpacked_bytes =
            unpacked_bundle_bytes(deploy_path, &deploy_dir, CancelFunc::never()).await?;
        check_disk_space(&deploy_dir, unpacked_bytes).await
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, unpublished, staging, should_cancel))
    )]
    async fn commit_staging(
        &self,
        deploy_path: PathBuf,
        staging_path: PathBuf,
        unpublished: &mut cadmus_fs::RemovePathOnDrop,
        staging: &mut tokio::fs::File,
        should_cancel: CancelFunc<'_>,
    ) -> Result<DeployOutcome, OtaError> {
        if should_cancel.is_cancelled() {
            return Err(OtaError::Cancelled);
        }
        staging.sync_all().await?;
        #[cfg(test)]
        run_after_staging_sync();
        self.ensure_bundle_fits(&staging_path, &deploy_path, should_cancel)
            .await?;
        if !should_cancel.try_commit() {
            return Err(OtaError::Cancelled);
        }
        tokio::fs::rename(&staging_path, &deploy_path).await?;
        #[cfg(test)]
        let inject_sync_failure = FAIL_SYNC_DEPLOY_PARENT.with(|flag| flag.replace(false));
        let sync_result = tokio::task::spawn_blocking({
            let deploy_path = deploy_path.clone();
            move || {
                #[cfg(test)]
                if inject_sync_failure {
                    return Err(OtaError::Io(std::io::Error::other(
                        "injected sync_deploy_parent failure",
                    )));
                }
                Self::sync_deploy_parent(&deploy_path)
            }
        })
        .await
        .map_err(|error| OtaError::Io(std::io::Error::other(error)))?;

        let result = match sync_result {
            Ok(()) => Ok(DeployOutcome::Durable(deploy_path.clone())),
            Err(error) => {
                tracing::warn!(
                    path = ?deploy_path,
                    error = %error,
                    "Parent directory sync failed after committing bundle"
                );
                Ok(DeployOutcome::CommittedNotDurable {
                    path: deploy_path.clone(),
                    error,
                })
            }
        };

        if result.is_ok() {
            unpublished.disarm();
        }

        result
    }

    /// Drives the staging sequence for a test that only cares about the
    /// commit, not how the bytes get there.
    ///
    /// Test-only on purpose: the boxed higher-ranked closure would otherwise
    /// dictate the shape of the production deploy paths, which cannot use it
    /// because they have to observe cancellation mid-write.
    #[cfg(test)]
    async fn write_staging_then_rename<F>(
        &self,
        should_cancel: CancelFunc<'_>,
        write: F,
    ) -> Result<DeployOutcome, OtaError>
    where
        F: for<'a> FnOnce(
            &'a mut tokio::fs::File,
        ) -> std::pin::Pin<
            Box<dyn std::future::Future<Output = Result<(), OtaError>> + Send + 'a>,
        >,
    {
        let (deploy_path, staging_path, mut unpublished, mut staging) =
            self.begin_staging(0).await?;
        write(&mut staging).await?;
        self.commit_staging(
            deploy_path,
            staging_path,
            &mut unpublished,
            &mut staging,
            should_cancel,
        )
        .await
    }

    fn sync_deploy_parent(deploy_path: &Path) -> Result<(), OtaError> {
        let Some(parent) = deploy_path.parent() else {
            return Ok(());
        };

        #[cfg(unix)]
        {
            use std::fs::OpenOptions;
            use std::os::unix::fs::OpenOptionsExt;

            OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_DIRECTORY)
                .open(parent)?
                .sync_all()?;
        }

        #[cfg(not(unix))]
        {
            let _ = parent;
        }

        Ok(())
    }

    async fn ensure_deploy_dir(&self, deploy_path: &Path) -> Result<(), OtaError> {
        #[cfg(any(
            test,
            feature = "emulator",
            all(
                feature = "deviceless",
                not(any(feature = "kobo", feature = "emulator"))
            )
        ))]
        {
            if let Some(parent) = deploy_path.parent() {
                tracing::debug!(directory = ?parent, "Creating parent directory");
                tokio::fs::create_dir_all(parent).await?;
            }
        }

        let _ = deploy_path;
        Ok(())
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, data, should_cancel), fields(bytes = data.len()))
    )]
    async fn deploy_bytes(
        &self,
        data: &[u8],
        should_cancel: CancelFunc<'_>,
    ) -> Result<DeployOutcome, OtaError> {
        let byte_count = data.len();
        let cancel = should_cancel;
        let (deploy_path, staging_path, mut unpublished, mut staging) =
            self.begin_staging(byte_count as u64).await?;
        use tokio::io::AsyncWriteExt;
        for chunk in data.chunks(64 * 1024) {
            if cancel.is_cancelled() {
                return Err(OtaError::Cancelled);
            }
            staging.write_all(chunk).await?;
        }
        let outcome = self
            .commit_staging(
                deploy_path,
                staging_path,
                &mut unpublished,
                &mut staging,
                cancel,
            )
            .await?;

        tracing::debug!(bytes = byte_count, path = ?outcome.path(), "Deployment complete");
        tracing::info!(path = ?outcome.path(), "Update deployed successfully");

        Ok(outcome)
    }

    /// Extracts KoboRoot.tgz from an on-disk artifact ZIP and deploys it.
    ///
    /// Used by the streaming fallback when the artifact is too large to buffer in
    /// memory. The entry is copied straight into the staging file, so the
    /// decompressed bundle is written to flash exactly once. On success, the
    /// source artifact ZIP is deleted as a best-effort cleanup step.
    ///
    /// # Arguments
    ///
    /// * `zip_path` - Path to the downloaded artifact ZIP file
    ///
    /// # Returns
    ///
    /// The deploy outcome, or an error if the bundle was not published.
    ///
    /// # Errors
    ///
    /// * `OtaError::ZipError` - Failed to open or read the ZIP archive, or its CRC32 did not match
    /// * `OtaError::DeploymentError` - KoboRoot.tgz not found in archive
    /// * `OtaError::Io` - Failed to write deployment file before the bundle was renamed
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub async fn extract_and_deploy(
        &self,
        zip_path: PathBuf,
        should_cancel: CancelFunc<'_>,
    ) -> Result<DeployOutcome, OtaError> {
        if should_cancel.is_cancelled() {
            return Err(OtaError::Cancelled);
        }

        tracing::info!(path = ?zip_path, "Extracting and deploying update");

        let file = tokio::fs::File::open(&zip_path).await?;
        let mut reader = ZipArchiveReader::open(tokio::io::BufReader::new(file).compat())
            .await
            .map_err(|error| OtaError::ZipError(error.to_string()))?;
        let (mut entry, uncompressed) =
            open_kobo_root_entry(&mut reader, kobo_root_gzip_name(), should_cancel).await?;

        let (deploy_path, staging_path, mut unpublished, mut staging) =
            self.begin_staging(uncompressed).await?;
        copy_entry_to_file(&mut entry, &mut staging, should_cancel).await?;
        tokio::io::AsyncWriteExt::flush(&mut staging).await?;

        let outcome = self
            .commit_staging(
                deploy_path,
                staging_path,
                &mut unpublished,
                &mut staging,
                should_cancel,
            )
            .await?;

        if let Err(e) = tokio::fs::remove_file(&zip_path).await {
            tracing::error!(path = ?zip_path, error = %e, "Failed to remove source file");
        }

        Ok(outcome)
    }

    /// Extracts KoboRoot.tgz from an in-memory artifact ZIP and deploys it.
    ///
    /// The ZIP never touches flash: the `KoboRoot` entry is decompressed into a
    /// buffer and the bundle is published with a single staged write.
    ///
    /// # Returns
    ///
    /// The deploy outcome, or an error if the bundle was not published.
    ///
    /// # Errors
    ///
    /// * `OtaError::ZipError` - Failed to read the in-memory ZIP, or its CRC32 did not match
    /// * `OtaError::DeploymentError` - KoboRoot.tgz not found in archive
    /// * `OtaError::Io` - Failed to write deployment file before the bundle was renamed
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, zip_bytes, should_cancel), fields(zip_bytes = zip_bytes.len()))
    )]
    pub(crate) async fn extract_and_deploy_bytes(
        &self,
        zip_bytes: Vec<u8>,
        should_cancel: CancelFunc<'_>,
    ) -> Result<DeployOutcome, OtaError> {
        if should_cancel.is_cancelled() {
            return Err(OtaError::Cancelled);
        }

        tracing::info!(
            bytes = zip_bytes.len(),
            "Extracting in-memory artifact and deploying"
        );

        let mut reader = ZipArchiveReader::open(Cursor::new(zip_bytes))
            .await
            .map_err(|error| OtaError::ZipError(error.to_string()))?;
        let (mut entry, uncompressed) =
            open_kobo_root_entry(&mut reader, kobo_root_gzip_name(), should_cancel).await?;
        let mut kobo_root_data = Vec::with_capacity(usize::try_from(uncompressed).unwrap_or(0));
        copy_cancellable(&mut entry, &mut kobo_root_data, should_cancel).await?;
        tracing::debug!(bytes = kobo_root_data.len(), "Extracted file into memory");

        self.deploy_bytes(&kobo_root_data, should_cancel).await
    }

    /// Decodes an xz payload into `KoboRoot.tgz` and deploys it.
    ///
    /// The xz stream is decoded and re-compressed with gzip in a single pass
    /// straight into the staging file, so the only flash write is the final
    /// `KoboRoot.tgz`. The CPU-bound codec runs on the blocking pool one chunk at
    /// a time while reads and writes stay async. `progress` receives
    /// [`OtaProgress::Decompressing`]. On success an on-disk source is deleted as
    /// a best-effort cleanup step.
    ///
    /// # Errors
    ///
    /// * `OtaError::InsufficientSpace` - The deploy filesystem cannot hold
    ///   the bundle
    /// * `OtaError::Decompress` - The xz stream is corrupt or too demanding
    /// * `OtaError::ZipError` - The wrapping ZIP is invalid or fails its CRC32
    /// * `OtaError::DeploymentError` - No `KoboRoot` xz member in the ZIP
    /// * `OtaError::Cancelled` - The user cancelled
    /// * `OtaError::Io` - Reading the payload or writing the staging file failed
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, source, progress, should_cancel))
    )]
    pub async fn transcode_and_deploy<F>(
        &self,
        source: XzSource,
        mut progress: F,
        should_cancel: CancelFunc<'_>,
    ) -> Result<DeployOutcome, OtaError>
    where
        F: FnMut(OtaProgress),
    {
        if should_cancel.is_cancelled() {
            return Err(OtaError::Cancelled);
        }

        tracing::info!("Decoding xz bundle and deploying");

        let expected_len = match xz::uncompressed_size(&source).await {
            Some(raw_size) => xz::gzip_bound(raw_size),
            None => {
                tracing::warn!("xz index unreadable; skipping the deploy space check");
                0
            }
        };
        let (deploy_path, staging_path, mut unpublished, mut staging) =
            self.begin_staging(expected_len).await?;

        xz::transcode_to_gzip(&source, &mut staging, should_cancel, &mut progress).await?;

        let outcome = self
            .commit_staging(
                deploy_path,
                staging_path,
                &mut unpublished,
                &mut staging,
                should_cancel,
            )
            .await?;

        if let Some(path) = source.path()
            && let Err(e) = tokio::fs::remove_file(path).await
        {
            tracing::error!(path = ?path, error = %e, "Failed to remove source file");
        }

        Ok(outcome)
    }

    /// Queries the GitHub API for the repository's default branch name.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    async fn fetch_default_branch(&self) -> Result<String, OtaError> {
        let default_branch = self.github.default_branch().await.map_err(|error| {
            tracing::error!(status = ?error.status_code(), error = %error, "Repository metadata fetch failed");
            api_error(error)
        })?;

        tracing::debug!(default_branch = %default_branch, "Resolved default branch");
        Ok(default_branch)
    }

    /// Fetches artifacts for a workflow run and picks the OTA bundle.
    ///
    /// The xz artifact wins over the legacy gzip one when a run has both.
    async fn find_ota_artifact_in_run(
        &self,
        run_id: u64,
        prefixes: &ArtifactPrefixes,
    ) -> Result<(Artifact, PayloadFormat), OtaError> {
        let artifacts_url = self
            .github
            .repo_url(&format!("/actions/runs/{run_id}/artifacts?per_page=50"));
        tracing::debug!(url = %artifacts_url, "Fetching artifacts");

        let artifacts: ArtifactsResponse = self
            .github
            .api_get(&artifacts_url)
            .send()
            .await?
            .error_for_status()
            .map_err(|e| {
                tracing::error!(run_id, status = ?e.status_code(), error = %e, "Artifacts fetch failed");
                api_error(e)
            })?
            .json()?;

        tracing::debug!(count = artifacts.artifacts.len(), "Found artifacts");

        if tracing::enabled!(tracing::Level::TRACE) {
            for (idx, artifact) in artifacts.artifacts.iter().enumerate() {
                tracing::trace!(
                    index = idx,
                    name = %artifact.name,
                    id = artifact.id,
                    size_bytes = artifact.size_in_bytes,
                    "Artifact"
                );
            }
        }

        select_artifact(artifacts.artifacts, prefixes).ok_or_else(|| {
            tracing::error!(run_id, xz = %prefixes.xz, legacy = %prefixes.legacy, "No matching artifact found");
            OtaError::ArtifactsNotFound(ArtifactSource::WorkflowRun(prefixes.legacy.clone()))
        })
    }

    /// Downloads a release asset to the specified path with chunked transfer and progress reporting.
    ///
    /// GitHub authentication is not required for this operation as release
    /// assets are downloaded from public URLs.
    #[inline]
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, progress_callback))
    )]
    async fn download_release_asset<F>(
        &self,
        url: &str,
        size: u64,
        download_path: &PathBuf,
        progress_callback: &mut F,
        should_cancel: Option<&CancelFlag>,
    ) -> Result<(), OtaError>
    where
        F: FnMut(OtaProgress),
    {
        self.github
            .download(
                url,
                Some(size),
                download_path,
                |url| self.github.get_unauthenticated(url),
                &mut |downloaded, total| {
                    progress_callback(OtaProgress::DownloadingArtifact { downloaded, total })
                },
                should_cancel,
            )
            .await?;
        Ok(())
    }
}

async fn copy_file_to_file(
    src: &mut tokio::fs::File,
    dst: &mut tokio::fs::File,
    should_cancel: CancelFunc<'_>,
) -> Result<(), OtaError> {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;

    loop {
        if should_cancel.is_cancelled() {
            return Err(OtaError::Cancelled);
        }

        let read = src.read(&mut buf).await?;
        if read == 0 {
            break;
        }
        dst.write_all(&buf[..read]).await?;
        total += read as u64;
    }

    tracing::debug!(bytes = total, "Streamed file to staging path");
    Ok(())
}

/// Summarises every `Cargo` run as `(id, status, conclusion)` for diagnostics.
fn cargo_run_summaries(runs: &[WorkflowRun]) -> Vec<(u64, &str, Option<&str>)> {
    runs.iter()
        .filter(|r| r.name == "Cargo")
        .map(|r| (r.id, r.status.as_str(), r.conclusion.as_deref()))
        .collect()
}

fn is_ota_candidate_run(run: &WorkflowRun) -> bool {
    run.name == "Cargo"
        && matches!(run.status.as_str(), "completed" | "in_progress")
        && !matches!(
            run.conclusion.as_deref(),
            Some("cancelled") | Some("skipped")
        )
}

/// Verifies that the GitHub token has all scopes required for OTA operations.
///
/// Delegates to [`GithubClient::verify_token_scopes`], which reads the
/// `X-OAuth-Scopes` header from a lightweight `/user` request and compares
/// against [`crate::github::REQUIRED_SCOPES`].
///
/// Returns `Ok(())` if all scopes are present, or an `OtaError` that is
/// either a transport failure or missing scopes, so the caller can trigger
/// re-authentication.
async fn verify_scopes(github: &crate::github::GithubClient) -> Result<(), OtaError> {
    github
        .verify_token_scopes()
        .await
        .map_err(scope_check_error)
}

fn scope_check_error(error: crate::github::VerifyScopesError) -> OtaError {
    match error {
        crate::github::VerifyScopesError::Request(error) => api_error(error),
        crate::github::VerifyScopesError::HttpStatus { status } => {
            api_error(crate::github::ApiStatusError::from_status(status))
        }
        crate::github::VerifyScopesError::Transport(message) => OtaError::Api(message),
        crate::github::VerifyScopesError::InsufficientScopes(error) => {
            OtaError::InsufficientScopes(error)
        }
    }
}

#[cfg(test)]
thread_local! {
    static FAIL_SYNC_DEPLOY_PARENT: Cell<bool> = const { Cell::new(false) };
}

#[cfg(test)]
thread_local! {
    /// Hook run once right after the staged bundle is synced, so a test can
    /// request cancellation in the post-sync, pre-commit window.
    static AFTER_STAGING_SYNC: RefCell<Option<Box<dyn FnOnce()>>> =
        const { RefCell::new(None) };
}

#[cfg(test)]
fn arm_after_staging_sync(hook: Box<dyn FnOnce()>) {
    AFTER_STAGING_SYNC.with(|slot| *slot.borrow_mut() = Some(hook));
}

#[cfg(test)]
fn run_after_staging_sync() {
    let hook = AFTER_STAGING_SYNC.with(|slot| slot.borrow_mut().take());
    if let Some(hook) = hook {
        hook();
    }
}

trait HttpFailure {
    fn http_status(&self) -> Option<http::StatusCode>;
}

impl HttpFailure for reqwest::Error {
    fn http_status(&self) -> Option<http::StatusCode> {
        self.status()
    }
}

impl HttpFailure for crate::github::ApiStatusError {
    fn http_status(&self) -> Option<http::StatusCode> {
        Some(self.status_code())
    }
}

impl HttpFailure for crate::github::ApiCallError {
    fn http_status(&self) -> Option<http::StatusCode> {
        self.status_code()
    }
}

/// Maps a failed HTTP response to the appropriate `OtaError`.
///
/// A 401 Unauthorized response means the saved token has been revoked or
/// expired — the caller should re-authenticate via device flow rather than
/// treating this as a generic API error.
fn api_error(error: impl std::fmt::Display + HttpFailure) -> OtaError {
    if error.http_status() == Some(http::StatusCode::UNAUTHORIZED) {
        tracing::warn!("GitHub API returned 401 — token invalid or revoked");
        OtaError::Unauthorized
    } else {
        OtaError::Api(error.to_string())
    }
}

/// Spare bytes kept free on a filesystem on top of what an update writes.
///
/// The deploy filesystem is the Kobo's internal storage, which Nickel and the
/// user keep writing to while the update runs.
const SPACE_HEADROOM_BYTES: u64 = 16 * 1024 * 1024;

const BYTES_PER_MB: u64 = 1024 * 1024;

/// Bytes an update step writes to the filesystem that holds `dir`.
struct SpaceNeed {
    /// A directory on the filesystem the step writes to.
    dir: PathBuf,
    /// Id of the device that holds `dir`, from `st_dev`. Two directories with
    /// the same id share one pool of free space.
    device: u64,
    /// Bytes the step writes, excluding [`SPACE_HEADROOM_BYTES`].
    bytes: u64,
}

impl SpaceNeed {
    async fn for_dir(dir: &Path, bytes: u64) -> Result<Self, OtaError> {
        Ok(Self {
            dir: dir.to_owned(),
            device: tokio::fs::metadata(dir).await?.dev(),
            bytes,
        })
    }
}

/// Returns the `(directory, bytes)` pairs that must each be checked for free space.
///
/// Needs on the same device are added into one pair, because they draw from
/// the same free space. A need of zero bytes on its own device is dropped.
fn space_requirements(tmp: SpaceNeed, deploy: SpaceNeed) -> Vec<(PathBuf, u64)> {
    if tmp.device == deploy.device {
        return vec![(tmp.dir, tmp.bytes.saturating_add(deploy.bytes))];
    }

    [tmp, deploy]
        .into_iter()
        .filter(|need| need.bytes > 0)
        .map(|need| (need.dir, need.bytes))
        .collect()
}

async fn check_download_space(
    tmp_dir: &Path,
    tmp_bytes: u64,
    deploy_dir: &Path,
    deploy_bytes: u64,
) -> Result<(), OtaError> {
    let requirements = space_requirements(
        SpaceNeed::for_dir(tmp_dir, tmp_bytes).await?,
        SpaceNeed::for_dir(deploy_dir, deploy_bytes).await?,
    );
    for (dir, bytes) in requirements {
        check_disk_space(&dir, bytes).await?;
    }
    Ok(())
}

/// Reads the statistics of the filesystem that holds `path`.
///
/// `statvfs(2)` has no async equivalent, so the call runs on the runtime's
/// blocking pool instead of an async worker.
async fn filesystem_stats(path: &Path) -> Result<nix::sys::statvfs::Statvfs, OtaError> {
    let path = path.to_owned();
    let stats = crate::runtime::spawn_blocking(move || nix::sys::statvfs::statvfs(&path))
        .await
        .map_err(|error| OtaError::Io(Error::other(error)))??;
    Ok(stats)
}

/// Fails with [`OtaError::InsufficientSpace`] unless the filesystem holding
/// `path` has `required_bytes` plus [`SPACE_HEADROOM_BYTES`] available to
/// unprivileged writers.
async fn check_disk_space(path: &Path, required_bytes: u64) -> Result<(), OtaError> {
    let stat = filesystem_stats(path).await?;
    let available_bytes = stat.blocks_available() as u64 * stat.fragment_size() as u64;
    let needed_bytes = required_bytes.saturating_add(SPACE_HEADROOM_BYTES);
    tracing::debug!(path = ?path, available_bytes, needed_bytes, "Checking disk space");

    if available_bytes < needed_bytes {
        tracing::error!(
            path = ?path,
            available_bytes,
            needed_bytes,
            "Insufficient disk space"
        );
        return Err(OtaError::InsufficientSpace {
            path: path.to_owned(),
            required_mb: needed_bytes.div_ceil(BYTES_PER_MB),
            available_mb: available_bytes / BYTES_PER_MB,
        });
    }
    Ok(())
}

/// Returns the directory that receives the staged bundle.
fn deploy_dir(deploy_path: &Path) -> Result<PathBuf, OtaError> {
    deploy_path.parent().map(Path::to_owned).ok_or_else(|| {
        OtaError::DeploymentError(format!("{} has no parent directory", deploy_path.display()))
    })
}

/// Returns the allocation unit of the filesystem holding `path`.
///
/// Every file occupies a whole number of these units, which on the FAT
/// internal storage is what makes many small files larger on disk than raw.
async fn filesystem_cluster_bytes(path: &Path) -> Result<u64, OtaError> {
    let stat = filesystem_stats(path).await?;
    Ok((stat.fragment_size() as u64).max(1))
}

/// Returns the on-disk bytes that unpacking `bundle_path` writes to the
/// filesystem holding `deploy_dir`.
async fn unpacked_bundle_bytes(
    bundle_path: &Path,
    deploy_dir: &Path,
    should_cancel: CancelFunc<'_>,
) -> Result<u64, OtaError> {
    let cluster_bytes = filesystem_cluster_bytes(deploy_dir).await?;
    unpacked_onboard_size(bundle_path, cluster_bytes, should_cancel).await
}

/// Sums the on-disk size of the files that unpacking `bundle_path` writes
/// under `mnt/onboard/`.
///
/// The walk gunzips the whole bundle, which takes seconds on the device CPU, so
/// it runs on the runtime's blocking pool and leaves the async workers free for
/// the UI. `should_cancel` is polled meanwhile so the user can still cancel
/// before the commit point.
async fn unpacked_onboard_size(
    bundle_path: &Path,
    cluster_bytes: u64,
    should_cancel: CancelFunc<'_>,
) -> Result<u64, OtaError> {
    let stop = Arc::new(AtomicBool::new(false));
    let mut walk = crate::runtime::spawn_blocking({
        let bundle_path = bundle_path.to_owned();
        let stop = Arc::clone(&stop);
        move || {
            let bundle = std::io::BufReader::new(std::fs::File::open(bundle_path)?);
            onboard_unpacked_bytes(bundle, cluster_bytes, &stop)
        }
    });
    let period = Duration::from_millis(100);
    let mut ticks = tokio::time::interval_at(tokio::time::Instant::now() + period, period);

    loop {
        tokio::select! {
            joined = &mut walk => {
                return joined.map_err(|error| OtaError::Io(Error::other(error)))?;
            }
            _ = ticks.tick() => {
                if should_cancel.is_cancelled() {
                    stop.store(true, Ordering::Relaxed);
                }
            }
        }
    }
}

/// Sums the on-disk size of the entries of a gzip-compressed tar under
/// `mnt/onboard/`, rounding every file up to `cluster_bytes` and counting one
/// cluster per directory entry.
///
/// # Errors
///
/// Returns [`OtaError::Cancelled`] when `stop` is set, including while the
/// walk skips over the contents of a large entry, and
/// [`OtaError::DeploymentError`] when `bundle` is not a readable `.tgz`.
fn onboard_unpacked_bytes(
    bundle: impl Read,
    cluster_bytes: u64,
    stop: &AtomicBool,
) -> Result<u64, OtaError> {
    let unreadable = |error: Error| {
        if stop.load(Ordering::Relaxed) {
            return OtaError::Cancelled;
        }
        OtaError::DeploymentError(format!("KoboRoot.tgz is not a readable archive: {error}"))
    };
    let mut archive = tar::Archive::new(StopOnFlag {
        inner: flate2::read::GzDecoder::new(bundle),
        stop,
    });
    let mut total = 0u64;

    for entry in archive.entries().map_err(unreadable)? {
        if stop.load(Ordering::Relaxed) {
            return Err(OtaError::Cancelled);
        }
        let entry = entry.map_err(unreadable)?;
        if !is_onboard_path(&entry.path().map_err(unreadable)?) {
            continue;
        }
        let entry_type = entry.header().entry_type();
        if entry_type.is_file() {
            total = total.saturating_add(entry.size().div_ceil(cluster_bytes) * cluster_bytes);
        } else if entry_type.is_dir() {
            total = total.saturating_add(cluster_bytes);
        }
    }

    Ok(total)
}

/// Reader that fails every read once `stop` is set.
///
/// `tar` drains the contents of a skipped entry without returning to the
/// caller, so a check between entries alone cannot interrupt a large entry.
struct StopOnFlag<'a, R> {
    inner: R,
    stop: &'a AtomicBool,
}

impl<R: Read> Read for StopOnFlag<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(Error::other("bundle scan cancelled"));
        }
        self.inner.read(buf)
    }
}

/// Returns whether a tar entry path lies under `mnt/onboard/`, the internal
/// storage partition, ignoring a leading `./`.
fn is_onboard_path(path: &Path) -> bool {
    let mut parts = path
        .components()
        .filter(|part| !matches!(part, Component::CurDir | Component::RootDir));
    matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(mnt)), Some(Component::Normal(onboard)))
            if mnt == "mnt" && onboard == "onboard"
    )
}

/// Returns whether an artifact ZIP of `zip_size` bytes should be buffered in RAM.
///
/// Peak memory on the in-memory path is the ZIP plus the decompressed entry. The
/// entry is itself a gzip-compressed `KoboRoot.tgz`, so its decompressed size is
/// close to its stored size; doubling the ZIP size bounds both buffers. When the
/// doubled size does not fit, the caller streams the entry from disk instead.
fn artifact_fits_in_memory(zip_size: u64) -> bool {
    matches!(
        crate::memory::choose_buffer_path(zip_size.saturating_mul(2)),
        crate::memory::BufferPath::InMemory
    )
}

/// Which compression an OTA payload uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PayloadFormat {
    /// A gzip `KoboRoot.tgz`, deployed as is.
    Gzip,
    /// An xz `KoboRoot.tar.xz`, decoded into a gzip bundle on the device.
    Xz,
}

/// Release asset holding the gzip bundle. Never dropped: USB installs and
/// firmware that predates xz support depend on it.
const GZIP_RELEASE_ASSET: &str = "KoboRoot.tgz";

/// Release asset holding the xz bundle. Stable releases ship no test variant,
/// so the name does not depend on the `test` feature.
const XZ_RELEASE_ASSET: &str = "KoboRoot.tar.xz";

/// Returns whether a downloaded payload of `size` bytes can be held in RAM.
fn payload_fits_in_memory(format: PayloadFormat, size: u64) -> bool {
    match format {
        PayloadFormat::Gzip => artifact_fits_in_memory(size),
        PayloadFormat::Xz => xz::fits_in_memory(size),
    }
}

/// Artifact name prefixes for one build, xz first.
///
/// The xz name carries its marker before the `pr<N>` / `<sha7>` part so the
/// legacy prefix, which firmware without xz support still searches for, can
/// never match it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ArtifactPrefixes {
    xz: String,
    legacy: String,
}

impl ArtifactPrefixes {
    fn for_pr(pr_number: u32) -> Self {
        Self::for_suffix(&format!("pr{pr_number}"))
    }

    fn for_commit(short_sha: &str) -> Self {
        Self::for_suffix(short_sha)
    }

    fn for_suffix(suffix: &str) -> Self {
        cfg_select! {
            feature = "test" => {
                Self {
                    xz: format!("cadmus-kobo-xz-test-{suffix}"),
                    legacy: format!("cadmus-kobo-test-{suffix}"),
                }
            }
            _ => {
                Self {
                    xz: format!("cadmus-kobo-xz-{suffix}"),
                    legacy: format!("cadmus-kobo-{suffix}"),
                }
            }
        }
    }
}

/// Picks the xz artifact when present, otherwise the legacy gzip one.
fn select_artifact(
    artifacts: Vec<Artifact>,
    prefixes: &ArtifactPrefixes,
) -> Option<(Artifact, PayloadFormat)> {
    let mut legacy = None;
    for artifact in artifacts.into_iter().filter(|a| !a.expired) {
        if artifact.name.starts_with(&prefixes.xz) {
            return Some((artifact, PayloadFormat::Xz));
        }
        if legacy.is_none() && artifact.name.starts_with(&prefixes.legacy) {
            legacy = Some(artifact);
        }
    }
    legacy.map(|artifact| (artifact, PayloadFormat::Gzip))
}

/// Picks the xz release asset when present, otherwise `KoboRoot.tgz`.
fn select_release_asset(assets: &[ReleaseAsset]) -> Option<(&ReleaseAsset, PayloadFormat)> {
    assets
        .iter()
        .find(|asset| asset.name == XZ_RELEASE_ASSET)
        .map(|asset| (asset, PayloadFormat::Xz))
        .or_else(|| {
            assets
                .iter()
                .find(|asset| asset.name == GZIP_RELEASE_ASSET)
                .map(|asset| (asset, PayloadFormat::Gzip))
        })
}

/// Name of the gzip bundle inside a CI artifact ZIP.
fn kobo_root_gzip_name() -> &'static str {
    cfg_select! {
        feature = "test" => { "KoboRoot-test.tgz" }
        _ => { "KoboRoot.tgz" }
    }
}

/// Locates the deployable bundle named `kobo_root_name` in an opened ZIP.
///
/// Returns the entry index and its uncompressed size. Directory entries are
/// skipped. The stored name may be the full path or only its final component.
///
/// # Errors
///
/// Returns [`OtaError::Cancelled`] when `should_cancel` trips during the scan,
/// [`OtaError::ZipError`] when an entry name is not UTF-8 or its size cannot be
/// read, and [`OtaError::DeploymentError`] when no matching member is present.
fn find_kobo_root_entry(
    cdrs: &[CDR],
    kobo_root_name: &str,
    should_cancel: CancelFunc<'_>,
) -> Result<(usize, u64), OtaError> {
    for (index, cdr) in cdrs.iter().enumerate() {
        if should_cancel.is_cancelled() {
            return Err(OtaError::Cancelled);
        }
        let entry_name = cdr
            .insecure_file_name
            .as_str()
            .ok_or_else(|| OtaError::ZipError(ZipError::StringNotUtf8.to_string()))?;
        tracing::debug!(index, name = %entry_name, "Checking entry");
        if entry_name.ends_with('/') {
            continue;
        }
        if entry_name == kobo_root_name
            || Path::new(entry_name)
                .file_name()
                .and_then(|name| name.to_str())
                == Some(kobo_root_name)
        {
            let uncompressed = cdr
                .uncompressed_size()
                .map_err(|error| OtaError::ZipError(error.to_string()))?;
            return Ok((index, uncompressed));
        }
    }

    tracing::error!(
        target_file = kobo_root_name,
        "Target file not found in artifact"
    );
    Err(OtaError::DeploymentError(format!(
        "{kobo_root_name} not found in artifact"
    )))
}

/// Opens the deployable bundle named `kobo_root_name` for reading.
///
/// Returns the entry reader and the member's uncompressed size. Cancellation is
/// checked while the central directory is scanned, before the member is opened.
///
/// # Errors
///
/// Returns [`OtaError::Cancelled`] when `should_cancel` trips during the scan,
/// [`OtaError::ZipError`] when the member cannot be opened or its name is not
/// UTF-8, and [`OtaError::DeploymentError`] when the archive has no matching member.
pub(super) async fn open_kobo_root_entry<'a, R>(
    reader: &'a mut ZipArchiveReader<R>,
    kobo_root_name: &str,
    should_cancel: CancelFunc<'_>,
) -> Result<(ZipFileReader<&'a mut R>, u64), OtaError>
where
    R: AsyncBufRead + AsyncSeek + Unpin,
{
    let (index, uncompressed) = find_kobo_root_entry(reader.cdrs(), kobo_root_name, should_cancel)?;
    let entry = reader
        .file(index)
        .await
        .map_err(|error| OtaError::ZipError(error.to_string()))?;
    Ok((entry, uncompressed))
}

/// Turns an entry-body read error into the message [`OtaError::ZipError`] carries.
///
/// `read1` reports a CRC mismatch as [`ZipError::CRC32CheckError`] inside a
/// [`std::io::Error`]. That case is rewritten to `CRC32 checksum mismatch`.
pub(super) fn zip_body_error(error: &Error) -> String {
    match error
        .get_ref()
        .and_then(|source| source.downcast_ref::<ZipError>())
    {
        Some(ZipError::CRC32CheckError) => "CRC32 checksum mismatch".to_owned(),
        _ => error.to_string(),
    }
}

/// Copies an inflated ZIP entry into `buf`.
///
/// # Errors
///
/// Returns [`OtaError::Cancelled`] when `should_cancel` trips between chunks,
/// and [`OtaError::ZipError`] when the entry cannot be read.
async fn copy_cancellable<R>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    should_cancel: CancelFunc<'_>,
) -> Result<(), OtaError>
where
    R: AsyncRead + Unpin,
{
    let mut chunk = [0_u8; 64 * 1024];
    loop {
        if should_cancel.is_cancelled() {
            return Err(OtaError::Cancelled);
        }
        let n = reader
            .read(&mut chunk)
            .await
            .map_err(|error| OtaError::ZipError(zip_body_error(&error)))?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
    }
}

/// Copies an inflated ZIP entry into `out`.
///
/// # Errors
///
/// Returns [`OtaError::Cancelled`] when `should_cancel` trips between chunks,
/// [`OtaError::ZipError`] when the entry cannot be read, and [`OtaError::Io`]
/// when the staging file cannot be written.
async fn copy_entry_to_file<R>(
    reader: &mut R,
    out: &mut tokio::fs::File,
    should_cancel: CancelFunc<'_>,
) -> Result<(), OtaError>
where
    R: AsyncRead + Unpin,
{
    use tokio::io::AsyncWriteExt;
    let mut chunk = [0_u8; 64 * 1024];
    loop {
        if should_cancel.is_cancelled() {
            return Err(OtaError::Cancelled);
        }
        let n = reader
            .read(&mut chunk)
            .await
            .map_err(|error| OtaError::ZipError(zip_body_error(&error)))?;
        if n == 0 {
            return Ok(());
        }
        out.write_all(&chunk[..n]).await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::github::{ApiStatusError, GithubClient, ScopeError, VerifyScopesError};
    use http::StatusCode;
    use secrecy::SecretString;

    #[test]
    fn api_status_401_is_unauthorized() {
        let error = api_error(ApiStatusError::from_status(StatusCode::UNAUTHORIZED));
        assert!(matches!(error, OtaError::Unauthorized));
    }

    #[test]
    fn api_status_other_is_api_error() {
        let error = api_error(ApiStatusError::from_status(StatusCode::NOT_FOUND));
        assert!(matches!(error, OtaError::Api(_)));
    }

    #[test]
    fn scope_check_401_is_unauthorized() {
        let error = scope_check_error(VerifyScopesError::HttpStatus {
            status: StatusCode::UNAUTHORIZED,
        });
        assert!(matches!(error, OtaError::Unauthorized));
    }

    #[test]
    fn scope_check_missing_scopes_stay_insufficient() {
        let error = scope_check_error(VerifyScopesError::InsufficientScopes(ScopeError::new(
            vec!["public_repo".to_owned()],
        )));
        assert!(matches!(error, OtaError::InsufficientScopes(_)));
    }

    fn make_client(tmp_dir: PathBuf) -> OtaClient {
        crate::crypto::init_crypto_provider();
        let github =
            GithubClient::new(Some(SecretString::from("test_token"))).expect("client build");
        OtaClient::new(github, tmp_dir.clone(), tmp_dir.join("install"))
    }

    fn mock_client(
        tmp_dir: PathBuf,
        server: &crate::github::test_support::MockGithub,
    ) -> OtaClient {
        crate::crypto::init_crypto_provider();
        let github = GithubClient::new(Some(SecretString::from("test_token")))
            .expect("client build")
            .with_api_base(server.base_uri());
        OtaClient::new(github, tmp_dir.clone(), tmp_dir.join("install"))
    }

    fn pr_xz_artifact_name() -> String {
        ArtifactPrefixes::for_pr(42).xz
    }

    /// An artifacts response whose entries are too large to fit on disk, so a
    /// test reaches selection without downloading the artifact over the network.
    fn artifacts_json(entries: &[(&str, u64, bool)]) -> String {
        let items: Vec<String> = entries
            .iter()
            .map(|(name, id, expired)| {
                format!(
                    r#"{{"name":"{name}","id":{id},"size_in_bytes":{},"expired":{expired}}}"#,
                    u64::MAX
                )
            })
            .collect();
        format!(r#"{{"artifacts":[{}]}}"#, items.join(","))
    }

    async fn ranged_scope_server(
        confirmed: String,
        other_run: String,
    ) -> crate::github::test_support::MockGithub {
        use crate::github::test_support::{MockGithub, MockResponse};

        MockGithub::start(move |target| {
            if target == "/user" {
                MockResponse::json("{}").with_header("X-OAuth-Scopes", "public_repo")
            } else if target.starts_with("/repos/ogkevin/cadmus/actions/runs/100/artifacts") {
                MockResponse::json(confirmed.clone())
            } else if target.starts_with("/repos/ogkevin/cadmus/actions/runs/200/artifacts") {
                MockResponse::json(other_run.clone())
            } else {
                MockResponse::not_found()
            }
        })
        .await
    }

    #[tokio::test]
    async fn exact_pull_request_build_reads_only_the_confirmed_run() {
        let temp_dir = ota_test_tempdir();
        let confirmed = artifacts_json(&[(&pr_xz_artifact_name(), 9, false)]);
        let newer = artifacts_json(&[(&pr_xz_artifact_name(), 10, false)]);
        let server = ranged_scope_server(confirmed, newer).await;

        let result = mock_client(temp_dir.path().to_path_buf(), &server)
            .download_pull_request_build_artifact(42, 100, "cafebabe", |_| {}, None)
            .await;

        assert!(
            matches!(result, Err(OtaError::InsufficientSpace { .. })),
            "selection must reach the space gate: {result:?}"
        );
        let requests = server.requests();
        assert!(
            requests
                .iter()
                .any(|request| request.contains("/actions/runs/100/artifacts")),
            "the confirmed run's artifacts must be listed: {requests:?}"
        );
        assert!(
            !requests
                .iter()
                .any(|request| request.contains("/actions/runs/200/artifacts")),
            "a newer run on the same Pull request must not be read: {requests:?}"
        );
        assert!(
            !requests
                .iter()
                .any(|request| request.contains("/actions/runs?")),
            "exact targets must not look the run up again: {requests:?}"
        );
    }

    #[tokio::test]
    async fn exact_pull_request_build_does_not_fall_back_when_artifact_expired() {
        let temp_dir = ota_test_tempdir();
        let confirmed = artifacts_json(&[(&pr_xz_artifact_name(), 9, true)]);
        let newer = artifacts_json(&[(&pr_xz_artifact_name(), 10, false)]);
        let server = ranged_scope_server(confirmed, newer).await;

        let result = mock_client(temp_dir.path().to_path_buf(), &server)
            .download_pull_request_build_artifact(42, 100, "cafebabe", |_| {}, None)
            .await;

        assert!(
            matches!(
                result,
                Err(OtaError::ArtifactsNotFound(ArtifactSource::PullRequest(42)))
            ),
            "an expired artifact must fail: {result:?}"
        );
        assert!(
            !server
                .requests()
                .iter()
                .any(|request| request.contains("/actions/runs/200/artifacts")),
            "a missing artifact must not be replaced by another run"
        );
    }

    #[tokio::test]
    async fn exact_pull_request_build_fails_when_artifact_missing() {
        let temp_dir = ota_test_tempdir();
        let server = ranged_scope_server(artifacts_json(&[]), artifacts_json(&[])).await;

        let result = mock_client(temp_dir.path().to_path_buf(), &server)
            .download_pull_request_build_artifact(42, 100, "cafebabe", |_| {}, None)
            .await;

        assert!(
            matches!(
                result,
                Err(OtaError::ArtifactsNotFound(ArtifactSource::PullRequest(42)))
            ),
            "a missing artifact must fail: {result:?}"
        );
    }

    #[tokio::test]
    async fn exact_main_branch_build_uses_its_run_and_commit_prefix() {
        let temp_dir = ota_test_tempdir();
        let head_sha = "abcdef0123456789";
        let short_sha = &head_sha[..7];
        let prefix = cfg_select! {
            feature = "test" => { "cadmus-kobo-xz-test" }
            _ => { "cadmus-kobo-xz" }
        };
        let confirmed = artifacts_json(&[(&format!("{prefix}-{short_sha}"), 11, false)]);
        let newer = artifacts_json(&[(&format!("{prefix}-{short_sha}"), 12, false)]);
        let server = ranged_scope_server(confirmed, newer).await;

        let result = mock_client(temp_dir.path().to_path_buf(), &server)
            .download_main_branch_build_artifact(100, head_sha, |_| {}, None)
            .await;

        assert!(
            matches!(result, Err(OtaError::InsufficientSpace { .. })),
            "selection must reach the space gate: {result:?}"
        );
        let requests = server.requests();
        assert!(
            requests
                .iter()
                .any(|request| request.contains("/actions/runs/100/artifacts"))
        );
        assert!(
            !requests
                .iter()
                .any(|request| request.contains("workflows/cargo.yml/runs"))
        );
        assert!(
            !requests
                .iter()
                .any(|request| request.contains("/actions/runs/200/artifacts"))
        );
    }

    #[tokio::test]
    async fn release_tag_download_reads_the_tag_never_latest() {
        use crate::github::test_support::{MockGithub, MockResponse};

        let server = MockGithub::start(|target| {
            if target.starts_with("/repos/ogkevin/cadmus/releases/tags/v1") {
                MockResponse::json(r#"{"tag_name":"v1","assets":[]}"#)
            } else if target.contains("/releases/latest") {
                MockResponse::json(r#"{"tag_name":"v9","assets":[]}"#)
            } else {
                MockResponse::not_found()
            }
        })
        .await;

        let temp_dir = ota_test_tempdir();
        let result = mock_client(temp_dir.path().to_path_buf(), &server)
            .download_stable_release_artifact_for_tag("v1", |_| {}, None)
            .await;

        assert!(
            matches!(
                result,
                Err(OtaError::ArtifactsNotFound(ArtifactSource::ReleaseAsset(_)))
            ),
            "the tag release has no asset: {result:?}"
        );
        let requests = server.requests();
        assert!(
            requests
                .iter()
                .any(|request| request.contains("/releases/tags/v1")),
            "the confirmed tag must be fetched: {requests:?}"
        );
        assert!(
            !requests
                .iter()
                .any(|request| request.contains("/releases/latest")),
            "a confirmed tag must skip the latest lookup: {requests:?}"
        );
    }

    fn ota_test_tempdir() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("cadmus-ota-")
            .tempdir()
            .expect("failed to create temp dir")
    }

    fn assert_no_partial_staging(deploy_path: &Path) {
        let Some(parent) = deploy_path.parent() else {
            return;
        };
        let entries = match std::fs::read_dir(parent) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
            Err(e) => panic!("read deploy directory: {e}"),
        };
        let leftovers: Vec<_> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".partial"))
            .map(|entry| entry.path())
            .collect();
        assert!(
            leftovers.is_empty(),
            "unexpected staging leftovers: {leftovers:?}"
        );
    }
    fn no_cancel() -> CancelFunc<'static> {
        CancelFunc::never()
    }

    fn tar_bytes(entries: &[(&str, tar::EntryType, &[u8])]) -> Vec<u8> {
        let mut builder = tar::Builder::new(Vec::new());
        for (path, entry_type, data) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(*entry_type);
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            builder.append_data(&mut header, path, *data).unwrap();
        }
        builder.into_inner().unwrap()
    }

    fn tgz_bytes(entries: &[(&str, tar::EntryType, &[u8])]) -> Vec<u8> {
        use std::io::Write;

        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(&tar_bytes(entries)).unwrap();
        encoder.finish().unwrap()
    }

    fn valid_bundle() -> &'static [u8] {
        static BUNDLE: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
            tgz_bytes(&[(
                "mnt/onboard/.adds/cadmus/hello.txt",
                tar::EntryType::Regular,
                b"hello",
            )])
        });
        BUNDLE.as_slice()
    }

    fn fixture_zip_bytes() -> Vec<u8> {
        let fixture_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src/ota/tests/fixtures/test_artifact.zip");
        std::fs::read(&fixture_path).expect("read fixture")
    }

    fn leftover_zips(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .expect("read_dir")
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|extension| extension == "zip"))
            .collect()
    }

    #[test]
    fn artifact_fits_in_memory_tracks_choose_buffer_path() {
        assert!(artifact_fits_in_memory(0));
        assert!(!artifact_fits_in_memory(u64::MAX / 4));
    }

    #[tokio::test]
    async fn test_extract_and_deploy_bytes_deploys_from_memory_without_a_zip_on_disk() {
        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());

        let result = client
            .extract_and_deploy_bytes(
                zip_fixture(kobo_root_gzip_name(), valid_bundle()),
                no_cancel(),
            )
            .await;

        assert!(
            result.is_ok(),
            "Deployment should succeed: {:?}",
            result.err()
        );
        let deploy_path = result.unwrap().into_path();
        assert!(
            deploy_path.exists(),
            "Deployed file should exist at {deploy_path:?}"
        );
        assert_eq!(std::fs::read(&deploy_path).unwrap(), valid_bundle());
        assert_no_partial_staging(&deploy_path);
        assert!(
            leftover_zips(temp_dir.path()).is_empty(),
            "the in-memory path must not write the artifact ZIP to disk"
        );
    }

    #[tokio::test]
    async fn test_extract_and_deploy_bytes_cancelled_before_zip_walk() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let cancelled = AtomicBool::new(true);
        let cancel_check = || cancelled.load(Ordering::Relaxed);

        let result = client
            .extract_and_deploy_bytes(fixture_zip_bytes(), CancelFunc::new(&cancel_check))
            .await;

        assert!(
            matches!(result, Err(OtaError::Cancelled)),
            "cancelling before the zip walk must abort the deploy: {result:?}"
        );
        assert!(
            !client.deploy_path().exists(),
            "cancelled in-memory extraction must not publish a bundle"
        );
        assert_no_partial_staging(&client.deploy_path());
    }

    #[tokio::test]
    async fn test_extract_and_deploy_bytes_rejects_crc_mismatch() {
        use async_zip::tokio::write::ZipFileWriter;
        use async_zip::{Compression, ZipEntryBuilder};

        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let entry_name = if cfg!(feature = "test") {
            "KoboRoot-test.tgz"
        } else {
            "KoboRoot.tgz"
        };
        let payload = b"CRC-MISMATCH-PAYLOAD-0123456789";

        let mut zip_bytes = Vec::new();
        {
            let mut writer = ZipFileWriter::with_tokio(&mut zip_bytes);
            let builder = ZipEntryBuilder::new(entry_name.into(), Compression::Stored);
            writer.write_entry_whole(builder, payload).await.unwrap();
            writer.close().await.unwrap();
        }

        let offset = zip_bytes
            .windows(payload.len())
            .position(|window| window == payload)
            .expect("payload present in stored entry");
        zip_bytes[offset] ^= 0xFF;

        let result = client
            .extract_and_deploy_bytes(zip_bytes, no_cancel())
            .await;

        match result {
            Err(OtaError::ZipError(message)) => {
                assert!(message.contains("CRC32 checksum mismatch"), "{message}");
            }
            other => panic!("expected CRC32 rejection, got {other:?}"),
        }
        assert_no_partial_staging(&client.deploy_path());
    }

    struct FailSyncDeployParent;

    impl FailSyncDeployParent {
        fn arm() -> Self {
            FAIL_SYNC_DEPLOY_PARENT.with(|flag| flag.set(true));
            Self
        }
    }

    impl Drop for FailSyncDeployParent {
        fn drop(&mut self) {
            FAIL_SYNC_DEPLOY_PARENT.with(|flag| flag.set(false));
        }
    }

    #[tokio::test]
    async fn test_extract_and_deploy_success() {
        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let artifact_path = temp_dir.path().join("test_artifact.zip");
        std::fs::write(
            &artifact_path,
            zip_fixture(kobo_root_gzip_name(), valid_bundle()),
        )
        .unwrap();

        let result = client
            .extract_and_deploy(artifact_path.clone(), no_cancel())
            .await;

        assert!(
            result.is_ok(),
            "Deployment should succeed: {:?}",
            result.err()
        );

        let deploy_path = result.unwrap().into_path();
        assert!(
            deploy_path.exists(),
            "Deployed file should exist at {:?}",
            deploy_path
        );

        assert_eq!(
            std::fs::read(&deploy_path).unwrap(),
            valid_bundle(),
            "Deployed file should be the bundle from the artifact"
        );
        assert_no_partial_staging(&deploy_path);
        assert!(
            !artifact_path.exists(),
            "Downloaded artifact should be removed after successful deployment"
        );
    }

    #[tokio::test]
    async fn test_atomic_deploy_success() {
        use tokio::io::AsyncWriteExt;

        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let deploy_path = client.deploy_path();
        let payload = valid_bundle();

        let result = client
            .write_staging_then_rename(no_cancel(), |staging| {
                Box::pin(async {
                    staging.write_all(payload).await?;
                    Ok(())
                })
            })
            .await;

        assert!(
            result.is_ok(),
            "Deployment should succeed: {:?}",
            result.err()
        );
        let outcome = result.unwrap();
        assert!(matches!(outcome, DeployOutcome::Durable(_)));
        assert_eq!(outcome.path(), deploy_path.as_path());
        assert_eq!(std::fs::read(&deploy_path).unwrap(), payload);
        assert_no_partial_staging(&deploy_path);
    }

    #[tokio::test]
    async fn test_atomic_deploy_parent_sync_failure_is_committed_not_durable() {
        use tokio::io::AsyncWriteExt;

        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let deploy_path = client.deploy_path();
        let existing = b"existing bundle content";
        let payload = valid_bundle();

        client.ensure_deploy_dir(&deploy_path).await.unwrap();
        std::fs::write(&deploy_path, existing).unwrap();

        let _fail_sync = FailSyncDeployParent::arm();
        let result = client
            .write_staging_then_rename(no_cancel(), |staging| {
                Box::pin(async {
                    staging.write_all(payload).await?;
                    Ok(())
                })
            })
            .await;

        match result {
            Ok(DeployOutcome::CommittedNotDurable { path, error }) => {
                assert_eq!(path, deploy_path);
                assert_eq!(
                    error.to_string(),
                    "I/O error: injected sync_deploy_parent failure"
                );
            }
            other => panic!("expected committed-not-durable outcome, got {other:?}"),
        }
        assert_eq!(std::fs::read(&deploy_path).unwrap(), payload);
        assert_no_partial_staging(&deploy_path);
    }

    #[tokio::test]
    async fn test_deploy_parent_sync_failure_still_removes_source() {
        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let deploy_path = client.deploy_path();
        let source_path = temp_dir.path().join("source-KoboRoot.tgz");
        let payload = valid_bundle();

        std::fs::write(&source_path, payload).unwrap();
        let _fail_sync = FailSyncDeployParent::arm();

        let outcome = client
            .deploy(source_path.clone(), no_cancel())
            .await
            .expect("published bundle remains a successful deploy");

        assert!(matches!(outcome, DeployOutcome::CommittedNotDurable { .. }));
        assert_eq!(outcome.path(), deploy_path.as_path());
        assert_eq!(std::fs::read(&deploy_path).unwrap(), payload);
        assert!(
            !source_path.exists(),
            "source file should be removed after the bundle is committed"
        );
        assert_no_partial_staging(&deploy_path);
    }

    #[tokio::test]
    async fn test_atomic_deploy_failed_write_preserves_existing_bundle() {
        use tokio::io::AsyncWriteExt;

        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let deploy_path = client.deploy_path();
        let existing = b"existing bundle content";

        client.ensure_deploy_dir(&deploy_path).await.unwrap();
        std::fs::write(&deploy_path, existing).unwrap();

        let result = client
            .write_staging_then_rename(no_cancel(), |staging| {
                Box::pin(async {
                    staging.write_all(b"partial data").await?;
                    Err(OtaError::Io(std::io::Error::other("simulated failure")))
                })
            })
            .await;

        assert!(
            matches!(&result, Err(OtaError::Io(error)) if error.to_string() == "simulated failure"),
            "the staging write failure must surface unchanged: {result:?}"
        );
        assert_eq!(std::fs::read(&deploy_path).unwrap(), existing);
        assert_no_partial_staging(&deploy_path);
    }

    #[tokio::test]
    async fn test_atomic_deploy_failed_write_without_existing_bundle() {
        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let deploy_path = client.deploy_path();

        let result = client
            .write_staging_then_rename(no_cancel(), |_| {
                Box::pin(async { Err(OtaError::Io(std::io::Error::other("simulated failure"))) })
            })
            .await;

        assert!(
            matches!(&result, Err(OtaError::Io(error)) if error.to_string() == "simulated failure"),
            "the staging write failure must surface unchanged: {result:?}"
        );
        assert!(
            !deploy_path.exists(),
            "Final deploy path should not exist after failed deployment"
        );
        assert_no_partial_staging(&deploy_path);
    }

    #[tokio::test]
    async fn test_atomic_deploy_cancelled_before_rename() {
        use cadmus_http::CancelFlag;
        use tokio::io::AsyncWriteExt;

        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let deploy_path = client.deploy_path();
        let existing = b"existing bundle content";
        let cancelled = CancelFlag::new();

        client.ensure_deploy_dir(&deploy_path).await.unwrap();
        std::fs::write(&deploy_path, existing).unwrap();
        cancelled.request_cancel();

        let result = client
            .write_staging_then_rename(CancelFunc::from_flag(&cancelled), |staging| {
                Box::pin(async {
                    staging.write_all(b"partial data").await?;
                    Ok(())
                })
            })
            .await;

        assert!(
            matches!(result, Err(OtaError::Cancelled)),
            "a cancel requested before rename must abort the deploy: {result:?}"
        );
        assert_eq!(std::fs::read(&deploy_path).unwrap(), existing);
        assert_no_partial_staging(&deploy_path);
    }

    #[tokio::test]
    async fn test_atomic_deploy_commit_ignores_late_cancel() {
        use cadmus_http::CancelFlag;
        use tokio::io::AsyncWriteExt;

        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let deploy_path = client.deploy_path();
        let payload = valid_bundle();
        let flag = CancelFlag::new();

        let result = client
            .write_staging_then_rename(CancelFunc::from_flag(&flag), |staging| {
                Box::pin(async {
                    staging.write_all(payload).await?;
                    Ok(())
                })
            })
            .await;

        assert!(
            result.is_ok(),
            "committed deploy should succeed: {result:?}"
        );
        flag.request_cancel();
        assert!(
            !flag.is_cancelled(),
            "cancel after commit must not flip cancelled state"
        );
        assert_eq!(std::fs::read(&deploy_path).unwrap(), payload);
        assert_no_partial_staging(&deploy_path);
    }

    /// Cancelling after the staged bundle is synced must still abort the deploy.
    ///
    /// The hook fires from commit after `sync_all` returned, so the existing
    /// bundle is only preserved when the post-sync window observes the cancel.
    #[tokio::test]
    async fn test_atomic_deploy_cancelled_after_staging_sync() {
        use cadmus_http::CancelFlag;
        use std::sync::atomic::{AtomicBool, Ordering};
        use tokio::io::AsyncWriteExt;

        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let deploy_path = client.deploy_path();
        let existing = b"existing bundle content";
        let flag = CancelFlag::new();
        let synced = Arc::new(AtomicBool::new(false));

        client.ensure_deploy_dir(&deploy_path).await.unwrap();
        std::fs::write(&deploy_path, existing).unwrap();

        let synced_for_hook = Arc::clone(&synced);
        let flag_for_hook = flag.clone();
        arm_after_staging_sync(Box::new(move || {
            synced_for_hook.store(true, Ordering::SeqCst);
            flag_for_hook.request_cancel();
        }));

        let result = client
            .write_staging_then_rename(CancelFunc::from_flag(&flag), |staging| {
                Box::pin(async {
                    staging.write_all(valid_bundle()).await?;
                    Ok(())
                })
            })
            .await;

        assert!(
            synced.load(Ordering::SeqCst),
            "the cancel point must be after the staging sync: {result:?}"
        );
        assert!(
            flag.is_cancelled(),
            "the post-sync hook must have requested cancellation: {result:?}"
        );
        assert!(
            matches!(result, Err(OtaError::Cancelled)),
            "a cancel after the staging sync must abort the deploy: {result:?}"
        );
        assert_eq!(std::fs::read(&deploy_path).unwrap(), existing);
        assert_no_partial_staging(&deploy_path);
    }

    /// Cancelling after the first staged chunk must abort the write mid-flight.
    ///
    /// `deploy_bytes` checks for cancellation before every 64 KiB chunk, so the
    /// predicate passes the first check and trips on the second one. Cancelling
    /// up front would abort before the first write and never reach this path.
    #[tokio::test]
    async fn test_deploy_bytes_cancelled_mid_write() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let deploy_path = client.deploy_path();
        let existing = b"existing bundle content";
        let payload = vec![0u8; 128 * 1024];
        let checks = Arc::new(AtomicUsize::new(0));

        client.ensure_deploy_dir(&deploy_path).await.unwrap();
        std::fs::write(&deploy_path, existing).unwrap();

        let checks_for_cancel = Arc::clone(&checks);
        let cancel_from_second_chunk =
            move || checks_for_cancel.fetch_add(1, Ordering::SeqCst) >= 1;
        let result = client
            .deploy_bytes(&payload, CancelFunc::new(&cancel_from_second_chunk))
            .await;

        assert!(
            checks.load(Ordering::SeqCst) >= 2,
            "the first chunk must be written before cancellation is observed"
        );
        assert!(
            matches!(result, Err(OtaError::Cancelled)),
            "a cancel between chunk writes must abort the deploy: {result:?}"
        );
        assert_eq!(std::fs::read(&deploy_path).unwrap(), existing);
        assert_no_partial_staging(&deploy_path);
    }

    #[tokio::test]
    async fn test_extract_and_deploy_cancelled_before_zip_walk() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let fixture_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src/ota/tests/fixtures/test_artifact.zip");
        let artifact_path = temp_dir.path().join("test_artifact.zip");
        std::fs::copy(&fixture_path, &artifact_path).unwrap();

        let cancelled = AtomicBool::new(true);
        let cancel_check = || cancelled.load(Ordering::Relaxed);
        let result = client
            .extract_and_deploy(artifact_path.clone(), CancelFunc::new(&cancel_check))
            .await;

        assert!(matches!(result, Err(OtaError::Cancelled)));
        assert!(
            artifact_path.exists(),
            "Source artifact should be retained when extraction is cancelled"
        );
        assert_no_partial_staging(&client.deploy_path());
    }

    #[tokio::test]
    async fn test_extract_and_deploy_cancelled_during_zip_walk() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let fixture_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src/ota/tests/fixtures/test_artifact.zip");
        let artifact_path = temp_dir.path().join("test_artifact.zip");
        std::fs::copy(&fixture_path, &artifact_path).unwrap();

        let checks = AtomicUsize::new(0);
        let cancel_check = || checks.fetch_add(1, Ordering::Relaxed) >= 1;
        let result = client
            .extract_and_deploy(artifact_path.clone(), CancelFunc::new(&cancel_check))
            .await;

        assert!(matches!(result, Err(OtaError::Cancelled)));
        assert!(
            artifact_path.exists(),
            "Source artifact should be retained when zip walk is cancelled"
        );
    }

    /// Cancelling while an entry is being copied must return
    /// [`OtaError::Cancelled`].
    ///
    /// `ZipFileWriter::close` does not flush and `tokio::fs::File` finishes
    /// writes in the background, so the fixture is flushed before extraction
    /// reopens it; otherwise the archive can lack its end-of-central-directory
    /// record. The threshold sits past the pre-copy checks for both KoboRoot
    /// entry names, so it trips inside the copy loop.
    #[tokio::test]
    async fn test_extract_and_deploy_cancelled_during_entry_read() {
        use async_zip::tokio::write::ZipFileWriter;
        use async_zip::{Compression, ZipEntryBuilder};
        use std::sync::atomic::{AtomicUsize, Ordering};

        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let artifact_path = temp_dir.path().join("large_artifact.zip");
        let payload = vec![0u8; 1024 * 1024];
        {
            let mut file = tokio::fs::File::create(&artifact_path).await.unwrap();
            let mut writer = ZipFileWriter::with_tokio(&mut file);
            for name in ["KoboRoot.tgz", "KoboRoot-test.tgz"] {
                let builder = ZipEntryBuilder::new(name.into(), Compression::Stored);
                writer.write_entry_whole(builder, &payload).await.unwrap();
            }
            writer.close().await.unwrap();
            tokio::io::AsyncWriteExt::flush(&mut file).await.unwrap();
        }

        let checks = AtomicUsize::new(0);
        let cancel_check = || checks.fetch_add(1, Ordering::Relaxed) >= 5;
        let result = client
            .extract_and_deploy(artifact_path.clone(), CancelFunc::new(&cancel_check))
            .await;

        assert!(
            matches!(result, Err(OtaError::Cancelled)),
            "expected cancellation while reading an entry, got {result:?}"
        );
        assert!(
            artifact_path.exists(),
            "Source artifact should be retained when entry extraction is cancelled"
        );
        assert_no_partial_staging(&client.deploy_path());
    }

    #[test]
    fn test_staging_path_uses_partial_suffix() {
        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let deploy_path = client.deploy_path();
        let staging_path = client.staging_path();
        let staging_name = staging_path
            .file_name()
            .expect("staging file name")
            .to_string_lossy();
        let deploy_name = deploy_path
            .file_name()
            .expect("deploy file name")
            .to_string_lossy();

        assert_eq!(staging_path.parent(), deploy_path.parent());
        assert!(
            staging_name.starts_with(&format!("{deploy_name}.")),
            "staging name {staging_name} should be derived from deploy name"
        );
        assert!(
            staging_name.ends_with(".partial"),
            "staging name {staging_name} should end with .partial"
        );
        assert_ne!(
            client.staging_path(),
            staging_path,
            "each staging path should be unique"
        );
    }

    #[tokio::test]
    async fn test_extract_and_deploy_missing_koboroot() {
        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let fixture_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("src/ota/tests/fixtures/empty_artifact.zip");
        let artifact_path = temp_dir.path().join("empty_artifact.zip");
        std::fs::copy(&fixture_path, &artifact_path).unwrap();

        let result = client
            .extract_and_deploy(artifact_path.clone(), no_cancel())
            .await;
        assert!(result.is_err(), "Should fail when KoboRoot.tgz is missing");

        if let Err(OtaError::DeploymentError(msg)) = result {
            assert!(
                msg.contains("not found in artifact"),
                "Error should mention missing file"
            );
        } else {
            panic!("Expected DeploymentError");
        }

        assert!(
            artifact_path.exists(),
            "Source artifact should be retained when deployment fails"
        );
    }

    #[tokio::test]
    async fn check_disk_space_accepts_a_request_that_fits() {
        use tempfile::TempDir;
        let temp_dir = TempDir::new().unwrap();
        assert!(check_disk_space(temp_dir.path(), 0).await.is_ok());
    }

    #[tokio::test]
    async fn check_disk_space_rejects_a_request_larger_than_the_filesystem() {
        use tempfile::TempDir;
        let temp_dir = TempDir::new().unwrap();

        let error = check_disk_space(temp_dir.path(), u64::MAX / 2)
            .await
            .unwrap_err();

        match error {
            OtaError::InsufficientSpace {
                path,
                required_mb,
                available_mb,
            } => {
                assert_eq!(path, temp_dir.path());
                assert!(required_mb > available_mb);
            }
            other => panic!("expected InsufficientSpace, got {other:?}"),
        }
    }

    #[test]
    fn space_requirements_add_needs_that_share_a_device() {
        let tmp = SpaceNeed {
            dir: PathBuf::from("/tmp-dir"),
            device: 7,
            bytes: 100,
        };
        let deploy = SpaceNeed {
            dir: PathBuf::from("/deploy-dir"),
            device: 7,
            bytes: 50,
        };

        assert_eq!(
            space_requirements(tmp, deploy),
            vec![(PathBuf::from("/tmp-dir"), 150)]
        );
    }

    #[test]
    fn space_requirements_keep_needs_on_different_devices_apart() {
        let tmp = SpaceNeed {
            dir: PathBuf::from("/tmp-dir"),
            device: 1,
            bytes: 100,
        };
        let deploy = SpaceNeed {
            dir: PathBuf::from("/deploy-dir"),
            device: 2,
            bytes: 50,
        };

        assert_eq!(
            space_requirements(tmp, deploy),
            vec![
                (PathBuf::from("/tmp-dir"), 100),
                (PathBuf::from("/deploy-dir"), 50)
            ]
        );
    }

    #[test]
    fn space_requirements_skip_a_device_that_receives_nothing() {
        let tmp = SpaceNeed {
            dir: PathBuf::from("/tmp-dir"),
            device: 1,
            bytes: 0,
        };
        let deploy = SpaceNeed {
            dir: PathBuf::from("/deploy-dir"),
            device: 2,
            bytes: 50,
        };

        assert_eq!(
            space_requirements(tmp, deploy),
            vec![(PathBuf::from("/deploy-dir"), 50)]
        );
    }

    #[test]
    fn onboard_unpacked_bytes_rounds_files_to_clusters_and_skips_other_paths() {
        let bundle = tgz_bytes(&[
            ("mnt/onboard/.adds/cadmus/", tar::EntryType::Directory, b""),
            (
                "mnt/onboard/.adds/cadmus/small",
                tar::EntryType::Regular,
                &[1],
            ),
            (
                "mnt/onboard/.adds/cadmus/big",
                tar::EntryType::Regular,
                &[2; 5000],
            ),
            (
                "mnt/onboard/.adds/cadmus/empty",
                tar::EntryType::Regular,
                b"",
            ),
            ("usr/lib/outside", tar::EntryType::Regular, &[3; 100_000]),
        ]);

        let bytes =
            onboard_unpacked_bytes(std::io::Cursor::new(bundle), 4096, &AtomicBool::new(false))
                .unwrap();

        assert_eq!(bytes, 4096 + 4096 + 2 * 4096);
    }

    #[test]
    fn onboard_unpacked_bytes_stops_when_asked() {
        let result = onboard_unpacked_bytes(
            std::io::Cursor::new(valid_bundle()),
            4096,
            &AtomicBool::new(true),
        );

        assert!(matches!(result, Err(OtaError::Cancelled)));
    }

    /// Sets `stop` once more than `after_bytes` have been served, imitating a
    /// user cancelling while the walk is part-way through the archive.
    struct StopsAfter<'a> {
        inner: std::io::Cursor<Vec<u8>>,
        served: usize,
        after_bytes: usize,
        stop: &'a AtomicBool,
    }

    impl Read for StopsAfter<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let read = self.inner.read(buf)?;
            self.served += read;
            if self.served > self.after_bytes {
                self.stop.store(true, Ordering::Relaxed);
            }
            Ok(read)
        }
    }

    #[test]
    fn onboard_unpacked_bytes_stops_while_skipping_a_large_entry() {
        let mut state = 0x2545_f491_u32;
        let noise: Vec<u8> = (0..1024 * 1024)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state.to_le_bytes()[0]
            })
            .collect();
        let bundle = tgz_bytes(&[("usr/lib/large", tar::EntryType::Regular, &noise)]);
        assert!(
            bundle.len() > 256 * 1024,
            "the entry must not compress away"
        );
        let stop = AtomicBool::new(false);
        let reader = StopsAfter {
            inner: std::io::Cursor::new(bundle),
            served: 0,
            after_bytes: 64 * 1024,
            stop: &stop,
        };

        let result = onboard_unpacked_bytes(reader, 4096, &stop);

        assert!(matches!(result, Err(OtaError::Cancelled)));
    }

    #[tokio::test]
    async fn committed_bundle_check_accepts_a_bundle_that_fits() {
        let temp_dir = tempfile::TempDir::new().unwrap();
        let bundle_path = temp_dir.path().join("KoboRoot.tgz");
        std::fs::write(&bundle_path, valid_bundle()).unwrap();

        OtaClient::ensure_committed_bundle_fits(&bundle_path)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn committed_bundle_check_rejects_a_bundle_it_cannot_read() {
        let temp_dir = tempfile::TempDir::new().unwrap();
        let bundle_path = temp_dir.path().join("KoboRoot.tgz");
        std::fs::write(&bundle_path, b"not a gzip stream").unwrap();

        let result = OtaClient::ensure_committed_bundle_fits(&bundle_path).await;

        assert!(matches!(result, Err(OtaError::DeploymentError(_))));
    }

    #[test]
    fn onboard_unpacked_bytes_rejects_data_that_is_not_a_tgz() {
        let result = onboard_unpacked_bytes(
            std::io::Cursor::new(b"not a gzip stream".as_slice()),
            4096,
            &AtomicBool::new(false),
        );

        assert!(matches!(result, Err(OtaError::DeploymentError(_))));
    }

    #[test]
    fn is_onboard_path_accepts_only_the_internal_storage_tree() {
        assert!(is_onboard_path(Path::new("mnt/onboard/.adds/cadmus/a")));
        assert!(is_onboard_path(Path::new("./mnt/onboard/a")));
        assert!(!is_onboard_path(Path::new("mnt/sd/a")));
        assert!(!is_onboard_path(Path::new("usr/mnt/onboard/a")));
    }

    #[tokio::test]
    async fn deploy_refuses_a_bundle_that_is_not_a_tgz() {
        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let deploy_path = client.deploy_path();
        let source_path = temp_dir.path().join("source-KoboRoot.tgz");
        std::fs::write(&source_path, b"not a gzip stream").unwrap();

        let result = client.deploy(source_path.clone(), no_cancel()).await;

        assert!(matches!(result, Err(OtaError::DeploymentError(_))));
        assert!(
            !deploy_path.exists(),
            "an unreadable bundle must not be published"
        );
        assert!(
            source_path.exists(),
            "the source is kept when the deploy fails"
        );
        assert_no_partial_staging(&deploy_path);
    }

    fn cargo_run(id: u64, status: &str, conclusion: Option<&str>) -> WorkflowRun {
        WorkflowRun {
            name: "Cargo".to_owned(),
            id,
            status: status.to_owned(),
            conclusion: conclusion.map(str::to_owned),
            head_sha: None,
        }
    }

    #[test]
    fn test_ota_candidate_run_keeps_completed_success_and_failure() {
        assert!(is_ota_candidate_run(&cargo_run(
            1,
            "completed",
            Some("success")
        )));
        assert!(is_ota_candidate_run(&cargo_run(
            2,
            "completed",
            Some("failure")
        )));
    }

    #[test]
    fn test_ota_candidate_run_keeps_in_progress() {
        assert!(is_ota_candidate_run(&cargo_run(3, "in_progress", None)));
    }

    #[test]
    fn test_ota_candidate_run_drops_cancelled_skipped_and_queued() {
        assert!(!is_ota_candidate_run(&cargo_run(
            4,
            "completed",
            Some("cancelled")
        )));
        assert!(!is_ota_candidate_run(&cargo_run(
            5,
            "completed",
            Some("skipped")
        )));
        assert!(!is_ota_candidate_run(&cargo_run(6, "queued", None)));
    }

    #[test]
    fn test_ota_candidate_run_requires_cargo_name() {
        let run = WorkflowRun {
            name: "Docs".to_owned(),
            id: 7,
            status: "completed".to_owned(),
            conclusion: Some("success".to_owned()),
            head_sha: None,
        };
        assert!(!is_ota_candidate_run(&run));
    }

    fn create_external_client(tmp_dir: PathBuf) -> OtaClient {
        crate::crypto::init_crypto_provider();
        let token = std::env::var("GH_TOKEN").expect("GH_TOKEN must be set");
        let github = GithubClient::new(Some(SecretString::from(token))).expect("client build");
        OtaClient::new(github, tmp_dir.clone(), tmp_dir.join("install"))
    }

    #[tokio::test]
    #[ignore]
    async fn test_external_download_default_branch_and_deploy() {
        let temp_dir = ota_test_tempdir();
        let client = create_external_client(temp_dir.path().to_path_buf());
        let mut last_progress = None;

        let download_result = client
            .download_default_branch_artifact(
                |progress| {
                    last_progress = Some(format!("{:?}", progress));
                },
                None,
            )
            .await;

        assert!(
            download_result.is_ok(),
            "Default branch artifact download should succeed: {:?}",
            download_result.err()
        );

        let artifact = download_result.unwrap();
        let deploy_result = match artifact {
            DownloadedArtifact::InMemory(bytes) => {
                assert!(!bytes.is_empty(), "Downloaded ZIP should not be empty");
                client.extract_and_deploy_bytes(bytes, no_cancel()).await
            }
            DownloadedArtifact::Zipped(path) => {
                assert!(path.exists(), "Downloaded ZIP should exist at {path:?}");
                assert!(
                    path.metadata().unwrap().len() > 0,
                    "Downloaded ZIP should not be empty"
                );
                client.extract_and_deploy(path, no_cancel()).await
            }
            DownloadedArtifact::Xz(source) => {
                client
                    .transcode_and_deploy(source, |_| {}, no_cancel())
                    .await
            }
            DownloadedArtifact::Bundle(_) => {
                unreachable!("default branch artifacts are ZIP archives")
            }
        };

        assert!(
            deploy_result.is_ok(),
            "Deployment should succeed: {:?}",
            deploy_result.err()
        );

        let deploy_path = deploy_result.unwrap().into_path();
        assert!(
            deploy_path.exists(),
            "Deployed file should exist at {:?}",
            deploy_path
        );

        std::fs::remove_file(&deploy_path).ok();
    }

    #[tokio::test]
    #[ignore]
    async fn test_external_download_stable_release_and_deploy() {
        let temp_dir = ota_test_tempdir();
        let client = create_external_client(temp_dir.path().to_path_buf());
        let download_result = client.download_stable_release_artifact(|_| {}, None).await;

        assert!(
            download_result.is_ok(),
            "Stable release artifact download should succeed: {:?}",
            download_result.err()
        );

        let deploy_result = match download_result.unwrap() {
            DownloadedArtifact::Bundle(asset_path) => {
                assert!(
                    asset_path.exists(),
                    "Downloaded asset should exist at {:?}",
                    asset_path
                );
                assert!(
                    asset_path.metadata().unwrap().len() > 0,
                    "Downloaded asset should not be empty"
                );
                client.deploy(asset_path, no_cancel()).await
            }
            DownloadedArtifact::Xz(source) => {
                client
                    .transcode_and_deploy(source, |_| {}, no_cancel())
                    .await
            }
            _ => unreachable!("stable releases ship a bare bundle"),
        };

        assert!(
            deploy_result.is_ok(),
            "Deployment should succeed: {:?}",
            deploy_result.err()
        );

        let deploy_path = deploy_result.unwrap().into_path();
        assert!(
            deploy_path.exists(),
            "Deployed file should exist at {:?}",
            deploy_path
        );

        std::fs::remove_file(&deploy_path).ok();
    }

    fn artifact(name: &str, expired: bool) -> Artifact {
        Artifact {
            name: name.to_owned(),
            id: 1,
            size_in_bytes: 1,
            expired,
        }
    }

    fn asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.to_owned(),
            browser_download_url: format!("https://example.invalid/{name}"),
            size: 1,
        }
    }

    #[test]
    fn artifact_prefixes_for_pr_and_commit_never_overlap() {
        for (prefixes, suffix) in [
            (ArtifactPrefixes::for_pr(123), "-abc1234"),
            (ArtifactPrefixes::for_commit("abc1234"), ""),
        ] {
            let xz_name = format!("{}{suffix}", prefixes.xz);
            let legacy_name = format!("{}{suffix}", prefixes.legacy);
            assert!(
                !xz_name.starts_with(&prefixes.legacy),
                "firmware without xz support must never match {xz_name}"
            );
            assert!(
                !legacy_name.starts_with(&prefixes.xz),
                "{legacy_name} must not look like an xz artifact"
            );
        }
    }

    #[test]
    fn select_artifact_prefers_xz_in_any_order() {
        let prefixes = ArtifactPrefixes::for_pr(7);
        let xz = format!("{}-abc1234", prefixes.xz);
        let legacy = format!("{}-abc1234", prefixes.legacy);

        for names in [[&legacy, &xz], [&xz, &legacy]] {
            let artifacts = names.iter().map(|name| artifact(name, false)).collect();
            let (selected, format) = select_artifact(artifacts, &prefixes).unwrap();
            assert_eq!(format, PayloadFormat::Xz);
            assert_eq!(selected.name, xz);
        }
    }

    #[test]
    fn select_artifact_falls_back_to_legacy_and_skips_expired_and_other_bundles() {
        let prefixes = ArtifactPrefixes::for_pr(7);
        let legacy = format!("{}-abc1234", prefixes.legacy);

        let artifacts = vec![
            artifact(&format!("{}-abc1234", prefixes.xz), true),
            artifact("cadmus-kobo-nm-pr7-abc1234", false),
            artifact("cadmus-kobo-dist-pr7-abc1234", false),
            artifact(&legacy, false),
        ];
        let (selected, format) = select_artifact(artifacts, &prefixes).unwrap();
        assert_eq!(format, PayloadFormat::Gzip);
        assert_eq!(selected.name, legacy);

        let none = vec![
            artifact(&format!("{}-abc1234", prefixes.xz), true),
            artifact("cadmus-kobo-nm-pr7-abc1234", false),
        ];
        assert!(select_artifact(none, &prefixes).is_none());
    }

    #[test]
    fn select_release_asset_prefers_xz_then_falls_back_to_tgz() {
        let both = [
            asset("KoboRoot-nm.tgz"),
            asset(GZIP_RELEASE_ASSET),
            asset(XZ_RELEASE_ASSET),
        ];
        let (selected, format) = select_release_asset(&both).unwrap();
        assert_eq!(format, PayloadFormat::Xz);
        assert_eq!(selected.name, XZ_RELEASE_ASSET);

        let legacy_only = [asset("KoboRoot-nm.tgz"), asset(GZIP_RELEASE_ASSET)];
        let (selected, format) = select_release_asset(&legacy_only).unwrap();
        assert_eq!(format, PayloadFormat::Gzip);
        assert_eq!(selected.name, GZIP_RELEASE_ASSET);

        assert!(select_release_asset(&[asset("KoboRoot-nm.tgz")]).is_none());
    }

    fn xz_fixture(data: &[u8]) -> Vec<u8> {
        use std::io::Write;

        let mut writer =
            lzma_rust2::XzWriter::new(Vec::new(), lzma_rust2::XzOptions::with_preset(1)).unwrap();
        writer.write_all(data).unwrap();
        writer.finish().unwrap()
    }

    fn zip_fixture(name: &str, data: &[u8]) -> Vec<u8> {
        use std::io::Write;

        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        writer
            .start_file(
                name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .unwrap();
        writer.write_all(data).unwrap();
        writer.finish().unwrap().into_inner()
    }

    fn bundle_payload() -> Vec<u8> {
        let data: Vec<u8> = (0..200_000_u32)
            .flat_map(|n| n.wrapping_mul(2_654_435_761).to_le_bytes())
            .collect();
        tar_bytes(&[(
            "mnt/onboard/.adds/cadmus/payload.bin",
            tar::EntryType::Regular,
            data.as_slice(),
        )])
    }

    fn gunzip_file(path: &Path) -> Vec<u8> {
        use std::io::Read;

        let mut out = Vec::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap())
            .read_to_end(&mut out)
            .unwrap();
        out
    }

    #[tokio::test]
    async fn transcode_and_deploy_publishes_a_gzip_bundle_and_reports_progress() {
        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let payload = bundle_payload();
        let source =
            XzSource::ZipBytes(zip_fixture(xz::kobo_root_xz_name(), &xz_fixture(&payload)));
        let mut events = Vec::new();

        let outcome = client
            .transcode_and_deploy(source, |event| events.push(event), no_cancel())
            .await
            .unwrap();

        assert_eq!(gunzip_file(outcome.path()), payload);
        assert_no_partial_staging(outcome.path());
        assert!(matches!(
            events.last(),
            Some(OtaProgress::Decompressing { done, total }) if done == total
        ));
    }

    #[tokio::test]
    async fn transcode_and_deploy_removes_an_on_disk_source_after_publishing() {
        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let payload = bundle_payload();
        let raw_path = temp_dir.path().join("cadmus-ota-stable-release.tar.xz");
        std::fs::write(&raw_path, xz_fixture(&payload)).unwrap();

        let outcome = client
            .transcode_and_deploy(XzSource::RawFile(raw_path.clone()), |_| {}, no_cancel())
            .await
            .unwrap();

        assert_eq!(gunzip_file(outcome.path()), payload);
        assert!(!raw_path.exists());
    }

    #[tokio::test]
    async fn transcode_and_deploy_rejects_corrupt_xz_without_publishing() {
        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let mut xz = xz_fixture(&bundle_payload());
        let middle = xz.len() / 2;
        xz[middle] ^= 0xff;

        let result = client
            .transcode_and_deploy(XzSource::RawBytes(xz), |_| {}, no_cancel())
            .await;

        assert!(matches!(result, Err(OtaError::Decompress(_))), "{result:?}");
        assert!(!client.deploy_path().exists());
        assert_no_partial_staging(&client.deploy_path());
    }

    #[tokio::test]
    async fn transcode_and_deploy_cancelled_mid_stream_does_not_publish() {
        let temp_dir = ota_test_tempdir();
        let client = make_client(temp_dir.path().to_path_buf());
        let flag = CancelFlag::new();
        let source = XzSource::RawBytes(xz_fixture(&bundle_payload()));

        let result = client
            .transcode_and_deploy(
                source,
                |_| flag.request_cancel(),
                CancelFunc::from_flag(&flag),
            )
            .await;

        assert!(matches!(result, Err(OtaError::Cancelled)), "{result:?}");
        assert!(!client.deploy_path().exists());
        assert_no_partial_staging(&client.deploy_path());
    }
}
