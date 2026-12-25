//! Shared helpers for font sources.
//!
//! Font submodules under [`super::font`] copy files from `thirdparty/` via
//! [`install_from_submodule`].  Release archives are extracted with helpers in
//! [`crate::tasks::util::fs`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result};
use build_deps::markers;

use crate::tasks::util::github::{self, Asset};

fn submodule_marker_dir(fonts_dir: &Path, name: &str) -> PathBuf {
    fonts_dir.join(format!(".markers/{name}"))
}

/// Returns `true` when `files` are present and the submodule gitlink matches
/// the recorded marker under `fonts_dir/.markers/{name}/`.
pub(crate) fn is_submodule_install_current(
    root: &Path,
    fonts_dir: &Path,
    submodule: &str,
    name: &str,
    files: &[(&str, &str)],
) -> bool {
    let marker_dir = submodule_marker_dir(fonts_dir, name);
    files.iter().all(|(dest, _)| fonts_dir.join(dest).exists())
        && markers::is_built(root, &marker_dir, submodule)
}

/// Copies `files` from a submodule into `fonts_dir`.
///
/// Each entry is `(dest_filename, path_relative_to_submodule_root)`. When the
/// submodule gitlink changes, managed destination files are removed and
/// recopied.
///
/// Call [`build_deps::git::submodules::ensure_font_submodules`] before invoking this function.
///
/// # Errors
///
/// Returns an error if the submodule is missing a source file or a copy fails.
pub(crate) fn install_from_submodule(
    root: &Path,
    submodule: &str,
    fonts_dir: &Path,
    name: &str,
    files: &[(&str, &str)],
) -> Result<()> {
    let marker_dir = submodule_marker_dir(fonts_dir, name);
    if is_submodule_install_current(root, fonts_dir, submodule, name, files) {
        return Ok(());
    }

    if !markers::is_built(root, &marker_dir, submodule) {
        for (dest_name, _) in files {
            let dest = fonts_dir.join(dest_name);
            if dest.exists() {
                std::fs::remove_file(&dest)
                    .with_context(|| format!("failed to remove stale font file {dest_name}"))?;
            }
        }
    }

    let submodule_root = root.join(submodule);
    if !submodule_root.is_dir() {
        anyhow::bail!(
            "{submodule} not found — run `git submodule update --init --recursive` first"
        );
    }

    for &(dest_name, rel_path) in files {
        let dest = fonts_dir.join(dest_name);
        let src = submodule_root.join(rel_path);
        if !src.is_file() {
            anyhow::bail!(
                "missing font file {} in submodule {submodule}",
                src.display()
            );
        }
        println!("Copying {dest_name} from {submodule}/{rel_path}…");
        std::fs::copy(&src, &dest)
            .with_context(|| format!("failed to copy {dest_name} from {submodule}"))?;
    }

    std::fs::create_dir_all(&marker_dir).with_context(|| {
        format!(
            "failed to create submodule marker directory {}",
            marker_dir.display()
        )
    })?;
    markers::mark_built(root, &marker_dir, name, submodule)?;
    Ok(())
}

/// Returns the path to a cached release archive, downloading it when missing.
///
/// # Errors
///
/// Returns an error if the cache directory cannot be created or the download
/// fails.
pub(crate) async fn ensure_cached_release_asset(
    cache_dir: &Path,
    asset_name: &str,
    fetch: impl AsyncFnOnce() -> Result<Asset>,
) -> Result<PathBuf> {
    ensure_cached_release_asset_with(cache_dir, asset_name, fetch, github::download_asset).await
}

pub(crate) async fn ensure_cached_release_asset_with(
    cache_dir: &Path,
    asset_name: &str,
    fetch: impl AsyncFnOnce() -> Result<Asset>,
    download: impl AsyncFnOnce(&Asset, &Path) -> Result<()>,
) -> Result<PathBuf> {
    tokio::fs::create_dir_all(cache_dir)
        .await
        .with_context(|| format!("failed to create cache dir {}", cache_dir.display()))?;

    let archive = cache_dir.join(asset_name);
    let exists = tokio::fs::try_exists(&archive)
        .await
        .with_context(|| format!("failed to check cached asset {}", archive.display()))?;
    if !exists {
        let asset = fetch().await?;
        println!("Downloading {asset_name}…");
        download(&asset, &archive)
            .await
            .with_context(|| format!("failed to download {asset_name}"))?;
    } else {
        println!("Using cached {asset_name}");
    }

    Ok(archive)
}

/// Extracts a cached archive, re-downloading once when extraction fails.
///
/// # Errors
///
/// Returns an error if download or extraction fails after one retry.
pub(crate) async fn extract_cached_archive<F>(
    archive: &Path,
    redownload: impl AsyncFnOnce() -> Result<()>,
    extract: F,
) -> Result<()>
where
    F: Fn(&Path) -> Result<()> + Send + Sync + 'static,
{
    let archive_path = archive.to_path_buf();
    let extract = Arc::new(extract);

    let first = {
        let extract = Arc::clone(&extract);
        let archive = archive_path.clone();
        crate::blocking(move || extract.as_ref()(&archive)).await
    };
    match first {
        Ok(()) => Ok(()),
        Err(first) => {
            tokio::fs::remove_file(&archive_path).await.ok();
            redownload().await.with_context(|| {
                format!(
                    "failed to re-download {} after corrupt cache",
                    archive_path.display()
                )
            })?;
            let extract = Arc::clone(&extract);
            let archive = archive_path.clone();
            crate::blocking(move || extract.as_ref()(&archive))
                .await
                .with_context(|| {
                    format!(
                        "failed to extract {} after re-download: {first:#}",
                        archive_path.display()
                    )
                })
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::tasks::util::fs::extract_zip_matching_flat;
    use crate::tasks::util::github::Asset;
    use crate::tasks::util::workspace;

    const GOOGLE_SUBMODULE: &str = "thirdparty/google-fonts";
    const GOOGLE_MARKER: &str = "google-fonts";
    const TEST_FILE: (&str, &str) = (
        "VarelaRound-Regular.ttf",
        "ofl/varelaround/VarelaRound-Regular.ttf",
    );

    async fn write_test_zip(path: &Path, name: &'static str, contents: &'static [u8]) {
        let path = path.to_path_buf();
        crate::blocking(move || {
            let mut writer = zip::ZipWriter::new(fs::File::create(path)?);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            writer.start_file(name, options)?;
            std::io::Write::write_all(&mut writer, contents)?;
            writer.finish()?;
            Ok(())
        })
        .await
        .unwrap();
    }

    fn dummy_asset() -> Asset {
        Asset {
            browser_download_url: "https://example.com/asset.zip".to_owned(),
            name: "asset.zip".to_owned(),
            size: 0,
            digest: None,
        }
    }

    fn google_marker_dir(fonts_dir: &Path) -> PathBuf {
        fonts_dir.join(format!(".markers/{GOOGLE_MARKER}"))
    }

    fn write_google_marker(fonts_dir: &Path, sha: &str) {
        let marker_dir = google_marker_dir(fonts_dir);
        fs::create_dir_all(&marker_dir).unwrap();
        markers::mark_version(&marker_dir, GOOGLE_MARKER, sha).unwrap();
    }

    #[tokio::test]
    async fn extract_succeeds_on_valid_archive() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("fonts.zip");
        write_test_zip(&archive, "Libron-Regular.ttf", b"font").await;

        let extract_dir = tmp.path().join("out");
        let dest = extract_dir.clone();
        extract_cached_archive(
            &archive,
            async || Ok(()),
            move |path| extract_zip_matching_flat(path, &dest, "", ".ttf"),
        )
        .await
        .unwrap();

        assert!(tokio::fs::try_exists(&archive).await.unwrap());
        assert_eq!(
            tokio::fs::read(extract_dir.join("Libron-Regular.ttf"))
                .await
                .unwrap(),
            b"font"
        );
    }

    #[tokio::test]
    async fn extract_retries_after_corrupt_archive() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = tmp.path().join("fonts.zip");
        tokio::fs::write(&archive, b"not a zip").await.unwrap();

        let extract_dir = tmp.path().join("out");
        let dest = extract_dir.clone();
        extract_cached_archive(
            &archive,
            async || {
                write_test_zip(&archive, "Libron-Regular.ttf", b"fresh").await;
                Ok(())
            },
            move |path| extract_zip_matching_flat(path, &dest, "", ".ttf"),
        )
        .await
        .unwrap();

        assert_eq!(
            tokio::fs::read(extract_dir.join("Libron-Regular.ttf"))
                .await
                .unwrap(),
            b"fresh"
        );
    }

    #[tokio::test]
    async fn ensure_cached_uses_existing_file() {
        let tmp = tempfile::tempdir().unwrap();
        let cache_dir = tmp.path().join("cache");
        let asset_name = "other-core-fonts.zip";
        let archive = cache_dir.join(asset_name);
        tokio::fs::create_dir_all(&cache_dir).await.unwrap();
        tokio::fs::write(&archive, b"cached").await.unwrap();

        let fetch_called = Cell::new(false);
        let path = ensure_cached_release_asset_with(
            &cache_dir,
            asset_name,
            async || {
                fetch_called.set(true);
                Ok(dummy_asset())
            },
            async |_asset: &Asset, _dest: &Path| Ok(()),
        )
        .await
        .unwrap();

        assert_eq!(path, archive);
        assert!(!fetch_called.get());
        assert_eq!(tokio::fs::read(&archive).await.unwrap(), b"cached");
    }

    #[tokio::test]
    async fn ensure_cached_downloads_when_missing() {
        let tmp = tempfile::tempdir().unwrap();
        let cache_dir = tmp.path().join("cache");
        let asset_name = "other-core-fonts.zip";
        let fixture = tmp.path().join("fixture.zip");
        write_test_zip(&fixture, "Libron-Regular.ttf", b"downloaded").await;

        let fetch_called = Cell::new(false);
        let path = ensure_cached_release_asset_with(
            &cache_dir,
            asset_name,
            async || {
                fetch_called.set(true);
                Ok(dummy_asset())
            },
            async move |_asset: &Asset, dest: &Path| {
                tokio::fs::copy(&fixture, dest).await?;
                Ok(())
            },
        )
        .await
        .unwrap();

        assert!(fetch_called.get());
        assert_eq!(path, cache_dir.join(asset_name));
        assert!(tokio::fs::try_exists(&path).await.unwrap());
    }

    #[test]
    fn is_submodule_install_current_false_without_files() {
        let root = workspace::root().unwrap();
        let sha = markers::submodule_commit(&root, GOOGLE_SUBMODULE)
            .expect("thirdparty/google-fonts must be a gitlink in HEAD");
        let fonts_dir = tempfile::tempdir().unwrap();
        write_google_marker(fonts_dir.path(), &sha);

        assert!(!is_submodule_install_current(
            &root,
            fonts_dir.path(),
            GOOGLE_SUBMODULE,
            GOOGLE_MARKER,
            &[TEST_FILE],
        ));
    }

    #[test]
    fn is_submodule_install_current_false_with_stale_marker() {
        let root = workspace::root().unwrap();
        let fonts_dir = tempfile::tempdir().unwrap();
        fs::write(fonts_dir.path().join(TEST_FILE.0), b"font").unwrap();
        write_google_marker(fonts_dir.path(), "0".repeat(40).as_str());

        assert!(!is_submodule_install_current(
            &root,
            fonts_dir.path(),
            GOOGLE_SUBMODULE,
            GOOGLE_MARKER,
            &[TEST_FILE],
        ));
    }

    #[test]
    #[ignore = "requires initialized thirdparty/google-fonts submodule"]
    fn install_from_submodule_copies_and_skips() {
        let root = workspace::root().unwrap();
        let fonts_dir = tempfile::tempdir().unwrap();
        let files = &[TEST_FILE];

        install_from_submodule(
            &root,
            GOOGLE_SUBMODULE,
            fonts_dir.path(),
            GOOGLE_MARKER,
            files,
        )
        .unwrap();
        assert!(fonts_dir.path().join(TEST_FILE.0).exists());

        fs::write(fonts_dir.path().join(TEST_FILE.0), b"junk").unwrap();
        install_from_submodule(
            &root,
            GOOGLE_SUBMODULE,
            fonts_dir.path(),
            GOOGLE_MARKER,
            files,
        )
        .unwrap();
        assert_eq!(
            fs::read(fonts_dir.path().join(TEST_FILE.0)).unwrap(),
            b"junk"
        );
        assert!(is_submodule_install_current(
            &root,
            fonts_dir.path(),
            GOOGLE_SUBMODULE,
            GOOGLE_MARKER,
            files,
        ));
    }

    #[test]
    #[ignore = "requires initialized thirdparty/google-fonts submodule"]
    fn install_from_submodule_removes_stale_dest_on_revision_change() {
        let root = workspace::root().unwrap();
        let fonts_dir = tempfile::tempdir().unwrap();
        let files = &[TEST_FILE];
        let expected = fs::read(root.join(GOOGLE_SUBMODULE).join(TEST_FILE.1)).unwrap();

        install_from_submodule(
            &root,
            GOOGLE_SUBMODULE,
            fonts_dir.path(),
            GOOGLE_MARKER,
            files,
        )
        .unwrap();

        write_google_marker(fonts_dir.path(), "0".repeat(40).as_str());
        fs::write(fonts_dir.path().join(TEST_FILE.0), b"junk").unwrap();

        install_from_submodule(
            &root,
            GOOGLE_SUBMODULE,
            fonts_dir.path(),
            GOOGLE_MARKER,
            files,
        )
        .unwrap();

        assert_eq!(
            fs::read(fonts_dir.path().join(TEST_FILE.0)).unwrap(),
            expected
        );
    }
}
