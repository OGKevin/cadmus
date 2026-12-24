//! `cadmuscli copy-from-main` — seed a linked checkout with artifacts from its
//! main checkout.
//!
//! A linked checkout (a git worktree, including a colocated jj workspace)
//! shares the common `.git` repository with the main checkout that owns it.
//! Untracked build outputs, downloaded resources, and cached native libraries
//! live outside git, so a freshly created linked checkout has none of them.
//! This command copies each missing artifact from the main checkout to the
//! same relative path in the linked checkout. Existing destinations are never
//! overwritten or merged into, and the main checkout is only ever read.
//!
//! Copies are copy-on-write where the filesystem supports it (btrfs, XFS with
//! reflinks, APFS): both checkouts share the same disk blocks until one of
//! them changes a file, so a copy is quick and takes almost no extra space.
//! Elsewhere, such as on ext4, or when the checkouts are on different
//! filesystems, [`std::fs::copy`] makes an ordinary full copy. Either way the
//! files are independent: a change in one checkout never reaches the other.
//!
//! Version-checked native libraries are copied only when the main checkout's
//! cache matches the linked checkout's current submodule revisions. Their text
//! files have main-checkout paths rewritten to the linked checkout, because
//! build trees embed the absolute path they were configured with. Symlinks are
//! preserved, and absolute symlinks into the main checkout are retargeted to
//! the linked checkout.
//!
//! ## Usage
//!
//! ```text
//! cadmuscli copy-from-main
//! ```
//!
//! Every copied artifact is staged under the linked checkout's `target/`
//! directory (already ignored by git and on the same filesystem) and renamed
//! into place, so an interrupted run leaves no partial destination behind.
//!
//! # Errors
//!
//! Returns an error if any artifact fails to copy; the remaining artifacts are
//! still attempted and every failure is reported.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fs::{self, File, FileTimes, Metadata};
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, anyhow, bail};

use build_deps::build::{kobo, native, sqlite};
use build_deps::git;
use build_deps::lock;
use build_deps::versions::LIBRARY_NAMES;

use super::util::workspace;

/// Artifacts that are always copied when missing from the linked checkout.
const UNCONDITIONAL_ARTIFACTS: &[&str] = &[
    "bin",
    "resources",
    "hyphenation-patterns",
    "fonts",
    ".cache",
    "docs/mermaid.min.js",
    "website/node_modules",
    ".agents/plugins/node_modules",
];

/// Artifacts written by `cadmuscli docs`, guarded by the main checkout's docs
/// build lock.
const DOCS_ARTIFACTS: &[&str] = &["docs/book", "website/out", "website/storybook-static"];

/// Name prefix of staging paths and their per-run lock files under `target/`.
const STAGING_PREFIX: &str = ".copy-from-main-";

/// Top-level entries of `website/node_modules` that are never copied.
const NODE_MODULES_TOP_LEVEL_EXCLUDES: &[&str] = &[".cache"];

/// Suffixes and filenames of native build files that can embed checkout paths.
const PATH_REWRITE_SUFFIXES: &[&str] = &[".pc", ".la", ".cmake"];
const PATH_REWRITE_FILENAMES: &[&str] = &["libtool", "config.status"];

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// A single checkout-relative artifact directory or file.
struct Artifact {
    rel: PathBuf,
    native: bool,
    skip_top_level: &'static [&'static str],
}

impl Artifact {
    fn new(rel: impl Into<PathBuf>, native: bool) -> Self {
        Self {
            rel: rel.into(),
            native,
            skip_top_level: &[],
        }
    }

    fn with_top_level_excludes(mut self, excludes: &'static [&'static str]) -> Self {
        self.skip_top_level = excludes;
        self
    }
}

/// Injected cache-validity checks, evaluated against the linked checkout's
/// submodule revisions and the main checkout's cached artifacts.
struct Verifiers<'a> {
    sqlite: &'a dyn Fn(&Path, &Path, &str) -> bool,
    native: &'a dyn Fn(&Path, &Path) -> bool,
    kobo: &'a dyn Fn(&Path, &Path) -> bool,
}

/// Roots and platform details needed to copy artifacts.
struct CopyContext<'a> {
    linked: &'a Path,
    main: &'a Path,
    host_triple: &'a str,
    host_wrapper_dir: &'a str,
    verifiers: Verifiers<'a>,
}

/// Result of a copy run that attempted every artifact.
#[derive(Default)]
struct Outcome {
    copied: Vec<PathBuf>,
    failures: Vec<(PathBuf, String)>,
}

/// Whether an artifact was placed at its destination.
enum CopyStatus {
    Copied,
    Skipped,
}

/// Copy missing artifacts from the main checkout into the linked checkout.
///
/// # Errors
///
/// Returns an error if the workspace root cannot be resolved, or if one or
/// more artifacts fail to copy. Individual failures do not stop the remaining
/// artifacts from being attempted.
pub fn run() -> Result<()> {
    let root = workspace::root()?;
    let main_repo = git::main_checkout(&root);
    let Some(main) = main_repo.as_ref().and_then(|repo| repo.workdir()) else {
        println!("This checkout is not a linked checkout; nothing to copy.");
        return Ok(());
    };

    let host = native::host_triple();
    let sqlite_check: fn(&Path, &Path, &str) -> bool = sqlite::is_cached_at;
    let native_check: fn(&Path, &Path) -> bool = native::native_cache_complete_at;
    let kobo_check: fn(&Path, &Path) -> bool = kobo::kobo_artifacts_present_at;
    let verifiers = Verifiers {
        sqlite: &sqlite_check,
        native: &native_check,
        kobo: &kobo_check,
    };
    let context = CopyContext {
        linked: &root,
        main,
        host_triple: &host,
        host_wrapper_dir: host_wrapper_dir(),
        verifiers,
    };

    let outcome = copy_from_main(&context)?;
    for artifact in &outcome.copied {
        println!("Copied {}", artifact.display());
    }
    if !outcome.failures.is_empty() {
        for (artifact, message) in &outcome.failures {
            eprintln!("Failed to copy {}: {message}", artifact.display());
        }
        let listed = outcome
            .failures
            .iter()
            .map(|(artifact, _)| artifact.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(anyhow!(
            "failed to copy artifacts from main checkout: {listed}"
        ));
    }
    if outcome.copied.is_empty() {
        println!("Nothing to copy from main checkout.");
    }
    Ok(())
}

/// Returns the `target/mupdf_wrapper/` platform directory for the host OS.
fn host_wrapper_dir() -> &'static str {
    if cfg!(target_os = "macos") {
        "Darwin"
    } else {
        "Linux"
    }
}

/// Copy every missing artifact, recording successes and failures instead of
/// stopping at the first error.
///
/// # Errors
///
/// Returns an error if the run lock cannot be acquired or stale staging
/// paths cannot be inspected.
fn copy_from_main(context: &CopyContext) -> Result<Outcome> {
    let _run_lock = RunLock::acquire(context.linked)?;
    cleanup_stale_staging(context.linked)?;
    let mut outcome = Outcome::default();
    let mut handled = HashSet::new();

    for artifact in unconditional_artifacts() {
        process_artifact(&artifact, context, &mut handled, &mut outcome);
    }
    process_docs(context, &mut handled, &mut outcome)?;
    process_sqlite(context, &mut handled, &mut outcome);
    process_host_native(context, &mut handled, &mut outcome);
    process_kobo_native(context, &mut handled, &mut outcome);

    Ok(outcome)
}

/// Copy docs artifacts only while the main checkout is not running its docs
/// build.
fn process_docs(
    context: &CopyContext,
    handled: &mut HashSet<PathBuf>,
    outcome: &mut Outcome,
) -> Result<()> {
    let artifacts: Vec<Artifact> = DOCS_ARTIFACTS
        .iter()
        .map(|rel| Artifact::new(*rel, false))
        .collect();
    let pending: Vec<&Artifact> = artifacts
        .iter()
        .filter(|artifact| {
            !handled.contains(&artifact.rel) && !path_present(&context.linked.join(&artifact.rel))
        })
        .collect();
    if pending.is_empty()
        || !pending
            .iter()
            .any(|artifact| path_present(&context.main.join(&artifact.rel)))
    {
        return Ok(());
    }
    let lock_path = context.main.join("target/.docs-build.lock");
    let shared = lock::try_shared(&lock_path)
        .with_context(|| format!("failed to inspect docs build lock {}", lock_path.display()))?;
    let Some(_guard) = shared else {
        println!("Main checkout is building docs; skipping docs artifacts.");
        return Ok(());
    };
    for artifact in pending {
        process_artifact(artifact, context, handled, outcome);
    }
    Ok(())
}

/// Build the list of artifacts that need no version check.
fn unconditional_artifacts() -> Vec<Artifact> {
    UNCONDITIONAL_ARTIFACTS
        .iter()
        .map(|rel| {
            let artifact = Artifact::new(*rel, false);
            if *rel == "website/node_modules" {
                artifact.with_top_level_excludes(NODE_MODULES_TOP_LEVEL_EXCLUDES)
            } else {
                artifact
            }
        })
        .collect()
}

/// Copy SQLite artifacts for the host and Kobo targets.
fn process_sqlite(context: &CopyContext, handled: &mut HashSet<PathBuf>, outcome: &mut Outcome) {
    let mut targets = vec![context.host_triple];
    if context.host_triple != sqlite::KOBO_TARGET {
        targets.push(sqlite::KOBO_TARGET);
    }
    for target in targets {
        let artifact = Artifact::new(sqlite_relative_path(target), true);
        process_versioned_group(
            std::slice::from_ref(&artifact),
            context,
            handled,
            outcome,
            || (context.verifiers.sqlite)(context.linked, context.main, target),
        );
    }
}

/// Copy the host native libraries when their cache is complete.
fn process_host_native(
    context: &CopyContext,
    handled: &mut HashSet<PathBuf>,
    outcome: &mut Outcome,
) {
    let build_root = format!("target/cadmus-build-deps/{}", context.host_triple);
    let artifacts = [
        Artifact::new(format!("{build_root}/libwebp"), true),
        Artifact::new(format!("{build_root}/mupdf"), true),
        Artifact::new(
            format!("target/mupdf_wrapper/{}", context.host_wrapper_dir),
            true,
        ),
    ];
    process_versioned_group(&artifacts, context, handled, outcome, || {
        (context.verifiers.native)(context.linked, context.main)
    });
}

/// Copy the Kobo libraries and wrapper when their cache is complete.
fn process_kobo_native(
    context: &CopyContext,
    handled: &mut HashSet<PathBuf>,
    outcome: &mut Outcome,
) {
    let build_root = format!("target/cadmus-build-deps/{}", sqlite::KOBO_TARGET);
    let mut artifacts: Vec<Artifact> = LIBRARY_NAMES
        .iter()
        .map(|name| Artifact::new(format!("{build_root}/{name}"), true))
        .collect();
    artifacts.push(Artifact::new("target/mupdf_wrapper/Kobo", true));
    artifacts.push(Artifact::new("libs", true));
    process_versioned_group(&artifacts, context, handled, outcome, || {
        (context.verifiers.kobo)(context.linked, context.main)
    });
}

/// Returns the relative build path of SQLite for `target`.
fn sqlite_relative_path(target: &str) -> String {
    format!("target/cadmus-build-deps/{target}/sqlite")
}

/// A version-checked artifact copied to a staging path and awaiting placement.
struct StagedArtifact {
    rel: PathBuf,
    temporary: PathBuf,
}

/// Copy missing artifacts in a version-checked group after first confirming
/// that at least one destination is absent, then reverify the cache after
/// staging and before renaming any artifact into place.
fn process_versioned_group<F>(
    artifacts: &[Artifact],
    context: &CopyContext,
    handled: &mut HashSet<PathBuf>,
    outcome: &mut Outcome,
    is_valid: F,
) where
    F: Fn() -> bool,
{
    let pending: Vec<&Artifact> = artifacts
        .iter()
        .filter(|artifact| {
            !handled.contains(&artifact.rel) && !path_present(&context.linked.join(&artifact.rel))
        })
        .collect();
    if pending.is_empty() || !is_valid() {
        return;
    }
    let (staged, stage_failures) = stage_pending(pending, context, handled);
    if staged.is_empty() {
        outcome.failures.extend(stage_failures);
        return;
    }
    if !is_valid() {
        for item in staged {
            remove_temp(&item.temporary);
        }
        return;
    }
    for item in staged {
        let destination = context.linked.join(&item.rel);
        match finish_place(&item.temporary, &destination) {
            Ok(CopyStatus::Copied) => outcome.copied.push(item.rel),
            Ok(CopyStatus::Skipped) => {}
            Err(error) => outcome.failures.push((item.rel, format!("{error:#}"))),
        }
    }
    outcome.failures.extend(stage_failures);
}

/// Stage each pending artifact that has a source and a still-missing
/// destination.
fn stage_pending(
    pending: Vec<&Artifact>,
    context: &CopyContext,
    handled: &mut HashSet<PathBuf>,
) -> (Vec<StagedArtifact>, Vec<(PathBuf, String)>) {
    let mut staged = Vec::new();
    let mut failures = Vec::new();
    for artifact in pending {
        if !handled.insert(artifact.rel.clone()) {
            continue;
        }
        let source = context.main.join(&artifact.rel);
        let destination = context.linked.join(&artifact.rel);
        if path_present(&destination) {
            continue;
        }
        let metadata = match fs::symlink_metadata(&source) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => {
                failures.push((
                    artifact.rel.clone(),
                    format!("failed to read {}: {error}", source.display()),
                ));
                continue;
            }
        };
        match stage_artifact(&source, &metadata, artifact, context) {
            Ok(temporary) => staged.push(StagedArtifact {
                rel: artifact.rel.clone(),
                temporary,
            }),
            Err(error) => failures.push((artifact.rel.clone(), format!("{error:#}"))),
        }
    }
    (staged, failures)
}

/// Copy one artifact when its destination is missing and its source exists.
fn process_artifact(
    artifact: &Artifact,
    context: &CopyContext,
    handled: &mut HashSet<PathBuf>,
    outcome: &mut Outcome,
) {
    if !handled.insert(artifact.rel.clone()) {
        return;
    }
    let source = context.main.join(&artifact.rel);
    let destination = context.linked.join(&artifact.rel);
    if path_present(&destination) {
        return;
    }
    let metadata = match fs::symlink_metadata(&source) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return,
        Err(error) => {
            outcome.failures.push((
                artifact.rel.clone(),
                format!("failed to read {}: {error}", source.display()),
            ));
            return;
        }
    };
    match copy_artifact(&source, &destination, &metadata, artifact, context) {
        Ok(CopyStatus::Copied) => outcome.copied.push(artifact.rel.clone()),
        Ok(CopyStatus::Skipped) => {}
        Err(error) => outcome
            .failures
            .push((artifact.rel.clone(), format!("{error:#}"))),
    }
}

/// Copy `source` into a unique temporary path and atomically place it at
/// `destination` unless another process got there first.
fn copy_artifact(
    source: &Path,
    destination: &Path,
    metadata: &Metadata,
    artifact: &Artifact,
    context: &CopyContext,
) -> Result<CopyStatus> {
    let temporary = stage_artifact(source, metadata, artifact, context)?;
    finish_place(&temporary, destination)
}

/// Populate a unique temporary path with a copy of `source`.
fn stage_artifact(
    source: &Path,
    metadata: &Metadata,
    artifact: &Artifact,
    context: &CopyContext,
) -> Result<PathBuf> {
    let temporary = unique_temp_path(context.linked)?;
    if let Err(error) = prepare_temp(source, metadata, &temporary, artifact, context) {
        remove_temp(&temporary);
        return Err(error);
    }
    Ok(temporary)
}

/// Atomically place a staged artifact and clean the temporary path on
/// failure or a racing destination creation.
fn finish_place(temporary: &Path, destination: &Path) -> Result<CopyStatus> {
    match place_temp(temporary, destination) {
        Ok(CopyStatus::Copied) => Ok(CopyStatus::Copied),
        Ok(CopyStatus::Skipped) => {
            remove_temp(temporary);
            Ok(CopyStatus::Skipped)
        }
        Err(error) => {
            remove_temp(temporary);
            if path_present(destination) {
                Ok(CopyStatus::Skipped)
            } else {
                Err(error)
            }
        }
    }
}

/// Populate `temporary` with a copy of `source`, preserving its type.
fn prepare_temp(
    source: &Path,
    metadata: &Metadata,
    temporary: &Path,
    artifact: &Artifact,
    context: &CopyContext,
) -> Result<()> {
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        copy_symlink(source, temporary, context)
    } else if file_type.is_dir() {
        fs::create_dir(temporary)
            .with_context(|| format!("failed to create {}", temporary.display()))?;
        copy_tree_contents(source, temporary, artifact, context, true)?;
        preserve_metadata(metadata, temporary)
    } else if file_type.is_file() {
        fs::copy(source, temporary)
            .with_context(|| format!("failed to copy {}", source.display()))?;
        if artifact.native {
            maybe_rewrite_native_file(temporary, metadata, context)?;
        }
        preserve_metadata(metadata, temporary)
    } else {
        bail!("unsupported file type at {}", source.display())
    }
}

/// Move the completed temporary entry to its final destination.
fn place_temp(temporary: &Path, destination: &Path) -> Result<CopyStatus> {
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }
    if path_present(destination) {
        return Ok(CopyStatus::Skipped);
    }
    match fs::rename(temporary, destination) {
        Ok(()) => Ok(CopyStatus::Copied),
        Err(_) if path_present(destination) => Ok(CopyStatus::Skipped),
        Err(error) => Err(error).with_context(|| {
            format!(
                "failed to move {} to {}",
                temporary.display(),
                destination.display()
            )
        }),
    }
}

/// Recursively copy directory contents, optionally skipping top-level entries.
fn copy_tree_contents(
    source: &Path,
    destination: &Path,
    artifact: &Artifact,
    context: &CopyContext,
    top_level: bool,
) -> Result<()> {
    let entries = fs::read_dir(source)
        .with_context(|| format!("failed to read directory {}", source.display()))?;
    for entry in entries {
        let entry =
            entry.with_context(|| format!("failed to read an entry in {}", source.display()))?;
        let name = entry.file_name();
        if top_level
            && artifact
                .skip_top_level
                .iter()
                .any(|skip| name.as_os_str() == OsStr::new(skip))
        {
            continue;
        }
        copy_entry(&entry.path(), &destination.join(&name), artifact, context)?;
    }
    Ok(())
}

/// Copy one directory entry according to its file type.
fn copy_entry(
    source: &Path,
    destination: &Path,
    artifact: &Artifact,
    context: &CopyContext,
) -> Result<()> {
    let metadata = fs::symlink_metadata(source)
        .with_context(|| format!("failed to inspect {}", source.display()))?;
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        copy_symlink(source, destination, context)
    } else if file_type.is_dir() {
        fs::create_dir(destination)
            .with_context(|| format!("failed to create {}", destination.display()))?;
        copy_tree_contents(source, destination, artifact, context, false)?;
        preserve_metadata(&metadata, destination)
    } else if file_type.is_file() {
        fs::copy(source, destination)
            .with_context(|| format!("failed to copy {}", source.display()))?;
        if artifact.native {
            maybe_rewrite_native_file(destination, &metadata, context)?;
        }
        preserve_metadata(&metadata, destination)
    } else {
        bail!("unsupported file type at {}", source.display())
    }
}

/// Recreate a symlink, retargeting absolute links into the main checkout.
fn copy_symlink(source: &Path, destination: &Path, context: &CopyContext) -> Result<()> {
    let target = fs::read_link(source)
        .with_context(|| format!("failed to read symlink {}", source.display()))?;
    let target = retarget_symlink(target, context.main, context.linked);
    std::os::unix::fs::symlink(&target, destination).with_context(|| {
        format!(
            "failed to create symlink {} -> {}",
            destination.display(),
            target.display()
        )
    })
}

/// Point absolute symlinks that live inside the main checkout at the linked
/// checkout instead.
fn retarget_symlink(target: PathBuf, main: &Path, linked: &Path) -> PathBuf {
    if !target.is_absolute() {
        return target;
    }
    match target.strip_prefix(main) {
        Ok(relative) => linked.join(relative),
        Err(_) => target,
    }
}

/// Rewrite embedded main-checkout paths in native build metadata files.
fn maybe_rewrite_native_file(
    destination: &Path,
    source_metadata: &Metadata,
    context: &CopyContext,
) -> Result<()> {
    let Some(name) = destination.file_name().and_then(OsStr::to_str) else {
        return Ok(());
    };
    if !needs_path_rewrite(name) {
        return Ok(());
    }
    let bytes = fs::read(destination)
        .with_context(|| format!("failed to read {}", destination.display()))?;
    let Ok(text) = String::from_utf8(bytes) else {
        return Ok(());
    };
    let (Some(main), Some(linked)) = (context.main.to_str(), context.linked.to_str()) else {
        return Ok(());
    };
    let rewritten = rewrite_path_prefixes(&text, main, linked);
    if rewritten == text {
        return Ok(());
    }
    if source_metadata.permissions().readonly() {
        make_writable(destination)?;
    }
    fs::write(destination, rewritten)
        .with_context(|| format!("failed to rewrite {}", destination.display()))
}

/// Returns whether a native file's name is one the build system uses to store
/// installation paths.
fn needs_path_rewrite(name: &str) -> bool {
    PATH_REWRITE_SUFFIXES
        .iter()
        .any(|suffix| name.ends_with(suffix))
        || PATH_REWRITE_FILENAMES.contains(&name)
}

/// Replace whole-path occurrences of `main` with `linked`, leaving longer
/// sibling paths such as `{main}-slint` untouched.
fn rewrite_path_prefixes(text: &str, main: &str, linked: &str) -> String {
    if main.is_empty() || main == linked {
        return text.to_string();
    }
    let mut matches = Vec::new();
    let mut search_from = 0;
    while let Some(relative) = text[search_from..].find(main) {
        let index = search_from + relative;
        let after = index + main.len();
        if has_path_boundary(text, after) {
            matches.push(index);
            search_from = after;
        } else {
            search_from = index + text[index..].chars().next().map_or(1, char::len_utf8);
        }
    }
    if matches.is_empty() {
        return text.to_string();
    }
    let mut output = String::with_capacity(text.len());
    let mut cursor = 0;
    for index in matches {
        output.push_str(&text[cursor..index]);
        output.push_str(linked);
        cursor = index + main.len();
    }
    output.push_str(&text[cursor..]);
    output
}

/// Returns whether the character at `index` terminates a path prefix.
fn has_path_boundary(text: &str, index: usize) -> bool {
    let next = text[index..].chars().next();
    match next {
        None => true,
        Some('/') | Some('\'') | Some('"') => true,
        Some(character) => character.is_whitespace(),
    }
}

/// Add owner write permission so a rewritten copy can be written.
fn make_writable(path: &Path) -> Result<()> {
    let mut permissions = fs::metadata(path)
        .with_context(|| format!("failed to inspect {}", path.display()))?
        .permissions();
    permissions.set_mode(permissions.mode() | 0o200);
    fs::set_permissions(path, permissions)
        .with_context(|| format!("failed to make {} writable", path.display()))
}

/// Preserve modification time and permissions from the source metadata.
fn preserve_metadata(metadata: &Metadata, destination: &Path) -> Result<()> {
    let modified = metadata.modified().with_context(|| {
        format!(
            "failed to read modification time for {}",
            destination.display()
        )
    })?;
    let times = FileTimes::new().set_modified(modified);
    let file = File::options()
        .read(true)
        .open(destination)
        .with_context(|| format!("failed to open {} to set times", destination.display()))?;
    file.set_times(times).with_context(|| {
        format!(
            "failed to set modification time for {}",
            destination.display()
        )
    })?;
    fs::set_permissions(destination, metadata.permissions())
        .with_context(|| format!("failed to set permissions for {}", destination.display()))
}

/// Lock file held for the duration of one copy run so another run can tell
/// live staging paths from abandoned ones.
struct RunLock {
    path: PathBuf,
    guard: Option<lock::FileLock>,
}

impl RunLock {
    fn acquire(linked: &Path) -> Result<Self> {
        let target = linked.join("target");
        fs::create_dir_all(&target)
            .with_context(|| format!("failed to create {}", target.display()))?;
        let path = target.join(format!("{STAGING_PREFIX}{}.lock", std::process::id()));
        let guard =
            lock::exclusive(&path).with_context(|| format!("failed to lock {}", path.display()))?;
        Ok(Self {
            path,
            guard: Some(guard),
        })
    }
}

impl Drop for RunLock {
    fn drop(&mut self) {
        self.guard.take();
        let _ = fs::remove_file(&self.path);
    }
}

/// Remove staging paths whose owning run no longer holds its lock.
fn cleanup_stale_staging(linked: &Path) -> Result<()> {
    let target = linked.join("target");
    let entries = match fs::read_dir(&target) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(error).with_context(|| format!("failed to read {}", target.display()));
        }
    };
    for entry in entries {
        let entry =
            entry.with_context(|| format!("failed to read an entry in {}", target.display()))?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let Some(rest) = name.strip_prefix(STAGING_PREFIX) else {
            continue;
        };
        if let Some(pid_text) = rest.strip_suffix(".lock") {
            let Ok(pid) = pid_text.parse::<u32>() else {
                continue;
            };
            if pid == std::process::id() {
                continue;
            }
            let lock_path = target.join(format!("{STAGING_PREFIX}{pid}.lock"));
            if !staging_lock_is_live(&lock_path)? {
                let _ = fs::remove_file(entry.path());
            }
        } else {
            let Some((pid_text, _)) = rest.split_once('-') else {
                continue;
            };
            let Ok(pid) = pid_text.parse::<u32>() else {
                continue;
            };
            let lock_path = target.join(format!("{STAGING_PREFIX}{pid}.lock"));
            if !staging_lock_is_live(&lock_path)? {
                remove_temp(&entry.path());
            }
        }
    }
    Ok(())
}

/// Returns whether another live run still holds the per-run lock file.
fn staging_lock_is_live(lock_path: &Path) -> Result<bool> {
    if !path_present(lock_path) {
        return Ok(false);
    }
    match lock::try_shared(lock_path)
        .with_context(|| format!("failed to inspect {}", lock_path.display()))?
    {
        Some(guard) => {
            drop(guard);
            Ok(false)
        }
        None => Ok(true),
    }
}

/// Returns a unique, not-yet-existing temporary path inside `target/`.
fn unique_temp_path(linked: &Path) -> Result<PathBuf> {
    let target = linked.join("target");
    fs::create_dir_all(&target)
        .with_context(|| format!("failed to create {}", target.display()))?;
    loop {
        let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let candidate = target.join(format!("{STAGING_PREFIX}{}-{sequence}", std::process::id()));
        match fs::symlink_metadata(&candidate) {
            Ok(_) => continue,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(candidate),
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("failed to inspect temporary path {}", candidate.display())
                });
            }
        }
    }
}

/// Delete a temporary file, symlink, or directory if it still exists.
fn remove_temp(path: &Path) {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => {
            let _ = fs::remove_dir_all(path);
        }
        Ok(_) => {
            let _ = fs::remove_file(path);
        }
        Err(_) => {}
    }
}

/// Returns whether anything, including a broken symlink, exists at `path`.
fn path_present(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::{Duration, SystemTime};

    use super::*;

    const HOST: &str = "x86_64-test-linux-gnu";

    fn write_file(path: &Path, contents: &[u8]) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, contents).unwrap();
    }

    fn run_copy(
        linked: &Path,
        main: &Path,
        sqlite: impl Fn(&Path, &Path, &str) -> bool,
        native: impl Fn(&Path, &Path) -> bool,
        kobo: impl Fn(&Path, &Path) -> bool,
    ) -> Outcome {
        let verifiers = Verifiers {
            sqlite: &sqlite,
            native: &native,
            kobo: &kobo,
        };
        let context = CopyContext {
            linked,
            main,
            host_triple: HOST,
            host_wrapper_dir: "Linux",
            verifiers,
        };
        copy_from_main(&context).unwrap()
    }

    fn run_simple(linked: &Path, main: &Path) -> Outcome {
        run_copy(linked, main, |_, _, _| false, |_, _| false, |_, _| false)
    }

    fn assert_no_temp(linked: &Path) {
        let target = linked.join("target");
        let Ok(entries) = fs::read_dir(target) else {
            return;
        };
        for entry in entries {
            let name = entry.unwrap().file_name();
            assert!(
                !name.to_string_lossy().starts_with(".copy-from-main"),
                "leftover temporary path: {}",
                name.to_string_lossy()
            );
        }
    }

    #[test]
    fn copies_missing_artifacts() {
        let linked = tempfile::tempdir().unwrap();
        let main = tempfile::tempdir().unwrap();
        write_file(&main.path().join("bin/cadmus"), b"binary");
        write_file(&main.path().join("resources/style.css"), b"body{}");
        write_file(&main.path().join("docs/mermaid.min.js"), b"js");

        let outcome = run_simple(linked.path(), main.path());

        assert!(outcome.failures.is_empty());
        assert_eq!(
            fs::read(linked.path().join("bin/cadmus")).unwrap(),
            b"binary"
        );
        assert_eq!(
            fs::read(linked.path().join("resources/style.css")).unwrap(),
            b"body{}"
        );
        assert_eq!(
            fs::read(linked.path().join("docs/mermaid.min.js")).unwrap(),
            b"js"
        );
        assert!(outcome.copied.contains(&PathBuf::from("bin")));
        assert!(
            outcome
                .copied
                .contains(&PathBuf::from("docs/mermaid.min.js"))
        );
    }

    #[test]
    fn leaves_existing_destinations_untouched() {
        let linked = tempfile::tempdir().unwrap();
        let main = tempfile::tempdir().unwrap();
        write_file(&main.path().join("bin/cadmus"), b"main");
        write_file(&linked.path().join("bin/cadmus"), b"linked");

        let outcome = run_simple(linked.path(), main.path());

        assert!(outcome.failures.is_empty());
        assert!(outcome.copied.is_empty());
        assert_eq!(
            fs::read(linked.path().join("bin/cadmus")).unwrap(),
            b"linked"
        );
        assert_eq!(fs::read(main.path().join("bin/cadmus")).unwrap(), b"main");
    }

    #[test]
    fn checks_destination_before_version_checks() {
        let linked = tempfile::tempdir().unwrap();
        let main = tempfile::tempdir().unwrap();
        let sqlite_calls = Cell::new(0);
        let native_calls = Cell::new(0);
        let kobo_calls = Cell::new(0);
        for rel in [
            format!("target/cadmus-build-deps/{HOST}/sqlite"),
            format!("target/cadmus-build-deps/{}/sqlite", sqlite::KOBO_TARGET),
            format!("target/cadmus-build-deps/{HOST}/libwebp"),
            format!("target/cadmus-build-deps/{HOST}/mupdf"),
            "target/mupdf_wrapper/Linux".to_string(),
            "target/mupdf_wrapper/Kobo".to_string(),
            "libs".to_string(),
        ] {
            fs::create_dir_all(linked.path().join(&rel)).unwrap();
            fs::create_dir_all(main.path().join(&rel)).unwrap();
        }
        for name in LIBRARY_NAMES {
            fs::create_dir_all(linked.path().join(format!(
                "target/cadmus-build-deps/{}/{name}",
                sqlite::KOBO_TARGET
            )))
            .unwrap();
        }

        let outcome = run_copy(
            linked.path(),
            main.path(),
            |_, _, _| {
                sqlite_calls.set(sqlite_calls.get() + 1);
                true
            },
            |_, _| {
                native_calls.set(native_calls.get() + 1);
                true
            },
            |_, _| {
                kobo_calls.set(kobo_calls.get() + 1);
                true
            },
        );

        assert!(outcome.failures.is_empty());
        assert!(outcome.copied.is_empty());
        assert_eq!(sqlite_calls.get(), 0);
        assert_eq!(native_calls.get(), 0);
        assert_eq!(kobo_calls.get(), 0);
    }

    #[test]
    fn preserves_symlinks_permissions_and_mtimes() {
        let linked = tempfile::tempdir().unwrap();
        let main = tempfile::tempdir().unwrap();
        let source_file = main.path().join("bin/data.txt");
        write_file(&source_file, b"data");
        let old_time = SystemTime::now() - Duration::from_secs(3600);
        let open = File::options().write(true).open(&source_file).unwrap();
        open.set_times(FileTimes::new().set_modified(old_time))
            .unwrap();
        fs::set_permissions(&source_file, fs::Permissions::from_mode(0o640)).unwrap();
        let source_meta = fs::metadata(&source_file).unwrap();
        std::os::unix::fs::symlink("data.txt", main.path().join("bin/relative")).unwrap();
        std::os::unix::fs::symlink(&source_file, main.path().join("bin/absolute")).unwrap();
        std::os::unix::fs::symlink("/usr/bin/env", main.path().join("bin/outside")).unwrap();

        let outcome = run_simple(linked.path(), main.path());

        assert!(outcome.failures.is_empty());
        let copied_file = linked.path().join("bin/data.txt");
        let copied_meta = fs::metadata(&copied_file).unwrap();
        let copied_time = copied_meta.modified().unwrap();
        let source_time = source_meta.modified().unwrap();
        let difference = copied_time
            .duration_since(source_time)
            .or_else(|_| source_time.duration_since(copied_time))
            .unwrap();
        assert!(difference < Duration::from_secs(1));
        assert_eq!(
            copied_meta.permissions().mode() & 0o777,
            source_meta.permissions().mode() & 0o777
        );
        assert_eq!(
            fs::read_link(linked.path().join("bin/relative")).unwrap(),
            PathBuf::from("data.txt")
        );
        assert_eq!(
            fs::read_link(linked.path().join("bin/absolute")).unwrap(),
            linked.path().join("bin/data.txt")
        );
        assert_eq!(
            fs::read_link(linked.path().join("bin/outside")).unwrap(),
            PathBuf::from("/usr/bin/env")
        );
    }

    #[test]
    fn excludes_only_top_level_node_modules_cache() {
        let linked = tempfile::tempdir().unwrap();
        let main = tempfile::tempdir().unwrap();
        write_file(
            &main.path().join("website/node_modules/pkg/index.js"),
            b"index",
        );
        write_file(
            &main.path().join("website/node_modules/.cache/entry"),
            b"cache",
        );
        write_file(
            &main.path().join("website/node_modules/pkg/.cache/keep"),
            b"keep",
        );

        let outcome = run_simple(linked.path(), main.path());

        assert!(outcome.failures.is_empty());
        assert!(
            linked
                .path()
                .join("website/node_modules/pkg/index.js")
                .exists()
        );
        assert!(
            linked
                .path()
                .join("website/node_modules/pkg/.cache/keep")
                .exists()
        );
        assert!(!linked.path().join("website/node_modules/.cache").exists());
    }

    #[test]
    fn rewrites_paths_without_touching_prefix_siblings() {
        let linked = tempfile::tempdir().unwrap();
        let main = tempfile::tempdir().unwrap();
        let main_path = main.path().to_str().unwrap();
        let linked_path = linked.path().to_str().unwrap();
        let native_root = main
            .path()
            .join(format!("target/cadmus-build-deps/{HOST}/mupdf"));
        let pc =
            format!("prefix={main_path}\nlibdir={main_path}/lib\nsibling={main_path}-slint/lib\n");
        write_file(&native_root.join("lib/pkgconfig/mupdf.pc"), pc.as_bytes());
        let la = format!("dependency_libs=' -L{main_path}/lib {main_path}\" '\n");
        write_file(&native_root.join("lib/libmupdf.la"), la.as_bytes());
        let cmake = format!("set(MUPDF_DIR \"{main_path}/cmake\")\n");
        write_file(&native_root.join("lib/MupdfConfig.cmake"), cmake.as_bytes());
        let libtool = format!("path={main_path}");
        write_file(&native_root.join("libtool"), libtool.as_bytes());
        let config = format!("prefix=\"{main_path}\"\n");
        write_file(&native_root.join("config.status"), config.as_bytes());
        let unrelated = format!("{main_path}/keep\n");
        write_file(&native_root.join("notes.txt"), unrelated.as_bytes());
        let mut binary = Vec::from(b"\xff\xfe".as_slice());
        binary.extend_from_slice(format!("{main_path}/lib").as_bytes());
        write_file(&native_root.join("lib/binary.pc"), &binary);

        let outcome = run_copy(
            linked.path(),
            main.path(),
            |_, _, _| false,
            |_, _| true,
            |_, _| false,
        );

        assert!(outcome.failures.is_empty());
        let dst = linked
            .path()
            .join(format!("target/cadmus-build-deps/{HOST}/mupdf"));
        assert_eq!(
            fs::read_to_string(dst.join("lib/pkgconfig/mupdf.pc")).unwrap(),
            format!(
                "prefix={linked_path}\nlibdir={linked_path}/lib\nsibling={main_path}-slint/lib\n"
            )
        );
        assert_eq!(
            fs::read_to_string(dst.join("lib/libmupdf.la")).unwrap(),
            format!("dependency_libs=' -L{linked_path}/lib {linked_path}\" '\n")
        );
        assert_eq!(
            fs::read_to_string(dst.join("lib/MupdfConfig.cmake")).unwrap(),
            format!("set(MUPDF_DIR \"{linked_path}/cmake\")\n")
        );
        assert_eq!(
            fs::read_to_string(dst.join("libtool")).unwrap(),
            format!("path={linked_path}")
        );
        assert_eq!(
            fs::read_to_string(dst.join("config.status")).unwrap(),
            format!("prefix=\"{linked_path}\"\n")
        );
        assert_eq!(
            fs::read_to_string(dst.join("notes.txt")).unwrap(),
            unrelated
        );
        assert_eq!(fs::read(dst.join("lib/binary.pc")).unwrap(), binary);
        assert_eq!(
            fs::read_to_string(native_root.join("lib/pkgconfig/mupdf.pc")).unwrap(),
            pc
        );
    }

    #[test]
    fn skips_stale_native_artifacts() {
        let linked = tempfile::tempdir().unwrap();
        let main = tempfile::tempdir().unwrap();
        let host_root = format!("target/cadmus-build-deps/{HOST}");
        let kobo_root = format!("target/cadmus-build-deps/{}", sqlite::KOBO_TARGET);
        write_file(
            &main
                .path()
                .join(format!("{host_root}/sqlite/lib/libsqlite3.a")),
            b"sqlite",
        );
        write_file(
            &main
                .path()
                .join(format!("{kobo_root}/libwebp/lib/libwebp.a")),
            b"webp",
        );
        write_file(
            &main
                .path()
                .join(format!("{host_root}/libwebp/lib/libwebp.a")),
            b"webp",
        );
        write_file(
            &main
                .path()
                .join(format!("{host_root}/mupdf/lib/libmupdf.a")),
            b"mupdf",
        );
        write_file(
            &main
                .path()
                .join("target/mupdf_wrapper/Linux/libmupdf_wrapper.a"),
            b"wrapper",
        );
        write_file(
            &main
                .path()
                .join("target/mupdf_wrapper/Kobo/libmupdf_wrapper.a"),
            b"kobo-wrapper",
        );
        write_file(&main.path().join("libs/libz.so"), b"libz");

        let stale = run_simple(linked.path(), main.path());
        assert!(stale.failures.is_empty());
        assert!(stale.copied.is_empty());
        assert!(!linked.path().join(format!("{host_root}/sqlite")).exists());
        assert!(!linked.path().join(format!("{host_root}/libwebp")).exists());

        let fresh = run_copy(
            linked.path(),
            main.path(),
            |_, _, target| target == HOST,
            |_, _| true,
            |_, _| true,
        );
        assert!(fresh.failures.is_empty());
        assert!(
            linked
                .path()
                .join(format!("{host_root}/sqlite/lib/libsqlite3.a"))
                .exists()
        );
        assert!(
            linked
                .path()
                .join(format!("{host_root}/libwebp/lib/libwebp.a"))
                .exists()
        );
        assert!(
            linked
                .path()
                .join("target/mupdf_wrapper/Linux/libmupdf_wrapper.a")
                .exists()
        );
        assert!(
            linked
                .path()
                .join("target/mupdf_wrapper/Kobo/libmupdf_wrapper.a")
                .exists()
        );
        assert!(linked.path().join("libs/libz.so").exists());
    }

    #[test]
    fn failed_artifact_does_not_stop_others() {
        let linked = tempfile::tempdir().unwrap();
        let main = tempfile::tempdir().unwrap();
        write_file(&main.path().join("bin/cadmus"), b"binary");
        write_file(&main.path().join("website/out/index.html"), b"html");
        write_file(&linked.path().join("website"), b"blocking file");

        let outcome = run_simple(linked.path(), main.path());

        assert!(outcome.copied.contains(&PathBuf::from("bin")));
        assert_eq!(outcome.failures.len(), 1);
        assert_eq!(outcome.failures[0].0, PathBuf::from("website/out"));
        assert_eq!(
            fs::read(linked.path().join("bin/cadmus")).unwrap(),
            b"binary"
        );
        assert_eq!(
            fs::read(linked.path().join("website")).unwrap(),
            b"blocking file"
        );
    }

    #[test]
    fn failure_leaves_no_temporary_path() {
        let linked = tempfile::tempdir().unwrap();
        let main = tempfile::tempdir().unwrap();
        write_file(&main.path().join("website/out/index.html"), b"html");
        write_file(&linked.path().join("website"), b"blocking file");

        let outcome = run_simple(linked.path(), main.path());

        assert_eq!(outcome.failures.len(), 1);
        assert_no_temp(linked.path());
        assert!(!linked.path().join("website/out").exists());
    }

    #[test]
    fn verifier_flipping_during_staging_leaves_nothing_in_place() {
        let linked = tempfile::tempdir().unwrap();
        let main = tempfile::tempdir().unwrap();
        let host_root = format!("target/cadmus-build-deps/{HOST}");
        write_file(
            &main
                .path()
                .join(format!("{host_root}/libwebp/lib/libwebp.a")),
            b"webp",
        );
        write_file(
            &main
                .path()
                .join(format!("{host_root}/mupdf/lib/libmupdf.a")),
            b"mupdf",
        );
        let calls = Cell::new(0);

        let outcome = run_copy(
            linked.path(),
            main.path(),
            |_, _, _| false,
            |_, _| {
                let call = calls.get() + 1;
                calls.set(call);
                call == 1
            },
            |_, _| false,
        );

        assert_eq!(calls.get(), 2);
        assert!(outcome.copied.is_empty());
        assert!(outcome.failures.is_empty());
        assert!(!linked.path().join(format!("{host_root}/libwebp")).exists());
        assert!(!linked.path().join(format!("{host_root}/mupdf")).exists());
        assert_no_temp(linked.path());
    }

    #[test]
    fn stale_staging_removed_and_live_kept() {
        let linked = tempfile::tempdir().unwrap();
        let main = tempfile::tempdir().unwrap();
        let target = linked.path().join("target");
        fs::create_dir_all(&target).unwrap();
        let stale_without_lock = target.join(".copy-from-main-999999-0");
        write_file(&stale_without_lock.join("partial"), b"stale");
        let stale_with_lock = target.join(".copy-from-main-888888-0");
        write_file(&stale_with_lock.join("partial"), b"stale");
        write_file(&target.join(".copy-from-main-888888.lock"), b"");
        let live = target.join(format!(".copy-from-main-{}-777", std::process::id()));
        write_file(&live.join("partial"), b"live");

        let outcome = run_simple(linked.path(), main.path());

        assert!(outcome.failures.is_empty());
        assert!(!stale_without_lock.exists());
        assert!(!stale_with_lock.exists());
        assert!(!target.join(".copy-from-main-888888.lock").exists());
        assert!(live.exists());
        assert!(
            !target
                .join(format!(".copy-from-main-{}.lock", std::process::id()))
                .exists()
        );
    }

    #[test]
    fn docs_skipped_while_main_lock_held() {
        let linked = tempfile::tempdir().unwrap();
        let main = tempfile::tempdir().unwrap();
        write_file(&main.path().join("docs/book/index.html"), b"book");
        write_file(&main.path().join("website/out/index.html"), b"out");
        write_file(
            &main.path().join("website/storybook-static/index.html"),
            b"storybook",
        );
        let main_target = main.path().join("target");
        fs::create_dir_all(&main_target).unwrap();
        let guard = lock::exclusive(&main_target.join(".docs-build.lock")).unwrap();

        let skipped = run_simple(linked.path(), main.path());

        assert!(skipped.failures.is_empty());
        assert!(skipped.copied.is_empty());
        assert!(!linked.path().join("docs/book").exists());
        assert!(!linked.path().join("website/out").exists());
        assert!(!linked.path().join("website/storybook-static").exists());

        drop(guard);
        let copied = run_simple(linked.path(), main.path());
        assert!(copied.failures.is_empty());
        assert!(linked.path().join("docs/book/index.html").exists());
        assert!(linked.path().join("website/out/index.html").exists());
        assert!(
            linked
                .path()
                .join("website/storybook-static/index.html")
                .exists()
        );
    }
}
