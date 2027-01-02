//! Build status of the Kobo build job in the `Cargo` workflow.
//!
//! The device installs what a Kobo job uploaded, so the status follows that
//! job rather than the workflow run: a Pull request whose Rust checks pass
//! but whose Kobo job was skipped has no Build.

use chrono::{DateTime, Utc};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::de::DeserializeOwned;

use super::GithubClient;
use super::client::ApiCallError;
use super::types::{ArtifactsResponse, BuildRunsResponse, WorkflowJob, WorkflowJobsResponse};

/// Job that builds the Kobo bundle.
#[cfg(any(test, not(feature = "test")))]
pub(crate) const KOBO_JOB: &str = "build-kobo";

/// Job that builds the Kobo bundle with the `test` feature.
#[cfg(any(test, feature = "test"))]
pub(crate) const KOBO_TEST_JOB: &str = "build-kobo-test";

/// Artifact name prefixes the device looks for on a Pull request Build.
///
/// These mirror [`crate::ota::client`]'s `ArtifactPrefixes`; the pin test in
/// this module reads `.github/workflows/cargo.yml` so a renamed upload fails
/// here rather than silently showing "no Build".
#[cfg(any(test, not(feature = "test")))]
pub(crate) const ARTIFACT_XZ_PREFIX: &str = "cadmus-kobo-xz-pr";
#[cfg(any(test, not(feature = "test")))]
pub(crate) const ARTIFACT_PREFIX: &str = "cadmus-kobo-pr";
#[cfg(any(test, feature = "test"))]
pub(crate) const ARTIFACT_XZ_TEST_PREFIX: &str = "cadmus-kobo-xz-test-pr";
#[cfg(any(test, feature = "test"))]
pub(crate) const ARTIFACT_TEST_PREFIX: &str = "cadmus-kobo-test-pr";

/// Artifact name bases, completed with the 7-character commit of a Main
/// branch Build.
#[cfg(not(feature = "test"))]
const ARTIFACT_XZ_BASE: &str = "cadmus-kobo-xz";
#[cfg(not(feature = "test"))]
const ARTIFACT_BASE: &str = "cadmus-kobo";
#[cfg(feature = "test")]
const ARTIFACT_XZ_TEST_BASE: &str = "cadmus-kobo-xz-test";
#[cfg(feature = "test")]
const ARTIFACT_TEST_BASE: &str = "cadmus-kobo-test";

/// Which artifact name a Build status looks for.
#[derive(Debug, Clone, Copy)]
enum ArtifactScope {
    PullRequest(u32),
    Commit,
}

/// Progress of the Kobo build job, not of the whole workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BuildStatus {
    /// The Kobo job succeeded and its artifact is still present.
    Ready {
        run_id: u64,
        finished: Option<DateTime<Utc>>,
    },
    /// The Kobo job is running.
    Building {
        run_id: u64,
        steps_done: u32,
        steps_total: u32,
        started: Option<DateTime<Utc>>,
    },
    /// The Kobo job completed without success.
    Failed { finished: Option<DateTime<Utc>> },
    /// There is nothing to install; the reason says why.
    None(NoBuildReason),
}

/// Why a commit has no installable Build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoBuildReason {
    /// The Kobo job did not run for this commit.
    Skipped,
    /// The Build artifact is past its retention.
    Expired,
    /// The Kobo job has not started.
    Waiting,
}

impl BuildStatus {
    /// Whether no further progress is expected from this Build status.
    pub(crate) fn is_final(&self) -> bool {
        match self {
            Self::Ready { .. } | Self::Failed { .. } => true,
            Self::None(reason) => !matches!(reason, NoBuildReason::Waiting),
            Self::Building { .. } => false,
        }
    }
}

/// The Kobo job name this build of Cadmus looks for.
pub(crate) fn kobo_job_name() -> &'static str {
    cfg_select! {
        feature = "test" => { KOBO_TEST_JOB }
        _ => { KOBO_JOB }
    }
}

/// One exact installable Build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Build {
    pub run_id: u64,
    pub head_sha: String,
    pub finished: Option<DateTime<Utc>>,
}

/// The Main branch entry: the newest push run and an older ready Build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MainBranchStatus {
    pub head_sha: Option<String>,
    pub commit: Option<String>,
    pub status: BuildStatus,
    pub latest_ready: Option<Build>,
}

impl GithubClient {
    /// Build status of a Pull request's head commit.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(crate) async fn pull_request_build_status(
        &self,
        number: u32,
        head_sha: &str,
    ) -> Result<BuildStatus, ApiCallError> {
        self.build_status_for_commit(
            head_sha,
            ArtifactScope::PullRequest(number),
            kobo_job_name(),
        )
        .await
    }

    /// Build status of the newest `cargo.yml` push run on `branch`, with an
    /// older ready Build when the newest one is building or failed.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(crate) async fn main_branch_status(
        &self,
        branch: &str,
    ) -> Result<MainBranchStatus, ApiCallError> {
        let encoded = utf8_percent_encode(branch, NON_ALPHANUMERIC);
        let url = self.repo_url(&format!(
            "/actions/workflows/cargo.yml/runs?branch={encoded}&event=push&per_page=1"
        ));
        let runs: BuildRunsResponse = self.get_json(&url).await?;
        let Some(run) = runs.workflow_runs.into_iter().next() else {
            return Ok(MainBranchStatus {
                head_sha: None,
                commit: None,
                status: BuildStatus::None(NoBuildReason::Skipped),
                latest_ready: None,
            });
        };

        let head_sha = run.head_sha.clone();
        let commit = run
            .head_commit
            .as_ref()
            .and_then(|commit| commit.message.as_deref())
            .and_then(|message| message.lines().next())
            .map(str::to_owned);
        let status = self
            .status_for_run(&run, ArtifactScope::Commit, kobo_job_name())
            .await?;
        let latest_ready = if matches!(
            status,
            BuildStatus::Building { .. } | BuildStatus::Failed { .. }
        ) {
            self.latest_ready_build(branch).await?
        } else {
            None
        };

        Ok(MainBranchStatus {
            head_sha,
            commit,
            status,
            latest_ready,
        })
    }

    /// Resolves the newest `Cargo` Pull request run for `head_sha`.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn build_status_for_commit(
        &self,
        head_sha: &str,
        scope: ArtifactScope,
        job_name: &str,
    ) -> Result<BuildStatus, ApiCallError> {
        let url = self.repo_url(&format!(
            "/actions/runs?head_sha={head_sha}&event=pull_request&per_page=30"
        ));
        let runs: BuildRunsResponse = self.get_json(&url).await?;
        let Some(run) = runs.workflow_runs.iter().find(|run| run.name == "Cargo") else {
            return Ok(BuildStatus::None(NoBuildReason::Waiting));
        };
        self.status_for_run(run, scope, job_name).await
    }

    /// Applies the Build status table to one workflow run.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn status_for_run(
        &self,
        run: &super::types::BuildRun,
        scope: ArtifactScope,
        job_name: &str,
    ) -> Result<BuildStatus, ApiCallError> {
        if is_queued(&run.status) {
            return Ok(BuildStatus::None(NoBuildReason::Waiting));
        }

        let url = self.repo_url(&format!("/actions/runs/{}/jobs?per_page=100", run.id));
        let jobs: WorkflowJobsResponse = self.get_json(&url).await?;
        let Some(job) = jobs.jobs.iter().find(|job| job.name == job_name) else {
            return Ok(if run.status == "completed" {
                BuildStatus::None(NoBuildReason::Skipped)
            } else {
                BuildStatus::None(NoBuildReason::Waiting)
            });
        };
        self.status_for_job(run, job, scope).await
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn status_for_job(
        &self,
        run: &super::types::BuildRun,
        job: &WorkflowJob,
        scope: ArtifactScope,
    ) -> Result<BuildStatus, ApiCallError> {
        match job.status.as_str() {
            status if is_queued(status) => Ok(BuildStatus::None(NoBuildReason::Waiting)),
            "in_progress" => {
                let steps_total = job.steps.len() as u32;
                let steps_done = job
                    .steps
                    .iter()
                    .filter(|step| step.status == "completed")
                    .count() as u32;
                Ok(BuildStatus::Building {
                    run_id: run.id,
                    steps_done,
                    steps_total,
                    started: job.started_at,
                })
            }
            "completed" => {
                let finished = job.completed_at.or(run.updated_at);
                if job.conclusion.as_deref() == Some("skipped") {
                    return Ok(BuildStatus::None(NoBuildReason::Skipped));
                }
                if job.conclusion.as_deref() == Some("success") {
                    let head_sha = run.head_sha.as_deref().unwrap_or_default();
                    if self.artifact_present(run.id, scope, head_sha).await? {
                        Ok(BuildStatus::Ready {
                            run_id: run.id,
                            finished,
                        })
                    } else {
                        Ok(BuildStatus::None(NoBuildReason::Expired))
                    }
                } else {
                    Ok(BuildStatus::Failed { finished })
                }
            }
            _ => Ok(BuildStatus::None(NoBuildReason::Waiting)),
        }
    }

    /// Whether the run still holds an unexpired Kobo artifact.
    ///
    /// Only called for runs whose Kobo job succeeded, so a missing artifact
    /// means it expired rather than was never uploaded.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn artifact_present(
        &self,
        run_id: u64,
        scope: ArtifactScope,
        head_sha: &str,
    ) -> Result<bool, ApiCallError> {
        let (xz, legacy) = artifact_prefixes(scope, head_sha);
        let url = self.repo_url(&format!("/actions/runs/{run_id}/artifacts?per_page=50"));
        let artifacts: ArtifactsResponse = self.get_json(&url).await?;
        Ok(artifacts.artifacts.iter().any(|artifact| {
            !artifact.expired
                && (artifact.name.starts_with(&xz) || artifact.name.starts_with(&legacy))
        }))
    }

    /// The newest recent push run on `branch` whose Kobo build job is ready.
    ///
    /// The query does not filter by the workflow's overall status: another
    /// job in the run (for example the test job) may have failed while the
    /// Kobo job still produced an installable artifact.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn latest_ready_build(&self, branch: &str) -> Result<Option<Build>, ApiCallError> {
        let encoded = utf8_percent_encode(branch, NON_ALPHANUMERIC);
        let url = self.repo_url(&format!(
            "/actions/workflows/cargo.yml/runs?branch={encoded}&event=push&per_page=10"
        ));
        let runs: BuildRunsResponse = self.get_json(&url).await?;
        for run in &runs.workflow_runs {
            if let BuildStatus::Ready { run_id, finished } = self
                .status_for_run(run, ArtifactScope::Commit, kobo_job_name())
                .await?
            {
                return Ok(Some(Build {
                    run_id,
                    head_sha: run.head_sha.clone().unwrap_or_default(),
                    finished,
                }));
            }
        }
        Ok(None)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn get_json<T: DeserializeOwned>(&self, url: &str) -> Result<T, ApiCallError> {
        Ok(self.api_get(url).send().await?.error_for_status()?.json()?)
    }
}

fn is_queued(status: &str) -> bool {
    matches!(status, "queued" | "requested" | "waiting" | "pending")
}

/// Artifact name prefixes for one Build, xz first.
fn artifact_prefixes(scope: ArtifactScope, head_sha: &str) -> (String, String) {
    match scope {
        ArtifactScope::PullRequest(number) => cfg_select! {
            feature = "test" => {
                (
                    format!("{ARTIFACT_XZ_TEST_PREFIX}{number}"),
                    format!("{ARTIFACT_TEST_PREFIX}{number}"),
                )
            }
            _ => {
                (
                    format!("{ARTIFACT_XZ_PREFIX}{number}"),
                    format!("{ARTIFACT_PREFIX}{number}"),
                )
            }
        },
        ArtifactScope::Commit => {
            let short_sha: String = head_sha.chars().take(7).collect();
            cfg_select! {
                feature = "test" => {
                    (
                        format!("{ARTIFACT_XZ_TEST_BASE}-{short_sha}"),
                        format!("{ARTIFACT_TEST_BASE}-{short_sha}"),
                    )
                }
                _ => {
                    (
                        format!("{ARTIFACT_XZ_BASE}-{short_sha}"),
                        format!("{ARTIFACT_BASE}-{short_sha}"),
                    )
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::github::test_support::{MockGithub, MockResponse};
    use secrecy::SecretString;

    const HEAD_SHA: &str = "0123456789abcdef0123456789abcdef01234567";

    fn client(server: &MockGithub) -> GithubClient {
        crate::crypto::init_crypto_provider();
        GithubClient::new(Some(SecretString::from("test_token")))
            .expect("client build")
            .with_api_base(server.base_uri())
    }

    fn runs(body: &str) -> MockResponse {
        MockResponse::json(format!(r#"{{"workflow_runs":[{body}]}}"#))
    }

    fn jobs(body: &str) -> MockResponse {
        MockResponse::json(format!(r#"{{"jobs":[{body}]}}"#))
    }

    fn artifacts(body: &str) -> MockResponse {
        MockResponse::json(format!(r#"{{"artifacts":[{body}]}}"#))
    }

    fn run(id: u64, status: &str, conclusion: Option<&str>) -> String {
        let conclusion = match conclusion {
            Some(conclusion) => format!(r#""{conclusion}""#),
            None => "null".to_owned(),
        };
        format!(
            r#"{{"name":"Cargo","id":{id},"status":"{status}","conclusion":{conclusion},"head_sha":"{HEAD_SHA}","updated_at":"2026-01-01T00:10:00Z","head_commit":{{"message":"fix: a thing\n\nbody"}}}}"#
        )
    }

    fn job(name: &str, status: &str, conclusion: Option<&str>, steps: &str) -> String {
        let conclusion = match conclusion {
            Some(conclusion) => format!(r#""{conclusion}""#),
            None => "null".to_owned(),
        };
        format!(
            r#"{{"name":"{name}","status":"{status}","conclusion":{conclusion},"started_at":"2026-01-01T00:01:00Z","completed_at":"2026-01-01T00:09:00Z","steps":[{steps}]}}"#
        )
    }

    fn step(status: &str) -> String {
        format!(r#"{{"status":"{status}"}}"#)
    }

    fn pr_artifact(name: &str, expired: bool) -> String {
        format!(r#"{{"name":"{name}","id":9,"size_in_bytes":100,"expired":{expired}}}"#)
    }

    fn pr_scope() -> ArtifactScope {
        ArtifactScope::PullRequest(42)
    }

    fn pr_xz_artifact_name() -> &'static str {
        if cfg!(feature = "test") {
            "cadmus-kobo-xz-test-pr42-0123456"
        } else {
            "cadmus-kobo-xz-pr42-0123456"
        }
    }

    fn pr_legacy_artifact_name() -> &'static str {
        if cfg!(feature = "test") {
            "cadmus-kobo-test-pr42-0123456"
        } else {
            "cadmus-kobo-pr42-0123456"
        }
    }

    /// Serves runs, jobs and artifacts for `run_id`.
    async fn server(
        run_body: String,
        job_body: String,
        artifact_body: Option<String>,
    ) -> MockGithub {
        MockGithub::start(move |target| {
            if target.starts_with("/repos/") && target.contains("/actions/runs?") {
                runs(&run_body)
            } else if target.contains("/jobs?") {
                jobs(&job_body)
            } else if target.contains("/artifacts?") {
                artifacts(artifact_body.as_deref().unwrap_or(""))
            } else {
                MockResponse::not_found()
            }
        })
        .await
    }

    #[test]
    fn the_job_name_follows_the_test_feature() {
        let expected = cfg_select! {
            feature = "test" => { KOBO_TEST_JOB }
            _ => { KOBO_JOB }
        };
        assert_eq!(kobo_job_name(), expected);
    }

    #[test]
    fn only_finished_statuses_are_final() {
        let cases = [
            (
                BuildStatus::Ready {
                    run_id: 1,
                    finished: None,
                },
                true,
            ),
            (BuildStatus::Failed { finished: None }, true),
            (BuildStatus::None(NoBuildReason::Skipped), true),
            (BuildStatus::None(NoBuildReason::Expired), true),
            (BuildStatus::None(NoBuildReason::Waiting), false),
            (
                BuildStatus::Building {
                    run_id: 1,
                    steps_done: 0,
                    steps_total: 1,
                    started: None,
                },
                false,
            ),
        ];
        for (status, expected) in cases {
            assert_eq!(status.is_final(), expected, "{status:?}");
        }
    }

    #[tokio::test]
    async fn a_completed_run_without_the_kobo_job_is_skipped() {
        let server = server(
            run(1, "completed", Some("success")),
            job("clippy", "completed", Some("success"), ""),
            None,
        )
        .await;
        let status = client(&server)
            .build_status_for_commit(HEAD_SHA, pr_scope(), KOBO_JOB)
            .await
            .expect("status");
        assert_eq!(status, BuildStatus::None(NoBuildReason::Skipped));
    }

    #[tokio::test]
    async fn a_queued_run_is_waiting() {
        let server = server(run(2, "queued", None), String::new(), None).await;
        let status = client(&server)
            .build_status_for_commit(HEAD_SHA, pr_scope(), KOBO_JOB)
            .await
            .expect("status");
        assert_eq!(status, BuildStatus::None(NoBuildReason::Waiting));
    }

    #[tokio::test]
    async fn a_started_run_without_the_job_is_waiting() {
        let server = server(
            run(3, "in_progress", None),
            job("clippy", "in_progress", None, &step("completed")),
            None,
        )
        .await;
        let status = client(&server)
            .build_status_for_commit(HEAD_SHA, pr_scope(), KOBO_JOB)
            .await
            .expect("status");
        assert_eq!(status, BuildStatus::None(NoBuildReason::Waiting));
    }

    #[tokio::test]
    async fn a_queued_kobo_job_is_waiting() {
        let server = server(
            run(11, "in_progress", None),
            job(KOBO_JOB, "queued", None, ""),
            None,
        )
        .await;
        let status = client(&server)
            .build_status_for_commit(HEAD_SHA, pr_scope(), KOBO_JOB)
            .await
            .expect("status");
        assert_eq!(status, BuildStatus::None(NoBuildReason::Waiting));
    }

    #[tokio::test]
    async fn a_skipped_kobo_job_is_skipped() {
        let server = server(
            run(12, "completed", Some("success")),
            job(KOBO_JOB, "completed", Some("skipped"), ""),
            None,
        )
        .await;
        let status = client(&server)
            .build_status_for_commit(HEAD_SHA, pr_scope(), KOBO_JOB)
            .await
            .expect("status");
        assert_eq!(status, BuildStatus::None(NoBuildReason::Skipped));
    }

    #[tokio::test]
    async fn an_in_progress_job_reports_steps_and_start() {
        let steps = format!(
            "{},{},{}",
            step("completed"),
            step("completed"),
            step("in_progress")
        );
        let server = server(
            run(4, "in_progress", None),
            job(KOBO_JOB, "in_progress", None, &steps),
            None,
        )
        .await;
        let status = client(&server)
            .build_status_for_commit(HEAD_SHA, pr_scope(), KOBO_JOB)
            .await
            .expect("status");
        assert_eq!(
            status,
            BuildStatus::Building {
                run_id: 4,
                steps_done: 2,
                steps_total: 3,
                started: Some(
                    "2026-01-01T00:01:00Z"
                        .parse::<DateTime<Utc>>()
                        .expect("timestamp")
                ),
            }
        );
    }

    #[tokio::test]
    async fn a_failed_job_is_failed() {
        let server = server(
            run(5, "completed", Some("failure")),
            job(KOBO_JOB, "completed", Some("failure"), &step("completed")),
            None,
        )
        .await;
        let status = client(&server)
            .build_status_for_commit(HEAD_SHA, pr_scope(), KOBO_JOB)
            .await
            .expect("status");
        assert_eq!(
            status,
            BuildStatus::Failed {
                finished: Some(
                    "2026-01-01T00:09:00Z"
                        .parse::<DateTime<Utc>>()
                        .expect("timestamp")
                ),
            }
        );
    }

    #[tokio::test]
    async fn a_successful_job_with_an_artifact_is_ready() {
        let server = server(
            run(6, "completed", Some("success")),
            job(KOBO_JOB, "completed", Some("success"), &step("completed")),
            Some(pr_artifact(pr_xz_artifact_name(), false)),
        )
        .await;
        let status = client(&server)
            .build_status_for_commit(HEAD_SHA, pr_scope(), KOBO_JOB)
            .await
            .expect("status");
        assert!(matches!(status, BuildStatus::Ready { run_id: 6, .. }));
    }

    #[tokio::test]
    async fn an_artifact_past_retention_is_expired() {
        let server = server(
            run(7, "completed", Some("success")),
            job(KOBO_JOB, "completed", Some("success"), &step("completed")),
            Some(pr_artifact(pr_legacy_artifact_name(), true)),
        )
        .await;
        let status = client(&server)
            .build_status_for_commit(HEAD_SHA, pr_scope(), KOBO_JOB)
            .await
            .expect("status");
        assert_eq!(status, BuildStatus::None(NoBuildReason::Expired));
    }

    #[tokio::test]
    async fn a_missing_artifact_after_success_is_expired() {
        let server = server(
            run(8, "completed", Some("success")),
            job(KOBO_JOB, "completed", Some("success"), &step("completed")),
            None,
        )
        .await;
        let status = client(&server)
            .build_status_for_commit(HEAD_SHA, pr_scope(), KOBO_JOB)
            .await
            .expect("status");
        assert_eq!(status, BuildStatus::None(NoBuildReason::Expired));
    }

    #[tokio::test]
    async fn a_failed_test_job_leaves_the_kobo_build_ready() {
        let jobs = format!(
            "{},{}",
            job(KOBO_JOB, "completed", Some("success"), &step("completed")),
            job(
                KOBO_TEST_JOB,
                "completed",
                Some("failure"),
                &step("completed")
            )
        );
        let server = server(
            run(9, "completed", Some("success")),
            jobs,
            Some(pr_artifact(pr_xz_artifact_name(), false)),
        )
        .await;
        let status = client(&server)
            .build_status_for_commit(HEAD_SHA, pr_scope(), KOBO_JOB)
            .await
            .expect("status");
        assert!(matches!(status, BuildStatus::Ready { run_id: 9, .. }));
    }

    #[tokio::test]
    async fn the_test_job_is_used_when_asked_for() {
        let jobs = format!(
            "{},{}",
            job(KOBO_JOB, "completed", Some("failure"), &step("completed")),
            job(
                KOBO_TEST_JOB,
                "completed",
                Some("success"),
                &step("completed")
            )
        );
        let server = server(
            run(10, "completed", Some("success")),
            jobs,
            Some(pr_artifact(pr_xz_artifact_name(), false)),
        )
        .await;
        let status = client(&server)
            .build_status_for_commit(HEAD_SHA, pr_scope(), KOBO_TEST_JOB)
            .await
            .expect("status");
        assert!(matches!(status, BuildStatus::Ready { run_id: 10, .. }));
    }

    const WORKFLOW: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../.github/workflows/cargo.yml"
    ));

    /// Splits the `jobs:` mapping into `(job name, block)` pairs.
    fn workflow_jobs(workflow: &str) -> Vec<(&str, &str)> {
        let mut jobs = Vec::new();
        let mut in_jobs = false;
        let mut current: Option<(&str, usize)> = None;
        let mut offset = 0;
        for line in workflow.split_inclusive('\n') {
            if line.trim() == "jobs:" {
                in_jobs = true;
                offset += line.len();
                continue;
            }
            if in_jobs {
                let starts_job = line.starts_with("  ") && !line.starts_with("   ");
                if starts_job && line.trim_end().ends_with(':') {
                    if let Some((name, start)) = current.take() {
                        jobs.push((name, &workflow[start..offset]));
                    }
                    let name = line.trim().trim_end_matches(':');
                    current = Some((name, offset + line.len()));
                }
            }
            offset += line.len();
        }
        if let Some((name, start)) = current {
            jobs.push((name, &workflow[start..]));
        }
        jobs
    }

    fn upload_names(block: &str) -> Vec<String> {
        block
            .lines()
            .filter_map(|line| line.trim().strip_prefix("name: "))
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn the_workflow_still_defines_the_kobo_jobs() {
        let jobs = workflow_jobs(WORKFLOW);
        let names: Vec<&str> = jobs.iter().map(|(name, _)| *name).collect();
        assert!(
            names.contains(&KOBO_JOB),
            "cargo.yml no longer defines {KOBO_JOB}: {names:?}"
        );
        assert!(
            names.contains(&KOBO_TEST_JOB),
            "cargo.yml no longer defines {KOBO_TEST_JOB}: {names:?}"
        );
    }

    #[test]
    fn the_workflow_uploads_the_artifact_prefixes_the_device_expects() {
        let jobs = workflow_jobs(WORKFLOW);
        let block = |name: &str| {
            jobs.iter()
                .find(|(job, _)| *job == name)
                .map(|(_, block)| *block)
                .unwrap_or_else(|| panic!("cargo.yml has no {name} job"))
        };

        let kobo_uploads = upload_names(block(KOBO_JOB));
        let test_uploads = upload_names(block(KOBO_TEST_JOB));

        let upload_base = |names: &[String], prefix: &str| {
            names
                .iter()
                .find(|name| name.starts_with(prefix))
                .unwrap_or_else(|| panic!("no upload starting with {prefix}: {names:?}"))
                .split("-${{")
                .next()
                .expect("upload template has no suffix expression")
                .to_owned()
        };

        assert_eq!(
            ARTIFACT_XZ_PREFIX,
            format!("{}-pr", upload_base(&kobo_uploads, "cadmus-kobo-xz-${{")),
            "the device xz prefix must extend the workflow upload name"
        );
        assert_eq!(
            ARTIFACT_PREFIX,
            format!("{}-pr", upload_base(&kobo_uploads, "cadmus-kobo-${{")),
            "the device gzip prefix must extend the workflow upload name"
        );
        assert_eq!(
            ARTIFACT_XZ_TEST_PREFIX,
            format!(
                "{}-pr",
                upload_base(&test_uploads, "cadmus-kobo-xz-test-${{")
            ),
            "the device test xz prefix must extend the workflow upload name"
        );
        assert_eq!(
            ARTIFACT_TEST_PREFIX,
            format!("{}-pr", upload_base(&test_uploads, "cadmus-kobo-test-${{")),
            "the device test gzip prefix must extend the workflow upload name"
        );
    }

    /// Serves the newest push run, its jobs and the fallback run list.
    async fn main_server(
        newest: String,
        newest_jobs: String,
        artifact_body: String,
        older_success: Option<(u64, String, String)>,
    ) -> MockGithub {
        MockGithub::start(move |target| {
            if target.contains("/jobs?") {
                match &older_success {
                    Some((run_id, _, jobs_body))
                        if target.contains(&format!("/runs/{run_id}/")) =>
                    {
                        jobs(jobs_body)
                    }
                    _ => jobs(&newest_jobs),
                }
            } else if target.contains("per_page=10") {
                match &older_success {
                    Some((_, run, _)) => runs(run),
                    None => runs(""),
                }
            } else if target.contains("/actions/workflows/cargo.yml/runs?") {
                runs(&newest)
            } else if target.contains("/artifacts?") {
                artifacts(&artifact_body)
            } else {
                MockResponse::not_found()
            }
        })
        .await
    }

    #[tokio::test]
    async fn the_main_branch_reports_a_ready_newest_run() {
        let server = main_server(
            run(20, "completed", Some("success")),
            job(
                kobo_job_name(),
                "completed",
                Some("success"),
                &step("completed"),
            ),
            pr_artifact_commit(false),
            None,
        )
        .await;
        let status = client(&server)
            .main_branch_status("main")
            .await
            .expect("status");
        assert_eq!(status.head_sha.as_deref(), Some(HEAD_SHA));
        assert_eq!(status.commit.as_deref(), Some("fix: a thing"));
        assert!(matches!(
            status.status,
            BuildStatus::Ready { run_id: 20, .. }
        ));
        assert!(status.latest_ready.is_none());
    }

    #[tokio::test]
    async fn a_building_main_branch_offers_the_older_ready_build() {
        let older_jobs = job(
            kobo_job_name(),
            "completed",
            Some("success"),
            &step("completed"),
        );
        let server = main_server(
            run(21, "in_progress", None),
            job(kobo_job_name(), "in_progress", None, &step("completed")),
            pr_artifact_commit(false),
            Some((19, run(19, "completed", Some("success")), older_jobs)),
        )
        .await;
        let status = client(&server)
            .main_branch_status("main")
            .await
            .expect("status");
        assert!(matches!(
            status.status,
            BuildStatus::Building { run_id: 21, .. }
        ));
        let ready = status.latest_ready.expect("older ready build");
        assert_eq!(ready.run_id, 19);
        assert_eq!(ready.head_sha, HEAD_SHA);
    }

    #[tokio::test]
    async fn a_failed_workflow_with_a_ready_kobo_job_is_offered_by_the_fallback() {
        let older_jobs = job(
            kobo_job_name(),
            "completed",
            Some("success"),
            &step("completed"),
        );
        let server = main_server(
            run(24, "in_progress", None),
            job(kobo_job_name(), "in_progress", None, &step("completed")),
            pr_artifact_commit(false),
            Some((23, run(23, "completed", Some("failure")), older_jobs)),
        )
        .await;
        let status = client(&server)
            .main_branch_status("main")
            .await
            .expect("status");
        let ready = status
            .latest_ready
            .expect("the fallback must judge the Kobo job, not the workflow status");
        assert_eq!(ready.run_id, 23);
    }

    #[tokio::test]
    async fn a_building_main_branch_without_an_older_ready_build_has_none() {
        let server = main_server(
            run(22, "in_progress", None),
            job(kobo_job_name(), "in_progress", None, &step("completed")),
            pr_artifact_commit(false),
            None,
        )
        .await;
        let status = client(&server)
            .main_branch_status("main")
            .await
            .expect("status");
        assert!(matches!(
            status.status,
            BuildStatus::Building { run_id: 22, .. }
        ));
        assert!(status.latest_ready.is_none());
    }

    fn pr_artifact_commit(expired: bool) -> String {
        let name = if cfg!(feature = "test") {
            "cadmus-kobo-xz-test-0123456"
        } else {
            "cadmus-kobo-xz-0123456"
        };
        format!(r#"{{"name":"{name}","id":9,"size_in_bytes":100,"expired":{expired}}}"#)
    }
}
