//! `cadmuscli dist` — assemble the Kobo distribution directory.
//!
//! Copies the compiled Cadmus binary, shared libraries, fonts, icons, and
//! other assets into a `dist/` directory that mirrors the layout expected on
//! the Kobo device.
//!
//! ## Prerequisites
//!
//! - `cadmuscli build-kobo` must have been run first.
//! - `libs/` must contain the ARM shared libraries.
//! - `bin/`, `resources/`, and `hyphenation-patterns/` must exist.
//!
//! ## Output layout
//!
//! ```text
//! dist/
//! ├── cadmus                  (ARM binary)
//! ├── libs/                   (versioned .so files)
//! ├── fonts/
//! ├── icons/
//! ├── css/
//! ├── hyphenation-patterns/
//! ├── bin/
//! ├── resources/
//! ├── website/
//! ├── Settings-sample.toml
//! ├── LICENSE
//! └── *.sh                    (contrib scripts)
//! ```

use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::Args;
use flate2::Compression;
use flate2::write::GzEncoder;
use walkdir::WalkDir;
use wildmatch::WildMatch;

use super::docs;
use super::util::{cmd, fs, workspace};
use build_deps::build::kobo;
use build_deps::lock::FileLock;
use build_deps::versions;

/// Arguments for `cadmuscli dist`.
#[derive(Debug, Args)]
pub struct DistArgs {
    /// Build for the test feature set (`--features test`).
    #[arg(long)]
    pub test: bool,
}

/// Assembles the Kobo distribution directory.
///
/// Holds the docs build lock while copying `website/out/` into `dist/`, so a
/// concurrent docs build cannot replace the site mid-copy.
///
/// # Errors
///
/// Returns an error if the docs build lock cannot be acquired, or if the ARM
/// binary or any required asset is missing.
pub fn run(args: DistArgs) -> Result<()> {
    let root = workspace::root()?;
    let docs_lock = docs::lock(&root)?;
    assemble(&root, &args, &docs_lock)
}

/// Assembles the Kobo distribution directory while `_docs_lock` is held.
///
/// # Errors
///
/// Returns an error if the ARM binary or any required asset is missing.
pub(crate) fn assemble(root: &Path, args: &DistArgs, _docs_lock: &FileLock) -> Result<()> {
    let binary = root.join("target/arm-unknown-linux-gnueabihf/release/cadmus");
    if !binary.exists() {
        bail!(
            "ARM binary not found at {}.\n\
             Run `cadmuscli build-kobo` first.",
            binary.display()
        );
    }

    let dist_dir = root.join("dist");
    if dist_dir.exists() {
        std::fs::remove_dir_all(&dist_dir).context("failed to remove existing dist/")?;
    }
    std::fs::create_dir_all(&dist_dir)?;
    std::fs::create_dir_all(dist_dir.join("libs"))?;
    std::fs::create_dir_all(dist_dir.join("dictionaries"))?;

    copy_libraries(root, &dist_dir)?;
    copy_assets(root, &dist_dir)?;
    copy_website(root, &dist_dir)?;
    copy_binary(root, &dist_dir)?;
    strip_and_patch(root, &dist_dir)?;
    clean_user_files(&dist_dir)?;

    if args.test {
        println!("Test build assembled in dist/");
    } else {
        println!("Distribution assembled in dist/");
    }

    Ok(())
}

/// Copies ARM shared libraries from `libs/` into `dist/libs/` with versioned
/// names expected by the Kobo runtime linker.
pub(crate) fn copy_libraries(root: &Path, dist_dir: &Path) -> Result<()> {
    let libs_dir = root.join("libs");
    let dist_libs = dist_dir.join("libs");

    for &lib in versions::SONAMES {
        let soname = kobo::soname(&libs_dir, lib)?;
        let src = libs_dir.join(lib);
        let dest = dist_libs.join(&soname);
        std::fs::copy(&src, &dest).with_context(|| {
            format!(
                "failed to copy {} → {}\n\
                 Run `cadmuscli build-kobo` to build the libraries.",
                src.display(),
                dest.display()
            )
        })?;
    }

    Ok(())
}

/// Copies static assets (fonts, icons, etc.) into `dist/`.
fn copy_assets(root: &Path, dist_dir: &Path) -> Result<()> {
    let dirs = [
        "hyphenation-patterns",
        "bin",
        "icons",
        "resources",
        "fonts",
        "css",
    ];

    for dir in dirs {
        let src = root.join(dir);
        if !src.exists() {
            let hint = if dir == "fonts" {
                "Run `cadmuscli download-fonts` to download it."
            } else {
                "Run `cadmuscli download-assets` to download it."
            };
            bail!(
                "Required asset directory '{}' not found.\n\
                 {hint}",
                src.display()
            );
        }
        fs::copy_dir_all(&src, &dist_dir.join(dir))?;
    }

    // Contrib scripts and sample config
    for entry in std::fs::read_dir(root.join("contrib"))? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "sh") {
            std::fs::copy(&path, dist_dir.join(entry.file_name()))?;
        }
    }

    std::fs::copy(
        root.join("contrib/Settings-sample.toml"),
        dist_dir.join("Settings-sample.toml"),
    )?;

    std::fs::copy(root.join("LICENSE"), dist_dir.join("LICENSE"))?;

    Ok(())
}

/// Copies the exported documentation site into `dist/website`.
///
/// `cadmuscli kobo deploy` rsyncs `dist/`, so this copy is what makes the
/// companion site reachable on the device. Test and release distributions both
/// require the site. Documentation pages, their text assets, the search index
/// and the Rust API docs are stored gzipped, see [`gzip_website`].
fn copy_website(root: &Path, dist_dir: &Path) -> Result<()> {
    let src = root.join("website/out");
    if !src.exists() {
        bail!(
            "Documentation site not found at {}.\n\
             Run 'cadmuscli docs' first",
            src.display()
        );
    }
    let website = dist_dir.join("website");
    fs::copy_site(&src, &website)?;
    gzip_website(&website)
}
/// Compresses the site files the device serves from stored `.gz` siblings.
///
/// The redirect map stays plain for the server to read, and files already
/// compressed (PNG, WOFF2, and similar) are left alone.
fn gzip_website(website: &Path) -> Result<()> {
    gzip_tree(&website.join("_shared/api"))?;
    gzip_text_tree(&website.join("_next/static"))?;

    for entry in std::fs::read_dir(website)
        .with_context(|| format!("failed to read website directory {}", website.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() && path.join("guide").is_dir() {
            gzip_text_tree(&path.join("guide"))?;
        }
    }

    let search = website.join("_shared/docs-search.json");
    if search.is_file() {
        gzip_file(&search)?;
    }
    Ok(())
}

/// Text extensions the documentation pages load from the static export.
const TEXT_ASSET_EXTENSIONS: &[&str] = &[
    "cjs",
    "css",
    "html",
    "htm",
    "js",
    "json",
    "map",
    "md",
    "mjs",
    "svg",
    "txt",
    "webmanifest",
    "xml",
];

/// Replaces compressible text files under `dir` with `.gz` siblings.
fn gzip_text_tree(dir: &Path) -> Result<()> {
    gzip_tree_if(dir, |path| {
        path.extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| TEXT_ASSET_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
    })
}

/// Replaces every file under `dir` accepted by `keep` with a gzip copy.
///
/// A missing `dir` is not an error.
fn gzip_tree_if(dir: &Path, keep: impl Fn(&Path) -> bool) -> Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    let entries = WalkDir::new(dir)
        .into_iter()
        .collect::<Result<Vec<_>, _>>()
        .with_context(|| format!("failed to walk {}", dir.display()))?;
    entries
        .iter()
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_none_or(|ext| ext != "gz") && keep(path))
        .try_for_each(gzip_file)
}

/// Maximum file size the device server will serve, before or after inflation.
const MAX_GZIP_FILE_BYTES: u64 = 32 * 1024 * 1024;

/// Writes `<path>.gz` at the best compression level, then removes `path`.
fn gzip_file(path: &Path) -> Result<()> {
    let meta =
        std::fs::metadata(path).with_context(|| format!("failed to read {}", path.display()))?;
    if meta.len() > MAX_GZIP_FILE_BYTES {
        bail!(
            "{} is {} bytes, over the 32 MiB server file limit",
            path.display(),
            meta.len()
        );
    }
    let mut gz = path.as_os_str().to_owned();
    gz.push(".gz");
    let gz = PathBuf::from(gz);
    let mut input =
        std::fs::File::open(path).with_context(|| format!("failed to open {}", path.display()))?;
    let output =
        std::fs::File::create(&gz).with_context(|| format!("failed to create {}", gz.display()))?;
    let mut encoder = GzEncoder::new(output, Compression::best());
    io::copy(&mut input, &mut encoder)
        .with_context(|| format!("failed to compress {}", path.display()))?;
    encoder
        .finish()
        .with_context(|| format!("failed to finish {}", gz.display()))?;
    std::fs::remove_file(path).with_context(|| format!("failed to remove {}", path.display()))
}

/// Replaces every file under `dir` with a gzip copy named `<file>.gz`.
///
/// A missing `dir` is not an error.
fn gzip_tree(dir: &Path) -> Result<()> {
    gzip_tree_if(dir, |_| true)
}

/// Copies the compiled ARM binary into `dist/`.
fn copy_binary(root: &Path, dist_dir: &Path) -> Result<()> {
    std::fs::copy(
        root.join("target/arm-unknown-linux-gnueabihf/release/cadmus"),
        dist_dir.join("cadmus"),
    )
    .context("failed to copy cadmus binary")?;
    Ok(())
}

/// Strips debug symbols and removes RPATH from the binary and all libraries.
///
/// RPATH is removed so the libraries resolve against the device's default
/// linker search paths rather than the build host's paths.
fn strip_and_patch(root: &Path, dist_dir: &Path) -> Result<()> {
    strip_and_patch_files(root, &dist_dir.join("cadmus"), &dist_dir.join("libs"))
}

/// Removes RPATH from every library in `libs_dir`, then strips `binary` and
/// those libraries.
pub(crate) fn strip_and_patch_files(root: &Path, binary: &Path, libs_dir: &Path) -> Result<()> {
    for entry in std::fs::read_dir(libs_dir)? {
        let path = entry?.path();
        cmd::run(
            "patchelf",
            &["--remove-rpath", &path.to_string_lossy()],
            root,
            &[],
        )?;
    }

    let mut strip_targets = vec![binary.to_string_lossy().into_owned()];
    for entry in std::fs::read_dir(libs_dir)? {
        strip_targets.push(entry?.path().to_string_lossy().into_owned());
    }

    let strip_refs: Vec<&str> = strip_targets.iter().map(String::as_str).collect();
    cmd::run("arm-linux-gnueabihf-strip", &strip_refs, root, &[])
}

/// Removes user-specific files that should not be distributed.
fn clean_user_files(dist_dir: &Path) -> Result<()> {
    let patterns: &[(&str, &str)] = &[("css", "*-user.css"), ("hyphenation-patterns", "*.bounds")];

    for (subdir, pattern) in patterns {
        let dir = dist_dir.join(subdir);
        if dir.exists() {
            remove_matching(&dir, pattern)?;
        }
    }

    Ok(())
}

/// Removes files in `dir` whose names match the glob `pattern`.
fn remove_matching(dir: &Path, pattern: &str) -> Result<()> {
    let matcher = WildMatch::new(pattern);

    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if let Some(name) = path.file_name().and_then(|n| n.to_str())
            && matcher.matches(name)
        {
            std::fs::remove_file(&path)
                .with_context(|| format!("failed to remove {}", path.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn remove_matching_deletes_only_matching_entries() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();

        fs::write(dir.join("default-user.css"), b"x").unwrap();
        fs::write(dir.join("default.css"), b"x").unwrap();
        fs::write(dir.join("wifi-enable-eth0.sh"), b"x").unwrap();
        fs::write(dir.join("wifi-enable.sh"), b"x").unwrap();

        remove_matching(dir, "*-user.css").unwrap();
        remove_matching(dir, "wifi-*-*.sh").unwrap();

        assert!(!dir.join("default-user.css").exists());
        assert!(dir.join("default.css").exists());
        assert!(!dir.join("wifi-enable-eth0.sh").exists());
        assert!(dir.join("wifi-enable.sh").exists());
    }

    #[test]
    fn gzip_tree_replaces_files_with_inflatable_gz_siblings() {
        use std::io::Read;

        let tmp = tempfile::tempdir().unwrap();
        let api = tmp.path().join("api");
        fs::create_dir_all(api.join("nested")).unwrap();
        let page = "<html>".repeat(500);
        fs::write(api.join("index.html"), &page).unwrap();
        fs::write(api.join("nested/a.js"), b"let a = 1;").unwrap();
        fs::write(api.join("kept.gz"), b"already compressed").unwrap();

        gzip_tree(&api).unwrap();

        assert!(!api.join("index.html").exists());
        assert!(!api.join("nested/a.js").exists());
        let mut inflated = String::new();
        flate2::read::GzDecoder::new(fs::File::open(api.join("index.html.gz")).unwrap())
            .read_to_string(&mut inflated)
            .unwrap();
        assert_eq!(inflated, page);
        assert!(api.join("nested/a.js.gz").exists());
        assert_eq!(
            fs::read(api.join("kept.gz")).unwrap(),
            b"already compressed"
        );
        assert!(!api.join("kept.gz.gz").exists());
    }

    #[test]
    fn gzip_tree_accepts_a_missing_directory() {
        let tmp = tempfile::tempdir().unwrap();
        gzip_tree(&tmp.path().join("absent")).unwrap();
    }

    #[test]
    fn gzip_website_compresses_docs_and_text_assets_only() {
        let tmp = tempfile::tempdir().unwrap();
        let website = tmp.path().join("website");
        for dir in [
            "_shared/api",
            "_next/static",
            "en/guide/nested",
            "fr/guide",
            "en/companion",
        ] {
            fs::create_dir_all(website.join(dir)).unwrap();
        }
        for file in [
            "_shared/api/index.html",
            "_shared/docs-search.json",
            "_next/static/app.js",
            "_next/static/logo.png",
            "en/guide/index.html",
            "en/guide/nested/page.html",
            "en/guide/diagram.svg",
            "en/guide/diagram.png",
            "en/guide/font.woff2",
            "fr/guide/index.html",
            "en/companion/index.html",
        ] {
            fs::write(website.join(file), b"text").unwrap();
        }

        gzip_website(&website).unwrap();

        for file in [
            "_shared/api/index.html",
            "_shared/docs-search.json",
            "_next/static/app.js",
            "en/guide/index.html",
            "en/guide/nested/page.html",
            "en/guide/diagram.svg",
            "fr/guide/index.html",
        ] {
            let path = website.join(file);
            assert!(!path.exists(), "{file} should be compressed");
            assert!(
                path.with_extension(format!(
                    "{}.gz",
                    path.extension().unwrap().to_string_lossy()
                ))
                .exists()
            );
        }
        for file in [
            "_next/static/logo.png",
            "en/guide/diagram.png",
            "en/guide/font.woff2",
            "en/companion/index.html",
        ] {
            assert!(website.join(file).exists(), "{file} should be left alone");
        }
    }

    #[test]
    fn gzip_website_accepts_a_partial_export() {
        let tmp = tempfile::tempdir().unwrap();
        gzip_website(tmp.path()).unwrap();
    }

    #[test]
    fn gzip_file_rejects_an_oversize_file_and_names_it() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("huge.json");
        let file = fs::File::create(&path).unwrap();
        file.set_len(MAX_GZIP_FILE_BYTES + 1).unwrap();
        drop(file);

        let error = gzip_file(&path).unwrap_err().to_string();
        assert!(error.contains("huge.json"), "{error}");
        assert!(path.exists());
        assert!(!tmp.path().join("huge.json.gz").exists());
    }
}
