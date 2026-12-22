//! `cadmuscli ci` — tasks that run exclusively in CI environments.
//!
//! These tasks handle CI-specific work that would be awkward to express as
//! GitHub Actions YAML steps.
//!
//! ## Subcommands
//!
//! | Subcommand | Description |
//! |------------|-------------|
//! | `matrix` | Emit a GitHub Actions dynamic feature matrix JSON |
//! | `clippy-report` | Deduplicate clippy JSON artifacts for reviewdog posting |

pub mod clippy_report;
pub mod matrix;

use anyhow::Result;
use clap::{Args, Subcommand};

use clippy_report::ClippyReportArgs;

/// Arguments for `cadmuscli ci`.
#[derive(Debug, Args)]
pub struct CiArgs {
    #[command(subcommand)]
    pub command: CiCommand,
}

/// Subcommands available under `cadmuscli ci`.
#[derive(Debug, Subcommand)]
pub enum CiCommand {
    /// Deduplicate clippy JSON artifacts and post a single reviewdog report.
    ///
    /// Reads every `.json` file produced by `cadmuscli clippy --save-json`
    /// from `--artifacts-dir`, deduplicates diagnostics across feature labels,
    /// and pipes the unique set through `reviewdog` once using the
    /// `github-pr-review` reporter.
    ClippyReport(ClippyReportArgs),

    /// Scan workspace Cargo.toml files and emit a GitHub Actions dynamic matrix JSON.
    ///
    /// Writes `matrix=<json>` to `$GITHUB_OUTPUT` (or stdout when run locally).
    /// Consume the output with `fromJson(needs.<job>.outputs.matrix)`.
    Matrix,
}

/// Dispatches `cadmuscli ci <subcommand>`.
///
/// # Errors
///
/// Propagates any error returned by the selected subcommand.
pub fn run(args: CiArgs) -> Result<()> {
    match args.command {
        CiCommand::ClippyReport(args) => clippy_report::run(args),
        CiCommand::Matrix => matrix::run(),
    }
}
