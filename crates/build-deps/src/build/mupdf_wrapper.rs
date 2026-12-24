//! Build the `mupdf_wrapper` C glue library that exposes a small set
//! of MuPDF entry points to Rust.
//!
//! The wrapper has two variants: one for the native host (Linux or
//! macOS) and one cross-compiled for Kobo (ARM). Both are emitted into
//! `target/mupdf_wrapper/<platform>/` and statically linked into the
//! `cadmus` crate.
//!
//! The include path passed to the compiler must always point at the
//! MuPDF headers that match the source tree that was actually
//! compiled. For native builds that is the patched tree under
//! `target/cadmus-build-deps/<TARGET>/mupdf/include/`. For Kobo it is the
//! patched include directory under the Kobo build root (see
//! [`build_kobo`]), not the raw submodule headers.
//!
//! The compilation step goes through the [`cc`] crate so the build
//! system handles dependency caching, parallel compilation, compiler
//! detection and archive creation in one place.
//!
//! Header and definition agreement is enforced at compile time:
//! `mupdf_wrapper.c` includes `mupdf_wrapper.h` first, so a mismatched
//! signature is a hard conflicting-types error, and the wrapper is
//! compiled with `-Wmissing-prototypes` promoted to an error, so an
//! exported function added to the `.c` without a header prototype
//! fails the build. Rust declarations are generated from the header,
//! so they cannot drift from it.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::lock;

/// Build `libmupdf_wrapper.a` for the native host unless a fresh
/// archive whose recorded fingerprint matches the current wrapper
/// sources and MuPDF headers is already present.
///
/// `include` must point at the MuPDF `include/` directory whose
/// headers were used to build `libmupdf.a` (see
/// [`ensure_native_artifacts`][crate::build::native::ensure_native_artifacts]).
pub fn build_native_if_needed(root: &Path, include: &Path) -> Result<()> {
    let target_os = native_target_os();
    let lib = lib_path(root, target_os);
    emit_wrapper_rerun_directives(root);

    if wrapper_is_current(root, include, &lib) {
        println!("mupdf_wrapper already built for {target_os}.");
        return Ok(());
    }

    let _lock = lock::exclusive(&wrapper_lock_path(root, target_os))?;

    if wrapper_is_current(root, include, &lib) {
        println!("mupdf_wrapper already built for {target_os}.");
        return Ok(());
    }

    build(
        root,
        target_os,
        None,
        include,
        &[],
        &crate::build::native::host_triple(),
    )
}

/// Lock file guarding builds of the wrapper archive for `target_os`.
fn wrapper_lock_path(root: &Path, target_os: &str) -> PathBuf {
    root.join("target/cadmus-build-deps")
        .join(format!(".wrapper-{target_os}.lock"))
}

fn native_target_os() -> &'static str {
    if cfg!(target_os = "macos") {
        "Darwin"
    } else {
        "Linux"
    }
}

fn lib_path(root: &Path, target_os: &str) -> PathBuf {
    root.join(format!(
        "target/mupdf_wrapper/{target_os}/libmupdf_wrapper.a"
    ))
}

/// Build `libmupdf_wrapper.a` for the Kobo (ARM) target unless a fresh
/// archive whose recorded fingerprint matches the current wrapper
/// sources and MuPDF headers is already present.
///
/// `include` must point at the patched MuPDF headers under
/// `target/cadmus-build-deps/<TARGET>/mupdf/include` so the wrapper
/// sees the WebP support patches applied by
/// [`crate::build::kobo::source::apply_patches`]. When the archive
/// and its fingerprint are current the function returns without
/// recompiling, so the caller only needs to make sure the patched
/// headers are on disk when a build is actually required.
pub fn build_kobo(root: &Path, include: &Path) -> Result<()> {
    let lib = lib_path(root, "Kobo");
    emit_wrapper_rerun_directives(root);

    if wrapper_is_current(root, include, &lib) {
        println!("mupdf_wrapper already built for Kobo.");
        return Ok(());
    }

    let _lock = lock::exclusive(&wrapper_lock_path(root, "Kobo"))?;

    if wrapper_is_current(root, include, &lib) {
        println!("mupdf_wrapper already built for Kobo.");
        return Ok(());
    }

    build(
        root,
        "Kobo",
        Some("arm-linux-gnueabihf-gcc"),
        include,
        &[],
        crate::build::sqlite::KOBO_TARGET,
    )
}

fn emit_wrapper_rerun_directives(root: &Path) {
    let wrapper_dir = root.join("mupdf_wrapper");
    for name in ["mupdf_wrapper.c", "mupdf_wrapper.h"] {
        println!(
            "cargo:rerun-if-changed={}",
            wrapper_dir.join(name).display()
        );
    }
}

/// Returns `true` when `lib` exists and its stored fingerprint matches
/// the current wrapper sources and `include` headers.
pub(crate) fn wrapper_is_current(root: &Path, include: &Path, lib: &Path) -> bool {
    if !lib.exists() {
        return false;
    }
    let Ok(expected) = wrapper_fingerprint(root, include) else {
        return false;
    };
    std::fs::read_to_string(fingerprint_path(lib)).is_ok_and(|stored| stored.trim() == expected)
}

/// Path of the fingerprint file stored next to the wrapper archive.
pub(crate) fn fingerprint_path(lib: &Path) -> PathBuf {
    let mut path = lib.as_os_str().to_os_string();
    path.push(".fingerprint");
    PathBuf::from(path)
}

/// BLAKE3 digest of the wrapper `.c`/`.h` sources and every regular
/// file under the MuPDF `include` directory.
///
/// Files are ordered by relative path and fed to the hasher as
/// `relative-path`, a NUL byte, the file bytes, and `0xff`, matching
/// the Kobo marker digest convention.
pub(crate) fn wrapper_fingerprint(root: &Path, include: &Path) -> Result<String> {
    let wrapper_dir = root.join("mupdf_wrapper");
    let mut files = Vec::new();
    for name in ["mupdf_wrapper.c", "mupdf_wrapper.h"] {
        files.push((format!("mupdf_wrapper/{name}"), wrapper_dir.join(name)));
    }
    collect_include_files(include, include, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut hasher = blake3::Hasher::new();
    for (rel, path) in files {
        hasher.update(rel.as_bytes());
        hasher.update(&[0]);
        let bytes =
            std::fs::read(&path).with_context(|| format!("failed to read {}", path.display()))?;
        hasher.update(&bytes);
        hasher.update(&[0xff]);
    }

    Ok(hasher.finalize().to_hex().to_string())
}

fn collect_include_files(
    root: &Path,
    dir: &Path,
    files: &mut Vec<(String, PathBuf)>,
) -> Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .with_context(|| format!("failed to read {}", dir.display()))?
        .collect::<Result<_, _>>()
        .with_context(|| format!("failed to read {}", dir.display()))?;
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        let file_type = entry
            .file_type()
            .with_context(|| format!("failed to stat {}", path.display()))?;
        if file_type.is_dir() {
            collect_include_files(root, &path, files)?;
            continue;
        }
        if !file_type.is_file() {
            continue;
        }

        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        files.push((format!("include/{rel}"), path));
    }

    Ok(())
}

/// Supplies the cargo environment variables `cc` normally reads from a
/// build script when this crate runs from the `cadmuscli` binary.
///
/// Only absent variables are filled in so cargo builds keep their exact
/// compiler flags, and the process environment is never mutated.
fn fill_missing_cc_env(build: &mut cc::Build, target: &str) {
    if std::env::var_os("TARGET").is_none() {
        build.target(target);
    }
    if std::env::var_os("HOST").is_none() {
        build.host(&crate::build::native::host_triple());
    }
    if std::env::var_os("OPT_LEVEL").is_none() {
        build.opt_level(3);
    }
}

fn build(
    root: &Path,
    target_os: &str,
    compiler: Option<&str>,
    include: &Path,
    extra_cflags: &[&str],
    target: &str,
) -> Result<()> {
    let wrapper_dir = root.join("mupdf_wrapper");
    let build_dir = root.join(format!("target/mupdf_wrapper/{target_os}"));

    std::fs::create_dir_all(&build_dir)
        .with_context(|| format!("failed to create {}", build_dir.display()))?;

    let mut build = cc::Build::new();
    build
        .file(wrapper_dir.join("mupdf_wrapper.c"))
        .include(include)
        .out_dir(&build_dir)
        .flag("-Wmissing-prototypes")
        .flag("-Werror=missing-prototypes");
    fill_missing_cc_env(&mut build, target);

    for flag in extra_cflags {
        build.flag(flag);
    }

    if let Some(cc) = compiler {
        build.compiler(cc);
    }

    build
        .try_compile("mupdf_wrapper")
        .with_context(|| format!("failed to compile mupdf_wrapper.c for {target_os}"))?;

    // `cc::Build` leaves `mupdf_wrapper.o` next to the archive.
    // Remove it so the output directory matches the shape produced by
    // the previous shell-out implementation.
    let obj = build_dir.join("mupdf_wrapper.o");
    if obj.exists() {
        std::fs::remove_file(&obj).ok();
    }

    let lib = lib_path(root, target_os);
    let fingerprint = wrapper_fingerprint(root, include)?;
    let fingerprint_file = fingerprint_path(&lib);
    std::fs::write(&fingerprint_file, fingerprint.as_bytes()).with_context(|| {
        format!(
            "failed to write mupdf_wrapper fingerprint {}",
            fingerprint_file.display()
        )
    })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_tracks_wrapper_header_and_include_contents() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let wrapper_dir = root.join("mupdf_wrapper");
        let include = root.join("include");
        std::fs::create_dir_all(include.join("mupdf")).unwrap();
        std::fs::create_dir_all(&wrapper_dir).unwrap();
        std::fs::write(
            wrapper_dir.join("mupdf_wrapper.c"),
            b"int f(void) { return 0; }",
        )
        .unwrap();
        std::fs::write(wrapper_dir.join("mupdf_wrapper.h"), b"int f(void);").unwrap();
        std::fs::write(include.join("mupdf/fitz.h"), b"typedef int fz_t;").unwrap();

        let baseline = wrapper_fingerprint(root, &include).unwrap();
        assert_eq!(baseline.len(), 64);
        assert_eq!(wrapper_fingerprint(root, &include).unwrap(), baseline);

        std::fs::write(
            wrapper_dir.join("mupdf_wrapper.h"),
            b"int f(void); /* edit */",
        )
        .unwrap();
        let edited_header = wrapper_fingerprint(root, &include).unwrap();
        assert_ne!(edited_header, baseline);

        std::fs::write(wrapper_dir.join("mupdf_wrapper.h"), b"int f(void);").unwrap();
        assert_eq!(wrapper_fingerprint(root, &include).unwrap(), baseline);

        std::fs::write(include.join("mupdf/fitz.h"), b"typedef long fz_t;").unwrap();
        let edited_include = wrapper_fingerprint(root, &include).unwrap();
        assert_ne!(edited_include, baseline);
    }
}
