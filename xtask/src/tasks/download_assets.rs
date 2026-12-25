//! `cadmuscli download-assets` — download static assets from the Plato release.
//!
//! The Cadmus distribution requires several directories of static assets
//! (`bin/`, `resources/`, `hyphenation-patterns/`) that are not stored in the
//! repository and are not included in the Cadmus release artifact.
//!
//! # Temporary workaround
//!
//! These assets are sourced from the upstream [Plato] release zip until
//! [issue #64] is resolved.  Once Cadmus builds these directories from source
//! as part of `cadmuscli build-kobo`, this entire task becomes unnecessary
//! and should be removed along with the CI step that calls it.
//!
//! [Plato]: https://github.com/baskerville/plato
//! [issue #64]: https://github.com/OGKevin/cadmus/issues/64
//!
//! ## Caching
//!
//! Extracted asset directories are cached under `.cache/plato-assets/<version>/`
//! so that CI can restore them with a version-keyed cache and avoid re-downloading
//! the zip on every run.  The workspace-level directories (`bin/`, `resources/`,
//! `hyphenation-patterns/`) are populated by copying from the cache directory.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};

use super::util::{fs, github, workspace};

/// The Plato GitHub repository in `owner/name` format.
///
/// Asset directories are sourced from here until issue #64 is resolved.
const PLATO_REPO: &str = "baskerville/plato";

/// The pinned Plato release version.
///
/// Tracked by Renovate via a regex manager in `renovate.json`.  Update this
/// constant when a new Plato release is available.
pub const PLATO_VERSION: &str = "0.9.45";

/// Directories extracted from the Plato release zip into the workspace root.
const ASSET_DIRS: &[&str] = &["bin", "resources", "hyphenation-patterns"];

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Downloads static asset directories from the pinned Plato release.
///
/// Checks `.cache/plato-assets/<version>/` first.  If the cache directory
/// already contains all required asset directories, they are copied from there
/// without hitting the network.  Otherwise the release zip is downloaded,
/// the directories are extracted into the cache, and then copied to the
/// workspace root.
///
/// These directories must exist before Kobo builds that generate compile-time
/// bundled asset metadata, otherwise the generated list will be incomplete.
///
/// Workspace-level directories that already exist are left untouched.
///
/// # Errors
///
/// Returns an error if the GitHub API request fails, the download fails, or
/// extraction fails.
pub async fn run() -> Result<()> {
    let (root, missing) = crate::blocking(|| {
        let root = workspace::root()?;
        let missing: Vec<&'static str> = ASSET_DIRS
            .iter()
            .copied()
            .filter(|dir| !root.join(dir).exists())
            .collect();
        Ok((root, missing))
    })
    .await?;

    if missing.is_empty() {
        println!("All asset directories already present, skipping download.");
        return Ok(());
    }

    let cache_dir = root.join(format!(".cache/plato-assets/{PLATO_VERSION}"));

    let restored = crate::blocking({
        let root = root.clone();
        let cache_dir = cache_dir.clone();
        let missing = missing.clone();
        move || -> Result<bool> {
            if cache_dir.exists() && all_dirs_cached(&cache_dir) {
                println!("Restoring assets from cache (.cache/plato-assets/{PLATO_VERSION})…");
                copy_from_cache(&cache_dir, &root, &missing)?;
                return Ok(true);
            }
            Ok(false)
        }
    })
    .await?;

    if restored {
        return Ok(());
    }

    let asset_name = format!("plato-{PLATO_VERSION}.zip");
    let asset = github::fetch_release_asset(PLATO_REPO, PLATO_VERSION, &asset_name).await?;

    println!("Downloading {asset_name} from Plato {PLATO_VERSION}…");

    let archive = root.join(&asset_name);
    github::download_asset(&asset, &archive)
        .await
        .context("failed to download Plato release archive")?;

    crate::blocking(move || {
        if cache_dir.symlink_metadata().is_ok() && !all_dirs_cached(&cache_dir) {
            std::fs::remove_dir_all(&cache_dir)
                .with_context(|| format!("failed to replace partial {}", cache_dir.display()))?;
        }
        let extracted = populate_atomically(&cache_dir, |temp| {
            fs::extract_zip_paths(&archive, temp, ASSET_DIRS)
                .context("failed to extract asset directories from Plato release archive")
        });
        std::fs::remove_file(&archive).ok();
        extracted?;

        copy_from_cache(&cache_dir, &root, &missing)?;

        for dir in &missing {
            println!("Extracted {dir}/");
        }
        Ok(())
    })
    .await
}

/// Returns `true` if every asset directory is present in `cache_dir`.
fn all_dirs_cached(cache_dir: &Path) -> bool {
    ASSET_DIRS.iter().all(|dir| cache_dir.join(dir).exists())
}

/// Copies asset directories from `cache_dir` into `dest` for each name in `dirs`.
fn copy_from_cache(cache_dir: &Path, dest: &Path, dirs: &[&str]) -> Result<()> {
    for dir in dirs {
        let src = cache_dir.join(dir);
        let dst = dest.join(dir);
        let installed = populate_atomically(&dst, |temp| {
            fs::copy_dir_all(&src, temp)
                .with_context(|| format!("failed to copy {dir}/ from cache to workspace"))
        })?;
        if installed {
            println!("Restored {dir}/ from cache");
        }
    }
    Ok(())
}

/// Populates `destination` through a temporary sibling directory and renames
/// it into place, so an interrupted run never leaves a partial destination.
///
/// An existing destination is treated as complete and left untouched.
fn populate_atomically<F>(destination: &Path, populate: F) -> Result<bool>
where
    F: FnOnce(&Path) -> Result<()>,
{
    if destination.symlink_metadata().is_ok() {
        return Ok(false);
    }
    let parent = destination
        .parent()
        .context("destination directory has no parent")?;
    std::fs::create_dir_all(parent)
        .with_context(|| format!("failed to create {}", parent.display()))?;
    let temporary = unique_temp_sibling(destination, parent)?;
    std::fs::create_dir(&temporary)
        .with_context(|| format!("failed to create {}", temporary.display()))?;
    let result = populate(&temporary).and_then(|()| {
        if destination.symlink_metadata().is_ok() {
            return Ok(false);
        }
        match std::fs::rename(&temporary, destination) {
            Ok(()) => Ok(true),
            Err(_) if destination.symlink_metadata().is_ok() => Ok(false),
            Err(error) => Err(error).with_context(|| {
                format!(
                    "failed to move {} to {}",
                    temporary.display(),
                    destination.display()
                )
            }),
        }
    });
    match result {
        Ok(true) => Ok(true),
        Ok(false) => {
            let _ = std::fs::remove_dir_all(&temporary);
            Ok(false)
        }
        Err(error) => {
            let _ = std::fs::remove_dir_all(&temporary);
            Err(error)
        }
    }
}

/// Returns a unique temporary sibling path for `destination`.
fn unique_temp_sibling(destination: &Path, parent: &Path) -> Result<PathBuf> {
    let name = destination
        .file_name()
        .and_then(OsStr::to_str)
        .context("destination path has no name")?;
    loop {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{name}.tmp-{}-{sequence}", std::process::id()));
        match candidate.symlink_metadata() {
            Ok(_) => continue,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(candidate),
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("failed to inspect temporary path {}", candidate.display())
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_populate_leaves_destination_absent() {
        let root = tempfile::tempdir().unwrap();
        let destination = root.path().join("bin");

        let result = populate_atomically(&destination, |temp| {
            std::fs::write(temp.join("partial"), b"partial")?;
            anyhow::bail!("extraction failed")
        });

        assert!(result.is_err());
        assert!(destination.symlink_metadata().is_err());
        let leftovers: Vec<String> = std::fs::read_dir(root.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(
            leftovers.iter().all(|name| !name.starts_with(".bin.tmp-")),
            "leftover temporary directories: {leftovers:?}"
        );
    }
}
