//! Cross-compilation helpers for the Kobo (ARM) target.
//!
//! The flow has three layers, each in its own submodule:
//!
//! * [`source`] prepares a clean, patched copy of each thirdparty
//!   library's source tree under
//!   `target/cadmus-build-deps/<TARGET>/<lib>/`.
//! * [`recipes`] builds the individual libraries (configure / make /
//!   meson / cmake invocations tailored to each upstream build
//!   system).
//! * [`mupdf`] links the per-library outputs into the final
//!   `libmupdf.so` shared object loaded by the Kobo runtime.
//!
//! The top-level entry points ([`build_libraries`], [`copy_built_libs`],
//! [`create_symlinks`]) compose these layers. Callers that just want
//! "the Kobo target is ready to link" should use the single
//! [`ensure_kobo_artifacts`] helper, which owns the full flow
//! (submodule init, library build/copy/symlink, and the
//! `mupdf_wrapper` archive).

pub(crate) mod mupdf;
pub(crate) mod recipes;
pub(crate) mod source;

use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::cmd;
use crate::lock;
use crate::markers;
use crate::versions::{self, SONAMES};

/// Target triple for Kobo cross-builds.
///
/// Kobo builds always target ARM, so this never consults cargo's
/// `TARGET` variable and behaves the same from `cadmuscli`.
fn target_triple() -> String {
    crate::build::sqlite::KOBO_TARGET.to_owned()
}

/// Build-root directory used for Kobo cross-builds.
pub fn build_root(root: &Path) -> std::path::PathBuf {
    root.join("target/cadmus-build-deps").join(target_triple())
}

/// Lock file guarding Kobo library builds.
#[must_use]
pub fn kobo_lock_path(root: &Path) -> std::path::PathBuf {
    root.join("target/cadmus-build-deps/.kobo.lock")
}

/// Returns `true` when the cached Kobo artefacts are complete and their
/// staged shared libraries pass the SONAME ABI check.
fn kobo_cache_ready(root: &Path, libs_dir: &Path) -> bool {
    if !kobo_artifacts_present(root) {
        return false;
    }
    match verify_shared_library_links(libs_dir) {
        Ok(()) => true,
        Err(err) => {
            println!("Kobo libs/ ABI check failed ({err:#}); rebuilding thirdparty libraries");
            false
        }
    }
}

/// Build every thirdparty library in [`LIBRARY_NAMES`][versions::LIBRARY_NAMES]
/// from source, in dependency order.
///
/// Each library is copied from its submodule into the per-target build
/// directory, patched (see [`source::copy_source`]) and built with the
/// toolchain-appropriate recipe from [`recipes`]. A `.built` marker is
/// written on success so re-runs are idempotent.
///
/// # Errors
///
/// Returns an error if a submodule is missing, the source cannot be
/// copied or patched, or any of the underlying build commands fail.
fn build_libraries(thirdparty_dir: &Path) -> Result<()> {
    let targets = versions::LIBRARY_NAMES.to_vec();

    let root = thirdparty_dir
        .parent()
        .context("thirdparty dir has no parent")?;
    let build_root = build_root(root);
    std::fs::create_dir_all(&build_root)?;

    for name in targets {
        let src_dir = thirdparty_dir.join(name);
        if !src_dir.exists() {
            anyhow::bail!(
                "thirdparty/{name} not found - run `git submodule update --init --recursive` first"
            );
        }

        let build_dir = build_root.join(name);
        if markers::kobo_is_built(root, &build_dir, name) {
            println!("Skipping {name} (already built)...");
            continue;
        }

        if build_dir.exists() {
            std::fs::remove_dir_all(&build_dir)
                .with_context(|| format!("failed to remove old build dir for {name}"))?;
        }

        source::copy_source(&src_dir, &build_dir, name)?;
        source::apply_patches(&build_dir, name, root)?;
        recipes::build_library(name, &build_dir, root)?;

        markers::kobo_mark_built(root, &build_dir, name)?;
    }

    Ok(())
}

/// Copy the per-library outputs produced by [`build_libraries`] into
/// `libs/`, naming each file according to
/// [`BUILT_LIBRARY_COPIES`][versions::BUILT_LIBRARY_COPIES].
///
/// Source paths in the constant use the `thirdparty/<lib>/...` form
/// and are rewritten against the per-target build root.
pub(crate) fn copy_built_libs(root: &Path, libs_dir: &Path) -> Result<()> {
    let build_root = build_root(root);

    for &(src_rel, dest_name) in versions::BUILT_LIBRARY_COPIES {
        let rel = src_rel.strip_prefix("thirdparty/").unwrap_or(src_rel);
        let src = build_root.join(rel);
        let dest = libs_dir.join(dest_name);
        std::fs::copy(&src, &dest).map_err(|e| {
            anyhow::anyhow!(
                "failed to copy {} to {}: {e}",
                src.display(),
                dest.display()
            )
        })?;
    }
    Ok(())
}

/// Build every artefact the Kobo (ARM) target needs — the thirdparty
/// shared libraries staged under `libs/` and the
/// `target/mupdf_wrapper/Kobo/libmupdf_wrapper.a` C glue archive — if
/// it's not already cached.
///
/// On a warm cache (every [`SONAMES`] entry present, the wrapper
/// archive and its fingerprint current, and per-library fingerprints
/// current) this returns `Ok(())` after confirming staged `.so`
/// `DT_NEEDED` names match the SONAMEs we ship. A fingerprint miss or
/// a SONAME mismatch rebuilds.
///
/// # Errors
///
/// Returns an error if submodules cannot be initialised, `thirdparty/`
/// is missing, any of the library build steps fail, the staged `.so`
/// files still `DT_NEEDED` a SONAME we no longer ship, or the wrapper
/// compile fails.
pub fn ensure_kobo_artifacts(root: &Path) -> Result<()> {
    let libs_dir = root.join("libs");

    if kobo_cache_ready(root, &libs_dir) {
        return Ok(());
    }

    let _lock = lock::exclusive(&kobo_lock_path(root))?;

    if kobo_cache_ready(root, &libs_dir) {
        return Ok(());
    }

    crate::git::submodules::ensure_submodules(root)
        .context("failed to initialize git submodules")?;

    let thirdparty_dir = root.join("thirdparty");
    if !thirdparty_dir.exists() {
        bail!("thirdparty/ directory not found. Run: git submodule update --init --recursive");
    }

    build_libraries(&thirdparty_dir).context("failed to build thirdparty libraries")?;
    std::fs::create_dir_all(&libs_dir).context("failed to create libs/ directory")?;
    copy_built_libs(root, &libs_dir).context("failed to copy built libraries")?;
    create_symlinks(&libs_dir).context("failed to create symlinks")?;
    verify_shared_library_links(&libs_dir)
        .context("built Kobo libs/ failed the shared-library ABI check")?;

    let include = build_root(root).join("mupdf/include");
    crate::build::mupdf_wrapper::build_kobo(root, &include)
        .context("failed to build mupdf_wrapper")?;

    Ok(())
}

/// Returns `true` when the Kobo artefact cache is complete:
///
/// * every [`SONAMES`] entry is present in `libs/`,
/// * the `mupdf_wrapper` archive has been built for the Kobo target and
///   its fingerprint matches the current wrapper sources and MuPDF
///   headers, and
/// * every per-library `.built` marker under
///   `target/cadmus-build-deps/<TARGET>/` matches [`markers::kobo_fingerprint`].
pub(crate) fn kobo_artifacts_present(root: &Path) -> bool {
    kobo_artifacts_present_at(root, root)
}

/// Returns `true` when every Kobo artefact under `artifact_root` is
/// present and matches the submodule revisions and wrapper sources of
/// `git_root`.
#[must_use]
pub fn kobo_artifacts_present_at(git_root: &Path, artifact_root: &Path) -> bool {
    let libs_dir = artifact_root.join("libs");
    if !libs_dir.exists() {
        return false;
    }
    if !SONAMES.iter().all(|lib| libs_dir.join(lib).exists()) {
        return false;
    }
    let kobo_build_root = build_root(artifact_root);
    let wrapper_lib = artifact_root.join("target/mupdf_wrapper/Kobo/libmupdf_wrapper.a");
    let wrapper_include = kobo_build_root.join("mupdf/include");
    if !crate::build::mupdf_wrapper::wrapper_is_current(git_root, &wrapper_include, &wrapper_lib) {
        return false;
    }

    versions::LIBRARY_NAMES.iter().all(|name| {
        let build_dir = kobo_build_root.join(name);
        markers::kobo_is_built(git_root, &build_dir, name)
    })
}

/// Create the `.so` → versioned-SONAME symlinks the Cadmus runtime
/// expects inside `libs/`. The actual SONAME of each `.so` is
/// discovered with `arm-linux-gnueabihf-readelf`; the symlink name is
/// the base name from [`SONAMES`].
fn create_symlinks(libs_dir: &Path) -> Result<()> {
    for &lib in SONAMES {
        let target = soname(libs_dir, lib)?;
        let link_path = libs_dir.join(lib);
        if !link_path.exists() {
            #[cfg(unix)]
            std::os::unix::fs::symlink(&target, &link_path)?;
        }
    }
    Ok(())
}

/// Resolve the SONAME of `lib` inside `libs_dir`.
///
/// If `lib` already exists at its base name, the SONAME is read out
/// of its ELF dynamic section with `arm-linux-gnueabihf-readelf`.
/// Otherwise, the directory is scanned for a single versioned file
/// starting with `<lib>.` and that filename is returned.
pub fn soname(libs_dir: &Path, lib: &str) -> Result<String> {
    if libs_dir.join(lib).exists() {
        read_elf_soname(libs_dir, lib)
    } else {
        find_versioned_soname(libs_dir, lib)
    }
}

/// Read the SONAME of `lib` from its ELF dynamic section using
/// `arm-linux-gnueabihf-readelf`. The SONAME is the last
/// bracketed token on the `SONAME` line of the dynamic section.
fn read_elf_soname(libs_dir: &Path, lib: &str) -> Result<String> {
    read_elf_dynamic_tags(libs_dir, lib, "SONAME")?
        .into_iter()
        .next()
        .with_context(|| format!("failed to find SONAME in readelf output for {lib}"))
}

fn read_elf_needed(libs_dir: &Path, lib: &str) -> Result<Vec<String>> {
    read_elf_dynamic_tags(libs_dir, lib, "NEEDED")
}

fn read_elf_dynamic_tags(libs_dir: &Path, lib: &str, tag: &str) -> Result<Vec<String>> {
    let so_path = libs_dir.join(lib);
    let so_path_str = so_path
        .to_str()
        .with_context(|| format!("shared library path is not valid UTF-8: {so_path:?}"))?;
    let output = cmd::output(
        "arm-linux-gnueabihf-readelf",
        &["-d", so_path_str],
        libs_dir,
        &[],
    )?;
    Ok(parse_elf_dynamic_tags(&output, tag))
}

fn parse_elf_dynamic_tags(output: &str, tag: &str) -> Vec<String> {
    let needle = format!("({tag})");
    output
        .lines()
        .filter(|line| line.contains(&needle))
        .filter_map(|line| line.split_whitespace().last())
        .map(|token| {
            token
                .trim_start_matches('[')
                .trim_end_matches(']')
                .to_string()
        })
        .collect()
}

/// Returns the shipped `(base, soname)` pair when `needed` refers to that
/// library but does not match the current SONAME.
fn shipped_soname_mismatch<'a>(
    needed: &str,
    shipped: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Option<(&'a str, &'a str)> {
    shipped.into_iter().find(|(base, current)| {
        let related =
            needed == *base || needed == *current || needed.starts_with(&format!("{base}."));
        related && needed != *current
    })
}

/// Fail if any staged Kobo `.so` `DT_NEEDED` entry still names an older
/// SONAME of a library we ship (for example `libmupdf.so` needing
/// `libgumbo.so.1` after Gumbo 0.14.0 started shipping `libgumbo.so.4`).
fn verify_shared_library_links(libs_dir: &Path) -> Result<()> {
    let shipped: Vec<(&str, String)> = SONAMES
        .iter()
        .map(|&lib| read_elf_soname(libs_dir, lib).map(|soname| (lib, soname)))
        .collect::<Result<Vec<_>>>()?;

    for &lib in SONAMES {
        for needed in read_elf_needed(libs_dir, lib)? {
            if let Some((base, current)) =
                shipped_soname_mismatch(&needed, shipped.iter().map(|(b, s)| (*b, s.as_str())))
            {
                bail!(
                    "{lib} DT_NEEDED {needed} does not match shipped {base} SONAME {current}; \
                     the Kobo library cache is stale. Remove target/cadmus-build-deps and libs/ \
                     then rebuild."
                );
            }
        }
    }

    Ok(())
}

/// Locate the SONAME of `lib` by scanning `libs_dir` for a single
/// versioned file whose name starts with `<lib>.`.
///
/// # Errors
///
/// Returns an error if zero or more than one matching file is found.
fn find_versioned_soname(libs_dir: &Path, lib: &str) -> Result<String> {
    let prefix = format!("{lib}.");
    let matching: Vec<_> = std::fs::read_dir(libs_dir)?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
        .collect();

    match matching.len() {
        1 => Ok(matching[0].file_name().to_string_lossy().into_owned()),
        0 => anyhow::bail!(
            "no versioned file found for {lib} in {}",
            libs_dir.display()
        ),
        _ => anyhow::bail!(
            "multiple versioned files found for {lib} in {}",
            libs_dir.display()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE_SHA: &str = "0000000000000000000000000000000000000000";

    fn workspace_root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
    }

    fn artifact_tempdir() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("kobo-cache-test-")
            .tempdir()
            .unwrap()
    }

    struct KoboCacheFixture;

    impl KoboCacheFixture {
        fn with_fresh_markers(git_root: &Path, artifact_root: &Path) -> Self {
            let kobo_build_root = build_root(artifact_root);
            for name in versions::LIBRARY_NAMES {
                let build_dir = kobo_build_root.join(name);
                std::fs::create_dir_all(&build_dir).unwrap();
                markers::kobo_mark_built(git_root, &build_dir, name).unwrap();
            }

            let libs_dir = artifact_root.join("libs");
            std::fs::create_dir_all(&libs_dir).unwrap();
            for soname in SONAMES {
                std::fs::write(libs_dir.join(soname), b"").unwrap();
            }

            let wrapper_path = artifact_root.join("target/mupdf_wrapper/Kobo/libmupdf_wrapper.a");
            std::fs::create_dir_all(wrapper_path.parent().unwrap()).unwrap();
            std::fs::write(&wrapper_path, b"").unwrap();
            let wrapper_include = build_root(artifact_root).join("mupdf/include");
            std::fs::create_dir_all(&wrapper_include).unwrap();
            let fingerprint =
                crate::build::mupdf_wrapper::wrapper_fingerprint(git_root, &wrapper_include)
                    .unwrap();
            std::fs::write(
                crate::build::mupdf_wrapper::fingerprint_path(&wrapper_path),
                fingerprint,
            )
            .unwrap();

            Self
        }
    }

    #[test]
    fn kobo_artifacts_present_false_when_marker_stale() {
        let git_root = workspace_root();
        let artifact_root = artifact_tempdir();
        let _fixture = KoboCacheFixture::with_fresh_markers(git_root, artifact_root.path());
        let mupdf_dir = build_root(artifact_root.path()).join("mupdf");
        std::fs::write(markers::built_marker_path(&mupdf_dir), FAKE_SHA).unwrap();

        assert!(!kobo_artifacts_present_at(git_root, artifact_root.path()));
    }

    #[test]
    fn kobo_artifacts_present_false_when_lib_missing() {
        let git_root = workspace_root();
        let artifact_root = artifact_tempdir();
        let _fixture = KoboCacheFixture::with_fresh_markers(git_root, artifact_root.path());
        std::fs::remove_file(artifact_root.path().join("libs/libmupdf.so")).unwrap();

        assert!(!kobo_artifacts_present_at(git_root, artifact_root.path()));
    }

    #[test]
    fn kobo_artifacts_present_true_when_complete() {
        let git_root = workspace_root();
        let artifact_root = artifact_tempdir();
        let _fixture = KoboCacheFixture::with_fresh_markers(git_root, artifact_root.path());

        assert!(kobo_artifacts_present_at(git_root, artifact_root.path()));
    }

    #[test]
    fn kobo_artifacts_present_false_when_wrapper_fingerprint_stale() {
        let git_root = workspace_root();
        let artifact_root = artifact_tempdir();
        let _fixture = KoboCacheFixture::with_fresh_markers(git_root, artifact_root.path());
        let wrapper_path = artifact_root
            .path()
            .join("target/mupdf_wrapper/Kobo/libmupdf_wrapper.a");
        std::fs::write(
            crate::build::mupdf_wrapper::fingerprint_path(&wrapper_path),
            b"stale",
        )
        .unwrap();

        assert!(!kobo_artifacts_present_at(git_root, artifact_root.path()));
    }

    #[test]
    fn symlink_list_has_no_duplicates() {
        let mut link_names: Vec<&str> = SONAMES.to_vec();
        link_names.sort_unstable();
        let original_len = link_names.len();
        link_names.dedup();
        assert_eq!(link_names.len(), original_len, "duplicate link names found");
    }

    #[test]
    fn soname_finds_single_versioned_file() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("libfoo.so.1.2.3"), b"").unwrap();

        let resolved = soname(tmp.path(), "libfoo.so").unwrap();
        assert_eq!(resolved, "libfoo.so.1.2.3");
    }

    #[test]
    fn soname_errors_when_no_versioned_file_present() {
        let tmp = tempfile::tempdir().unwrap();

        let err = soname(tmp.path(), "libfoo.so").unwrap_err();
        let msg = format!("{err}");
        assert!(
            msg.contains("no versioned file found for libfoo.so"),
            "unexpected error: {msg}"
        );
    }

    #[test]
    fn soname_errors_when_multiple_versioned_files_present() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("libfoo.so.1"), b"").unwrap();
        std::fs::write(tmp.path().join("libfoo.so.2"), b"").unwrap();

        let err = soname(tmp.path(), "libfoo.so").unwrap_err();
        let msg = format!("{err}");
        assert!(
            msg.contains("multiple versioned files found for libfoo.so"),
            "unexpected error: {msg}"
        );
    }

    #[test]
    fn parse_elf_dynamic_tags_reads_needed_and_soname() {
        let output = "\
 0x00000001 (NEEDED)                     Shared library: [libgumbo.so.1]
 0x00000001 (NEEDED)                     Shared library: [libc.so.6]
 0x0000000e (SONAME)                     Library soname: [libmupdf.so.1]
";
        assert_eq!(
            parse_elf_dynamic_tags(output, "NEEDED"),
            ["libgumbo.so.1", "libc.so.6"]
        );
        assert_eq!(parse_elf_dynamic_tags(output, "SONAME"), ["libmupdf.so.1"]);
    }

    #[test]
    fn shipped_soname_mismatch_detects_stale_gumbo_needed() {
        let shipped = [("libgumbo.so", "libgumbo.so.4")];
        assert_eq!(
            shipped_soname_mismatch("libgumbo.so.1", shipped),
            Some(("libgumbo.so", "libgumbo.so.4"))
        );
        assert_eq!(shipped_soname_mismatch("libgumbo.so.4", shipped), None);
        assert_eq!(shipped_soname_mismatch("libc.so.6", shipped), None);
    }
}
