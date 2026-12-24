//! `cadmuscli build-libs` — build missing native and Kobo libraries.
//!
//! Entering a fresh devenv shell needs the host and Kobo static and
//! shared libraries to exist before `cargo build` runs. This task
//! mirrors what the build script requests, but only performs the work
//! for artefacts that are absent on disk: present-but-stale caches are
//! left for the next cargo build to refresh.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use build_deps::build::{kobo, mupdf_wrapper, native, sqlite};
use build_deps::git::submodules;
use build_deps::lock;
use build_deps::markers;
use build_deps::versions::{LIBRARY_NAMES, SONAMES};

use super::util::{sqlite_preflight, workspace};

/// Target triple used for every Kobo cross-build artefact.
const KOBO_TARGET: &str = sqlite::KOBO_TARGET;

/// Platform directory name used by the native `mupdf_wrapper` archive.
const HOST_WRAPPER_PLATFORM: &str = if cfg!(target_os = "macos") {
    "Darwin"
} else {
    "Linux"
};

/// Build any host or Kobo libraries that are missing from the workspace.
///
/// Checks for missing artefacts first so a warm tree returns
/// immediately. Each builder locks its own cache-miss path. Present-but-stale
/// markers count as present; refreshing stale caches is left to the next
/// cargo build.
///
/// # Errors
///
/// Returns an error if a submodule is checked out at a different commit
/// than the superproject, or if building host or Kobo libraries fails.
/// Host and Kobo builds are attempted independently and their errors are
/// combined.
pub fn run() -> Result<()> {
    let root = workspace::root()?;
    let host = native::host_triple();
    let missing = Missing::detect(&root, &host);

    if !missing.any() {
        println!("All host and Kobo libraries are present.");
        return Ok(());
    }

    reject_moved_submodules(&root)?;

    let host_result = build_host(&root, &host, &missing);
    let kobo_result = build_kobo(&root, &missing);
    combine_results(host_result, kobo_result)
}

/// Which artefact groups are missing.
struct Missing {
    host_sqlite: bool,
    host_libs: bool,
    kobo_sqlite: bool,
    kobo_libs: bool,
}

impl Missing {
    fn detect(root: &Path, host: &str) -> Self {
        Self {
            host_sqlite: sqlite_missing(root, host),
            host_libs: host_missing(root, host),
            kobo_sqlite: sqlite_missing(root, KOBO_TARGET),
            kobo_libs: kobo_missing(root, KOBO_TARGET),
        }
    }

    fn any(&self) -> bool {
        self.host_sqlite || self.host_libs || self.kobo_sqlite || self.kobo_libs
    }
}

/// Build root for `target` under `root`.
fn target_build_root(root: &Path, target: &str) -> PathBuf {
    root.join("target/cadmus-build-deps").join(target)
}

/// Returns `true` when any SQLite artefact or marker for `target` is absent.
fn sqlite_missing(root: &Path, target: &str) -> bool {
    let build_dir = target_build_root(root, target).join("sqlite");
    !markers::built_marker_path(&build_dir).exists()
        || !build_dir.join("lib/libsqlite3.a").exists()
        || !build_dir.join("include/sqlite3.h").exists()
        || !build_dir.join("lib/pkgconfig/sqlite3.pc").exists()
}

/// Returns `true` when a host library, its marker or the wrapper archive is
/// absent.
fn host_missing(root: &Path, host: &str) -> bool {
    let build_root = target_build_root(root, host);
    let wrapper = root.join(format!(
        "target/mupdf_wrapper/{HOST_WRAPPER_PLATFORM}/libmupdf_wrapper.a"
    ));
    !markers::built_marker_path(&build_root.join("libwebp")).exists()
        || !markers::built_marker_path(&build_root.join("mupdf")).exists()
        || !native::native_outputs_exist(&build_root)
        || !wrapper.exists()
}

/// Returns `true` when a Kobo SONAME, library marker, or wrapper archive
/// is absent.
fn kobo_missing(root: &Path, target: &str) -> bool {
    let build_root = target_build_root(root, target);
    let libs_dir = root.join("libs");
    let wrapper = root.join("target/mupdf_wrapper/Kobo/libmupdf_wrapper.a");
    !SONAMES.iter().all(|lib| libs_dir.join(lib).exists())
        || !LIBRARY_NAMES
            .iter()
            .all(|name| markers::built_marker_path(&build_root.join(name)).exists())
        || !wrapper.exists()
}

/// Refuse to continue when a submodule is not at the superproject commit.
fn reject_moved_submodules(root: &Path) -> Result<()> {
    let moved = {
        let _lock = lock::exclusive(&root.join("target/.submodules.lock"))?;
        submodules::moved(root).context("failed to check submodule revisions")?
    };
    if moved.is_empty() {
        return Ok(());
    }
    let listed = super::util::cmd::output(
        "git",
        &["config", "--file", ".gitmodules", "--list"],
        root,
        &[],
    )
    .context("failed to read .gitmodules")?;
    let top_levels: Vec<String> = listed
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let rest = key.strip_prefix("submodule.")?;
            rest.strip_suffix(".path")?;
            Some(value.to_owned())
        })
        .collect();
    let mut names: Vec<String> = moved
        .iter()
        .map(|path| {
            top_levels
                .iter()
                .filter(|top| path == *top || path.starts_with(&format!("{}/", top.as_str())))
                .max_by_key(|top| top.len())
                .cloned()
                .unwrap_or_else(|| path.clone())
        })
        .collect();
    names.sort();
    names.dedup();
    let names = names.join(" ");
    bail!(
        "submodule(s) checked out at a different commit than the superproject: {names}. \
         setup will not move a submodule off the commit the user checked out. \
         If the change is staged, it must be committed or unstaged, since git restores to the index. \
         Restore them with: git submodule update --init --recursive -- {names}"
    );
}

/// Build the missing host SQLite, native, and wrapper artefacts.
fn build_host(root: &Path, host: &str, missing: &Missing) -> Result<()> {
    if missing.host_sqlite {
        sqlite_preflight::ensure_for_target(root, host)
            .with_context(|| format!("failed to ensure SQLite for {host}"))?;
    }
    if missing.host_libs {
        let artifacts =
            native::ensure_native_artifacts(root).context("failed to ensure native artifacts")?;
        mupdf_wrapper::build_native_if_needed(root, &artifacts.include)
            .context("failed to build native mupdf_wrapper")?;
    }
    Ok(())
}

/// Build the missing Kobo SQLite and cross-compiled libraries.
fn build_kobo(root: &Path, missing: &Missing) -> Result<()> {
    if missing.kobo_sqlite {
        sqlite_preflight::ensure_for_target(root, KOBO_TARGET)
            .with_context(|| format!("failed to ensure SQLite for {KOBO_TARGET}"))?;
    }
    if missing.kobo_libs {
        kobo::ensure_kobo_artifacts(root).context("failed to ensure Kobo artifacts")?;
    }
    Ok(())
}

/// Combine independent host and Kobo build outcomes.
fn combine_results(host: Result<()>, kobo: Result<()>) -> Result<()> {
    match (host, kobo) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(err), Ok(())) => Err(err.context("failed to build host libraries")),
        (Ok(()), Err(err)) => Err(err.context("failed to build Kobo libraries")),
        (Err(host_err), Err(kobo_err)) => bail!(
            "failed to build host libraries: {host_err:#}\n\
             failed to build Kobo libraries: {kobo_err:#}"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const TEST_HOST: &str = "x86_64-unknown-linux-gnu";

    fn write_empty(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"").unwrap();
    }

    fn write_marker(dir: &Path, contents: &[u8]) {
        let path = markers::built_marker_path(dir);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    fn write_sqlite(root: &Path, target: &str) {
        let build_dir = target_build_root(root, target).join("sqlite");
        write_marker(&build_dir, b"stale-marker");
        write_empty(&build_dir.join("lib/libsqlite3.a"));
        write_empty(&build_dir.join("include/sqlite3.h"));
        write_empty(&build_dir.join("lib/pkgconfig/sqlite3.pc"));
    }

    fn write_host(root: &Path, host: &str) {
        let build_root = target_build_root(root, host);
        for (name, archives) in [
            (
                "libwebp",
                [
                    "src/.libs/libwebp.a",
                    "sharpyuv/.libs/libsharpyuv.a",
                    "src/demux/.libs/libwebpdemux.a",
                ],
            ),
            (
                "mupdf",
                [
                    "build/release/libmupdf.a",
                    "build/release/libmupdf-third.a",
                    "include/mupdf/fitz.h",
                ],
            ),
        ] {
            let dir = build_root.join(name);
            write_marker(&dir, b"stale-marker");
            for archive in archives {
                write_empty(&dir.join(archive));
            }
        }
        write_empty(&root.join(format!(
            "target/mupdf_wrapper/{HOST_WRAPPER_PLATFORM}/libmupdf_wrapper.a"
        )));
    }

    fn write_kobo(root: &Path, target: &str) {
        let build_root = target_build_root(root, target);
        for &name in LIBRARY_NAMES {
            write_marker(&build_root.join(name), b"stale-marker");
        }
        for &soname in SONAMES {
            write_empty(&root.join("libs").join(soname));
        }
        write_empty(&root.join("target/mupdf_wrapper/Kobo/libmupdf_wrapper.a"));
    }

    fn write_all(root: &Path) {
        write_sqlite(root, TEST_HOST);
        write_sqlite(root, KOBO_TARGET);
        write_host(root, TEST_HOST);
        write_kobo(root, KOBO_TARGET);
    }

    #[test]
    fn empty_root_reports_everything_missing() {
        let root = tempfile::tempdir().unwrap();
        assert!(sqlite_missing(root.path(), TEST_HOST));
        assert!(sqlite_missing(root.path(), KOBO_TARGET));
        assert!(host_missing(root.path(), TEST_HOST));
        assert!(kobo_missing(root.path(), KOBO_TARGET));
    }

    #[test]
    fn complete_root_reports_nothing_missing() {
        let root = tempfile::tempdir().unwrap();
        write_all(root.path());
        assert!(!sqlite_missing(root.path(), TEST_HOST));
        assert!(!sqlite_missing(root.path(), KOBO_TARGET));
        assert!(!host_missing(root.path(), TEST_HOST));
        assert!(!kobo_missing(root.path(), KOBO_TARGET));
    }

    #[test]
    fn stale_markers_count_as_present() {
        let root = tempfile::tempdir().unwrap();
        write_all(root.path());
        write_marker(
            &target_build_root(root.path(), TEST_HOST).join("mupdf"),
            b"not-the-current-sha",
        );
        write_marker(
            &target_build_root(root.path(), KOBO_TARGET).join("mupdf"),
            b"not-the-current-fingerprint",
        );
        assert!(!host_missing(root.path(), TEST_HOST));
        assert!(!kobo_missing(root.path(), KOBO_TARGET));
    }

    #[test]
    fn missing_single_library_is_detected() {
        let root = tempfile::tempdir().unwrap();
        write_all(root.path());
        fs::remove_file(root.path().join("libs/libz.so")).unwrap();
        assert!(kobo_missing(root.path(), KOBO_TARGET));

        write_kobo(root.path(), KOBO_TARGET);
        fs::remove_file(root.path().join("libs/libmupdf.so")).unwrap();
        assert!(kobo_missing(root.path(), KOBO_TARGET));
    }

    #[test]
    fn missing_single_marker_or_archive_is_detected() {
        let root = tempfile::tempdir().unwrap();
        write_all(root.path());

        fs::remove_file(markers::built_marker_path(
            &target_build_root(root.path(), TEST_HOST).join("libwebp"),
        ))
        .unwrap();
        assert!(host_missing(root.path(), TEST_HOST));

        write_host(root.path(), TEST_HOST);
        fs::remove_file(root.path().join(format!(
            "target/mupdf_wrapper/{HOST_WRAPPER_PLATFORM}/libmupdf_wrapper.a"
        )))
        .unwrap();
        assert!(host_missing(root.path(), TEST_HOST));

        for archive in [
            "libwebp/src/.libs/libwebp.a",
            "mupdf/build/release/libmupdf.a",
            "mupdf/build/release/libmupdf-third.a",
        ] {
            write_host(root.path(), TEST_HOST);
            fs::remove_file(target_build_root(root.path(), TEST_HOST).join(archive)).unwrap();
            assert!(host_missing(root.path(), TEST_HOST), "{archive}");
        }
    }

    #[test]
    fn missing_sqlite_artifact_is_detected() {
        let root = tempfile::tempdir().unwrap();
        write_all(root.path());
        fs::remove_file(target_build_root(root.path(), TEST_HOST).join("sqlite/include/sqlite3.h"))
            .unwrap();
        assert!(sqlite_missing(root.path(), TEST_HOST));
        assert!(!sqlite_missing(root.path(), KOBO_TARGET));
    }
}
