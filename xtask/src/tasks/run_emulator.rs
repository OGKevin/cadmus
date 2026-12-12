//! `cadmuscli run-emulator` — run the Cadmus emulator.
//!
//! Ensures host SQLite and the embedded documentation EPUB are ready, then
//! launches `cargo run -p cadmus --features emulator`. Any extra arguments are
//! forwarded to the cargo invocation. Other native dependencies (MuPDF,
//! libwebp) are built automatically by `build.rs`.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;
use clap::Args;

use super::docs::{self, DocsArgs};
use super::util::{cmd, sqlite_preflight, workspace};

/// Arguments for `cadmuscli run-emulator`.
#[derive(Debug, Args)]
pub struct RunEmulatorArgs {
    /// Cargo feature flags forwarded to `cargo run -p cadmus` (emulator is always enabled).
    #[arg(long)]
    pub features: Option<String>,

    /// Extra arguments forwarded to `cargo run -p cadmus`.
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    pub extra: Vec<String>,
}

/// Returns `true` when the documentation site embedded by the debug build exists.
fn site_built(root: &Path) -> bool {
    root.join("website/out").exists()
}

/// Returns `true` when the documentation guide embedded by the debug build exists.
///
/// The guide EPUB is a separate mdBook output from the website export: the
/// export can remain while the guide is missing, and the debug build reads the
/// guide from disk on the first open.
fn guide_built(root: &Path) -> bool {
    root.join("docs/book/epub/Cadmus Documentation.epub")
        .exists()
}

fn emulator_features(extra: Option<&str>) -> String {
    let mut features = BTreeSet::from(["emulator"]);
    if let Some(extra) = extra {
        for part in extra.split([',', '+']) {
            let part = part.trim();
            if !part.is_empty() {
                features.insert(part);
            }
        }
    }
    features.into_iter().collect::<Vec<_>>().join(",")
}

/// Ensures host SQLite and documentation are built then launches the emulator.
pub fn run(args: RunEmulatorArgs) -> Result<()> {
    let root = workspace::root()?;

    sqlite_preflight::ensure_host(&root)?;

    if !site_built(&root) {
        println!("Documentation site not found — building it…");
        docs::run(DocsArgs { mdbook_only: false })?;
    } else if !guide_built(&root) {
        println!("Documentation guide not found — building the mdBook…");
        docs::run(DocsArgs { mdbook_only: true })?;
    }

    let features = emulator_features(args.features.as_deref());
    let mut cargo_args = vec!["run", "-p", "cadmus", "--features", features.as_str()];

    let extra_refs: Vec<&str> = args.extra.iter().map(String::as_str).collect();
    cargo_args.extend_from_slice(&extra_refs);

    cmd::run("cargo", &cargo_args, &root, &[])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emulator_features_defaults_to_emulator() {
        assert_eq!(emulator_features(None), "emulator");
    }

    #[test]
    fn emulator_features_merges_extra_features() {
        assert_eq!(
            emulator_features(Some("telemetry,test")),
            "emulator,telemetry,test"
        );
    }

    #[test]
    fn emulator_features_deduplicates_emulator() {
        assert_eq!(emulator_features(Some("emulator,test")), "emulator,test");
    }

    #[test]
    fn site_and_guide_are_checked_separately() {
        let root = tempfile::tempdir().unwrap();
        assert!(!site_built(root.path()));
        assert!(!guide_built(root.path()));

        std::fs::create_dir_all(root.path().join("website/out")).unwrap();
        assert!(site_built(root.path()));
        assert!(!guide_built(root.path()));

        let guide = root.path().join("docs/book/epub");
        std::fs::create_dir_all(&guide).unwrap();
        std::fs::write(guide.join("Cadmus Documentation.epub"), b"epub").unwrap();
        assert!(guide_built(root.path()));
    }
}
