//! Git submodule discovery, initialisation and update helpers.
//!
//! Submodule names and paths are read from each repository's `.gitmodules`
//! with `git config`, because nested submodules and renamed entries need not
//! match their checkout path. A submodule is considered initialised only when
//! its directory opens as its own repository whose `HEAD` resolves, so an
//! empty directory inside the superproject is not mistaken for a checkout.
//!
//! Linked worktrees borrow git objects from the corresponding module
//! directories of the main checkout. The reference is passed path by path and
//! nested submodules are visited explicitly, because passing `--recursive`
//! together with `--reference` would hand the outer reference to every
//! nested repository.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::cmd;
use crate::git;

/// Root-relative paths of the bundled font repositories.
const FONT_PATHS: [&str; 2] = ["thirdparty/noto-fonts", "thirdparty/google-fonts"];

/// Error reported when a checkout has no submodule description file.
const MISSING_GITMODULES: &str =
    ".gitmodules not found -- is this a git clone? Run: git clone --recursive";

/// Which submodule families an operation acts on.
#[derive(Clone, Copy)]
enum Selection {
    NonFont,
    Font,
    All,
}

impl Selection {
    /// Returns whether the root-relative `path` belongs to this selection.
    fn includes(self, path: &Path) -> bool {
        match self {
            Self::NonFont => !is_font_path(path),
            Self::Font => is_font_path(path),
            Self::All => true,
        }
    }
}

/// One submodule declaration from a `.gitmodules` file.
#[derive(Debug, Clone)]
struct SubmoduleEntry {
    /// Name of the module in the repository's module directory.
    name: String,
    /// Checkout path relative to the declaring repository.
    path: String,
}

/// Traversal state for one repository in the submodule tree.
struct RepoWalk<'env> {
    /// Working tree root of this repository.
    worktree: PathBuf,
    /// Directory in the main checkout that holds module directories for this
    /// repository's submodules. Set only in a linked worktree.
    reference_module_storage: Option<PathBuf>,
    /// Root-relative path prefix of this repository.
    full_prefix: PathBuf,
    /// Extra environment passed to every git command.
    git_env: &'env [(&'env str, &'env str)],
}

impl<'env> RepoWalk<'env> {
    /// Returns the repository state for a linked or main checkout `root`.
    fn root(root: &Path, git_env: &'env [(&'env str, &'env str)]) -> Self {
        Self {
            worktree: root.to_path_buf(),
            reference_module_storage: git::main_checkout(root)
                .map(|main| main.common_dir().join("modules")),
            full_prefix: PathBuf::new(),
            git_env,
        }
    }

    /// Returns the traversal state for the submodule described by `entry`.
    fn child(&self, entry: &SubmoduleEntry) -> Self {
        Self {
            worktree: self.worktree.join(&entry.path),
            reference_module_storage: self
                .reference_module_storage
                .as_ref()
                .map(|storage| storage.join(&entry.name).join("modules")),
            full_prefix: self.full_prefix.join(&entry.path),
            git_env: self.git_env,
        }
    }

    /// Returns the main-checkout module directory candidate for `entry`.
    fn reference_candidate(&self, entry: &SubmoduleEntry) -> Option<PathBuf> {
        self.reference_module_storage
            .as_ref()
            .map(|storage| storage.join(&entry.name))
    }

    /// Returns whether this is the top-level repository of the walk.
    fn is_root(&self) -> bool {
        self.full_prefix.as_os_str().is_empty()
    }

    /// Returns the root-relative path of `entry` in the walk.
    fn full_path(&self, entry: &SubmoduleEntry) -> PathBuf {
        self.full_prefix.join(&entry.path)
    }
}

/// Initialises every missing non-font submodule and updates moved ones.
///
/// Font repositories (`thirdparty/noto-fonts` and
/// `thirdparty/google-fonts`) are left untouched; use
/// [`ensure_font_submodules`] for those. Does nothing and runs no
/// `git submodule` command when all non-font submodules, including nested
/// ones, are already initialised at their pinned commits.
///
/// # Errors
///
/// Returns an error when `.gitmodules` is missing or a `git submodule`
/// invocation fails.
pub fn ensure_submodules(root: &Path) -> Result<()> {
    ensure_selected(root, Selection::NonFont)
}

/// Initialise the git submodules at `paths` under `root` without
/// descending into their nested submodules.
///
/// `paths` are repository-relative submodule paths such as
/// `thirdparty/freetype2`. Runs a single
/// `git submodule update --init --depth 1 -- <paths...>` and fails
/// with a context naming the paths when git exits non-zero.
pub fn ensure_submodule_paths(root: &Path, paths: &[String]) -> Result<()> {
    let mut args: Vec<&str> = vec!["submodule", "update", "--init", "--depth", "1", "--"];
    args.extend(paths.iter().map(String::as_str));
    let paths_display = paths.join(" ");
    cmd::run("git", &args, root, &[])
        .with_context(|| format!("failed to initialize git submodules: {paths_display}"))
}

/// Initialises missing bundled font submodules without moving initialised ones.
///
/// Only `thirdparty/noto-fonts` and `thirdparty/google-fonts` (plus any
/// nested submodules beneath them) are considered. An initialised font
/// submodule checked out at a different commit than its pinned gitlink is
/// reported as an error with a restore command instead of being updated.
///
/// # Errors
///
/// Returns an error when `.gitmodules` is missing, a `git submodule`
/// invocation fails, or an initialised font submodule is not at its pinned
/// commit.
pub fn ensure_font_submodules(root: &Path) -> Result<()> {
    ensure_font_submodules_with_env(root, &[])
}

/// Initialises missing font submodules and validates pins with extra git
/// environment.
fn ensure_font_submodules_with_env(root: &Path, git_env: &[(&str, &str)]) -> Result<()> {
    let walk = RepoWalk::root(root, git_env);
    read_submodules(root, walk.git_env)?;
    let _lock = if has_missing(&walk, Selection::Font)? {
        let lock = crate::lock::exclusive(&lock_path(root))?;
        if has_missing(&walk, Selection::Font)? {
            init_missing_walk(&walk, Selection::Font)?;
        }
        Some(lock)
    } else {
        None
    };
    reject_moved_fonts(&walk)
}

/// Returns an error when an initialised font submodule is off its pinned commit.
fn reject_moved_fonts(walk: &RepoWalk<'_>) -> Result<()> {
    let mut found = Vec::new();
    collect_moved(walk, Selection::Font, &mut found)?;
    if found.is_empty() {
        return Ok(());
    }
    let names = found
        .iter()
        .map(|item| item.full_path.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(" ");
    anyhow::bail!(
        "font submodule(s) checked out at a different commit than the superproject: {names}. \
         Restore them with: git submodule update --init --recursive -- {names}"
    );
}

/// Initialises only the submodules whose checkouts are missing.
///
/// Already initialised submodules are never moved, even when their `HEAD`
/// differs from the gitlink recorded in their parent repository, but their
/// missing nested submodules are initialised. Font repositories are included
/// only when `include_fonts` is `true`.
///
/// # Errors
///
/// Returns an error when `.gitmodules` is missing or a `git submodule`
/// invocation fails.
pub fn init_missing(root: &Path, include_fonts: bool) -> Result<()> {
    let selection = if include_fonts {
        Selection::All
    } else {
        Selection::NonFont
    };
    let initialised = init_missing_selected(root, selection, &[])?;
    if !initialised {
        println!("All git submodules already initialised.");
    }
    Ok(())
}

/// Returns the root-relative paths of initialised non-font submodules whose
/// `HEAD` differs from the gitlink pinned in their parent repository's `HEAD`.
///
/// Submodules without an index are treated as missing rather than moved.
/// Nested submodules are reported with their full path from `root`.
///
/// # Errors
///
/// Returns an error when `.gitmodules` is missing or cannot be read.
pub fn moved(root: &Path) -> Result<Vec<String>> {
    let walk = RepoWalk::root(root, &[]);
    let mut found = Vec::new();
    collect_moved(&walk, Selection::NonFont, &mut found)?;
    Ok(found
        .into_iter()
        .map(|item| item.full_path.to_string_lossy().into_owned())
        .collect())
}

/// Returns whether `path` is one of the bundled font repositories or lies
/// beneath one.
fn is_font_path(path: &Path) -> bool {
    FONT_PATHS
        .iter()
        .any(|font| path.starts_with(Path::new(font)))
}

/// Reads the submodule declarations in `repo_root/.gitmodules`, if present.
fn read_submodules_optional(
    repo_root: &Path,
    git_env: &[(&str, &str)],
) -> Result<Vec<SubmoduleEntry>> {
    if repo_root.join(".gitmodules").is_file() {
        read_submodules(repo_root, git_env)
    } else {
        Ok(Vec::new())
    }
}

/// Reads the submodule declarations in `repo_root/.gitmodules`.
fn read_submodules(repo_root: &Path, git_env: &[(&str, &str)]) -> Result<Vec<SubmoduleEntry>> {
    if !repo_root.join(".gitmodules").is_file() {
        anyhow::bail!(MISSING_GITMODULES);
    }
    let listed = cmd::output(
        "git",
        &["config", "--file", ".gitmodules", "--list"],
        repo_root,
        git_env,
    )
    .with_context(|| format!("failed to read {}", repo_root.join(".gitmodules").display()))?;
    Ok(parse_submodule_entries(&listed))
}

/// Parses `git config --list` output into `.gitmodules` path entries.
fn parse_submodule_entries(listed: &str) -> Vec<SubmoduleEntry> {
    let mut entries = Vec::new();
    for line in listed.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let Some(rest) = key.strip_prefix("submodule.") else {
            continue;
        };
        let Some(name) = rest.strip_suffix(".path") else {
            continue;
        };
        entries.push(SubmoduleEntry {
            name: name.to_owned(),
            path: value.to_owned(),
        });
    }
    entries
}

/// Returns the entries declared for the repository in `walk`.
fn entries_for(walk: &RepoWalk<'_>) -> Result<Vec<SubmoduleEntry>> {
    if walk.is_root() {
        read_submodules(&walk.worktree, walk.git_env)
    } else {
        read_submodules_optional(&walk.worktree, walk.git_env)
    }
}

/// Checkout state of a submodule directory.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SubmoduleState {
    /// The repository has a resolvable `HEAD` and an index.
    Initialised,
    /// The checkout is absent or its repository or `HEAD` is unusable.
    Missing,
    /// A repository with a resolvable `HEAD` was cloned but never checked out.
    MissingNoIndex,
}

/// Returns the repository when `dir` is its own resolvable checkout.
fn initialised_repo(dir: &Path) -> Option<gix::Repository> {
    if !dir.join(".git").exists() {
        return None;
    }
    let dir_canon = std::fs::canonicalize(dir).ok()?;
    let repo = git::open_repo(dir)?;
    let workdir = repo.workdir()?;
    if std::fs::canonicalize(workdir).ok().as_deref() != Some(dir_canon.as_path()) {
        return None;
    }
    repo.head_commit().ok()?;
    Some(repo)
}

/// Returns whether `dir` is an initialised submodule checkout.
///
/// The directory must contain its own `.git` entry, open as that repository
/// with a resolvable `HEAD`, and have an index file. A repository cloned
/// without a checkout has no index and is treated as missing.
fn is_initialised(dir: &Path) -> bool {
    matches!(submodule_state(dir), SubmoduleState::Initialised)
}

/// Returns the checkout state of the submodule directory `dir`.
fn submodule_state(dir: &Path) -> SubmoduleState {
    let Some(repo) = initialised_repo(dir) else {
        return SubmoduleState::Missing;
    };
    if repo.git_dir().join("index").is_file() {
        SubmoduleState::Initialised
    } else {
        SubmoduleState::MissingNoIndex
    }
}

/// Returns the `HEAD` commit id of the checkout in `dir`.
fn head_commit_id(dir: &Path) -> Option<gix::ObjectId> {
    let repo = git::open_repo(dir)?;
    Some(repo.head_commit().ok()?.id().detach())
}

/// Returns the gitlink commit id recorded in `parent`'s `HEAD` at `path`.
fn gitlink_id(parent: &Path, path: &str) -> Option<gix::ObjectId> {
    let repo = git::open_repo(parent)?;
    let spec = format!("HEAD:{path}");
    repo.rev_parse_single(spec.as_str())
        .ok()
        .map(|id| id.detach())
}

/// Returns whether the initialised submodule of `entry` sits at its pinned
/// commit in `walk`'s `HEAD`.
fn is_at_pinned(walk: &RepoWalk<'_>, entry: &SubmoduleEntry) -> bool {
    let dir = walk.worktree.join(&entry.path);
    let Some(head) = head_commit_id(&dir) else {
        return false;
    };
    gitlink_id(&walk.worktree, &entry.path) == Some(head)
}

/// Returns `reference` when it has an `objects` directory and is not shallow.
fn usable_reference(reference: Option<&Path>) -> Option<PathBuf> {
    let reference = reference?;
    if reference.is_dir()
        && reference.join("objects").is_dir()
        && !reference.join("shallow").exists()
    {
        Some(reference.to_path_buf())
    } else {
        None
    }
}

/// Returns whether any selected submodule under `walk` is missing a checkout,
/// including nested submodules.
fn has_missing(walk: &RepoWalk<'_>, selection: Selection) -> Result<bool> {
    for entry in entries_for(walk)? {
        if !selection.includes(&walk.full_path(&entry)) {
            continue;
        }
        let dir = walk.worktree.join(&entry.path);
        if submodule_state(&dir) != SubmoduleState::Initialised {
            return Ok(true);
        }
        let child = walk.child(&entry);
        if child.worktree.join(".gitmodules").is_file() && has_missing(&child, selection)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Returns whether all selected submodules under `walk` are initialised at
/// their pinned commits, including nested submodules.
fn all_ready(walk: &RepoWalk<'_>, selection: Selection) -> Result<bool> {
    for entry in entries_for(walk)? {
        if !selection.includes(&walk.full_path(&entry)) {
            continue;
        }
        let dir = walk.worktree.join(&entry.path);
        if !is_initialised(&dir) || !is_at_pinned(walk, &entry) {
            return Ok(false);
        }
        let child = walk.child(&entry);
        if child.worktree.join(".gitmodules").is_file() && !all_ready(&child, selection)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Returns the advisory lock path serialising submodule initialisation.
fn lock_path(root: &Path) -> PathBuf {
    root.join("target/.submodules.lock")
}

/// Initialises missing selected submodules and updates moved ones.
fn ensure_selected(root: &Path, selection: Selection) -> Result<()> {
    ensure_selected_with_env(root, selection, &[])
}

/// Initialises missing selected submodules and updates moved ones with extra
/// git environment.
fn ensure_selected_with_env(
    root: &Path,
    selection: Selection,
    git_env: &[(&str, &str)],
) -> Result<()> {
    let walk = RepoWalk::root(root, git_env);
    if all_ready(&walk, selection)? {
        return Ok(());
    }
    let _lock = crate::lock::exclusive(&lock_path(root))?;
    if all_ready(&walk, selection)? {
        return Ok(());
    }
    println!("Initializing git submodules...");
    init_missing_walk(&walk, selection)?;
    let mut found = Vec::new();
    collect_moved(&walk, selection, &mut found)?;
    update_moved(&found, walk.git_env)
}

/// Initialises missing submodules for `selection` with extra git environment,
/// returning whether any work was needed.
fn init_missing_selected(
    root: &Path,
    selection: Selection,
    git_env: &[(&str, &str)],
) -> Result<bool> {
    let walk = RepoWalk::root(root, git_env);
    read_submodules(root, walk.git_env)?;
    if !has_missing(&walk, selection)? {
        return Ok(false);
    }
    let _lock = crate::lock::exclusive(&lock_path(root))?;
    if !has_missing(&walk, selection)? {
        return Ok(false);
    }
    init_missing_walk(&walk, selection)
}

/// Dispatches a missing-submodule initialisation walk for `walk`.
fn init_missing_walk(walk: &RepoWalk<'_>, selection: Selection) -> Result<bool> {
    if walk.reference_module_storage.is_some() {
        init_linked(walk, selection)
    } else {
        init_plain(walk, selection)
    }
}

/// Initialises missing selected submodules in a normally cloned checkout.
fn init_plain(walk: &RepoWalk<'_>, selection: Selection) -> Result<bool> {
    let entries: Vec<SubmoduleEntry> = entries_for(walk)?
        .into_iter()
        .filter(|entry| selection.includes(&walk.full_path(entry)))
        .collect();
    if entries.is_empty() {
        return Ok(false);
    }

    let any_initialised = entries.iter().any(|entry| {
        submodule_state(&walk.worktree.join(&entry.path)) == SubmoduleState::Initialised
    });
    let any_no_index = entries.iter().any(|entry| {
        submodule_state(&walk.worktree.join(&entry.path)) == SubmoduleState::MissingNoIndex
    });
    if !any_initialised && !any_no_index {
        let paths: Vec<&str> = entries.iter().map(|entry| entry.path.as_str()).collect();
        update_paths_recursive(&walk.worktree, &paths, walk.git_env)?;
        return Ok(true);
    }

    let mut action = false;
    for entry in entries {
        let dir = walk.worktree.join(&entry.path);
        match submodule_state(&dir) {
            SubmoduleState::Initialised => {}
            SubmoduleState::MissingNoIndex => {
                update_force_path(&walk.worktree, &entry.path, walk.git_env)?;
                action = true;
            }
            SubmoduleState::Missing => {
                update_paths_recursive(&walk.worktree, &[entry.path.as_str()], walk.git_env)?;
                action = true;
            }
        }
        let child = walk.child(&entry);
        if child.worktree.join(".gitmodules").is_file() {
            action |= init_plain(&child, selection)?;
        }
    }
    Ok(action)
}

/// Runs a plain recursive submodule update for `paths` under `worktree`.
fn update_paths_recursive(worktree: &Path, paths: &[&str], git_env: &[(&str, &str)]) -> Result<()> {
    let mut args = vec!["submodule", "update", "--init", "--recursive", "--"];
    args.extend(paths.iter().copied());
    let display = paths.join(" ");
    cmd::run("git", &args, worktree, git_env)
        .with_context(|| format!("failed to initialize git submodules: {display}"))
}

/// Returns whether the checkout in `dir` holds anything besides `.git`.
fn has_worktree_files(dir: &Path) -> Result<bool> {
    for entry in
        std::fs::read_dir(dir).with_context(|| format!("failed to read {}", dir.display()))?
    {
        let entry = entry.with_context(|| format!("failed to read {}", dir.display()))?;
        if entry.file_name() != ".git" {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Repairs a cloned-but-never-checked-out submodule path by forcing checkout.
///
/// # Errors
///
/// Returns an error without touching anything when the checkout holds files:
/// with no index, git cannot tell local work from checked-out content.
fn update_force_path(worktree: &Path, path: &str, git_env: &[(&str, &str)]) -> Result<()> {
    if has_worktree_files(&worktree.join(path))? {
        anyhow::bail!(
            "git submodule {path} has files but no index, so local changes cannot be ruled out. \
             Back up anything you need from it, then run: \
             git -C {} submodule update --init --force -- {path}",
            worktree.display()
        );
    }
    cmd::run(
        "git",
        &["submodule", "update", "--init", "--force", "--", path],
        worktree,
        git_env,
    )
    .with_context(|| format!("failed to repair git submodule: {path}"))
}

/// Initialises missing selected submodules in a linked worktree, borrowing
/// git objects from the main checkout where possible.
fn init_linked(walk: &RepoWalk<'_>, selection: Selection) -> Result<bool> {
    let mut action = false;
    for entry in entries_for(walk)? {
        if !selection.includes(&walk.full_path(&entry)) {
            continue;
        }
        let dir = walk.worktree.join(&entry.path);
        match submodule_state(&dir) {
            SubmoduleState::Initialised => {}
            SubmoduleState::MissingNoIndex => {
                update_force_path(&walk.worktree, &entry.path, walk.git_env)?;
                action = true;
            }
            SubmoduleState::Missing => {
                let candidate = walk.reference_candidate(&entry);
                let reference = usable_reference(candidate.as_deref());
                update_linked_path(
                    &walk.worktree,
                    &entry.path,
                    reference.as_deref(),
                    walk.git_env,
                )?;
                action = true;
            }
        }
        let child = walk.child(&entry);
        if child.worktree.join(".gitmodules").is_file() {
            action |= init_linked(&child, selection)?;
        }
    }
    Ok(action)
}

/// Initialises one submodule path in a linked worktree, trying a reference
/// first and retrying once without it.
fn update_linked_path(
    worktree: &Path,
    path: &str,
    reference: Option<&Path>,
    git_env: &[(&str, &str)],
) -> Result<()> {
    if let Some(reference) = reference {
        let reference_display = reference.to_string_lossy();
        let args = [
            "submodule",
            "update",
            "--init",
            "--reference",
            reference_display.as_ref(),
            "--",
            path,
        ];
        if cmd::run("git", &args, worktree, git_env).is_ok() {
            return Ok(());
        }
    }
    cmd::run(
        "git",
        &["submodule", "update", "--init", "--", path],
        worktree,
        git_env,
    )
    .with_context(|| format!("failed to initialize git submodule: {path}"))
}

/// One submodule whose checkout differs from its parent's pinned gitlink.
struct MovedSubmodule {
    /// Working tree of the repository that owns the submodule.
    worktree: PathBuf,
    /// Path relative to `worktree`.
    path: String,
    /// Full root-relative path.
    full_path: PathBuf,
}

/// Collects initialised selected submodules whose `HEAD` differs from the
/// gitlink pinned in their parent repository.
///
/// The nested submodules of a moved one are left out: updating the parent
/// recursively covers them, and may remove their paths altogether.
fn collect_moved(
    walk: &RepoWalk<'_>,
    selection: Selection,
    found: &mut Vec<MovedSubmodule>,
) -> Result<()> {
    for entry in entries_for(walk)? {
        if !selection.includes(&walk.full_path(&entry)) {
            continue;
        }
        let dir = walk.worktree.join(&entry.path);
        if !is_initialised(&dir) {
            continue;
        }
        if !is_at_pinned(walk, &entry) {
            found.push(MovedSubmodule {
                worktree: walk.worktree.clone(),
                path: entry.path.clone(),
                full_path: walk.full_path(&entry),
            });
            continue;
        }
        let child = walk.child(&entry);
        if child.worktree.join(".gitmodules").is_file() {
            collect_moved(&child, selection, found)?;
        }
    }
    Ok(())
}

/// Updates moved submodules in their owning repositories.
fn update_moved(found: &[MovedSubmodule], git_env: &[(&str, &str)]) -> Result<()> {
    let mut groups: Vec<(PathBuf, Vec<String>)> = Vec::new();
    for item in found {
        if let Some((_, paths)) = groups
            .iter_mut()
            .find(|(worktree, _)| *worktree == item.worktree)
        {
            paths.push(item.path.clone());
        } else {
            groups.push((item.worktree.clone(), vec![item.path.clone()]));
        }
    }

    for (worktree, paths) in groups {
        let mut args = vec!["submodule", "update", "--init", "--recursive", "--"];
        args.extend(paths.iter().map(String::as_str));
        let display = paths.join(" ");
        cmd::run("git", &args, &worktree, git_env)
            .with_context(|| format!("failed to update git submodules: {display}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        Selection, ensure_font_submodules, ensure_font_submodules_with_env,
        ensure_selected_with_env, init_missing_selected, moved,
    };
    use std::path::Path;
    use std::process::Command;

    /// Git environment allowing local file transport for test repositories.
    const GIT_ENV: &[(&str, &str)] = &[
        ("GIT_CONFIG_COUNT", "1"),
        ("GIT_CONFIG_KEY_0", "protocol.file.allow"),
        ("GIT_CONFIG_VALUE_0", "always"),
    ];

    /// Builds a git command for test repositories with local file transport
    /// allowed and isolated configuration, without touching this process's
    /// environment.
    fn git_command(dir: &Path, args: &[&str]) -> Command {
        let mut command = Command::new("git");
        command
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "protocol.file.allow")
            .env("GIT_CONFIG_VALUE_0", "always")
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com");
        command
    }

    /// Runs git in `dir` and returns trimmed stdout, panicking on failure.
    fn git(dir: &Path, args: &[&str]) -> String {
        let output = git_command(dir, args).output().expect("run git");
        assert!(
            output.status.success(),
            "git {args:?} in {} failed: {}",
            dir.display(),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// Creates a repository with one commit and allows local submodule
    /// transport in its own configuration.
    fn init_repo(dir: &Path) -> String {
        std::fs::create_dir_all(dir).expect("create repo dir");
        git(dir, &["init", "-q"]);
        std::fs::write(dir.join("file.txt"), "initial\n").expect("write file");
        git(dir, &["add", "file.txt"]);
        git(dir, &["commit", "-q", "-m", "initial"]);
        git(dir, &["config", "protocol.file.allow", "always"]);
        git(dir, &["rev-parse", "HEAD"])
    }

    /// Adds `source` as a submodule at `path` under its own module name.
    fn add_submodule(superproject: &Path, source: &Path, name: &str, path: &str) {
        let source = source.to_str().expect("source path is UTF-8");
        git(
            superproject,
            &["submodule", "add", "-q", "--name", name, source, path],
        );
    }

    /// Commits all pending changes in `dir`.
    fn commit_all(dir: &Path, message: &str) {
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", message]);
    }

    /// Adds a `Cargo.toml` so `main_checkout` recognises the repository as a
    /// Cadmus workspace candidate.
    fn add_cargo_toml(dir: &Path) {
        std::fs::write(dir.join("Cargo.toml"), "[workspace]\n").expect("write Cargo.toml");
        commit_all(dir, "add Cargo.toml");
    }

    /// Returns the index file path of the repository checked out at `dir`.
    fn submodule_index(dir: &Path) -> std::path::PathBuf {
        crate::git::open_repo(dir)
            .expect("open submodule")
            .git_dir()
            .join("index")
    }

    #[test]
    fn init_missing_leaves_a_moved_submodule_alone() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source = temp.path().join("source");
        let pinned = init_repo(&source);
        let main = temp.path().join("main");
        init_repo(&main);
        add_submodule(&main, &source, "thirdparty/gadget", "thirdparty/gadget");
        commit_all(&main, "add submodule");

        let gadget = main.join("thirdparty/gadget");
        assert_eq!(git(&gadget, &["rev-parse", "HEAD"]), pinned);
        std::fs::write(gadget.join("file.txt"), "moved\n").expect("modify submodule");
        commit_all(&gadget, "move submodule");
        let moved_head = git(&gadget, &["rev-parse", "HEAD"]);
        assert_ne!(moved_head, pinned);

        let initialised = init_missing_selected(&main, Selection::NonFont, GIT_ENV)
            .expect("initialise missing submodules");
        assert!(!initialised);
        assert_eq!(git(&gadget, &["rev-parse", "HEAD"]), moved_head);
        assert_eq!(
            moved(&main).expect("moved submodules"),
            vec!["thirdparty/gadget".to_owned()]
        );
    }

    /// Leaves the submodule at `dir` as an interrupted clone does: with a
    /// `HEAD` but no index or files. Returns the index path.
    fn drop_checkout(dir: &Path) -> std::path::PathBuf {
        git(dir, &["rm", "-r", "-q", "-f", "."]);
        let index = submodule_index(dir);
        std::fs::remove_file(&index).expect("remove index");
        index
    }

    #[test]
    fn no_index_submodule_with_files_is_not_overwritten() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source = temp.path().join("source");
        init_repo(&source);
        let main = temp.path().join("main");
        init_repo(&main);
        add_submodule(&main, &source, "thirdparty/gadget", "thirdparty/gadget");
        commit_all(&main, "add submodule");

        let gadget = main.join("thirdparty/gadget");
        std::fs::remove_file(submodule_index(&gadget)).expect("remove index");
        std::fs::write(gadget.join("file.txt"), "local work\n").expect("edit file");

        let error = init_missing_selected(&main, Selection::NonFont, GIT_ENV)
            .expect_err("refuse to overwrite files");
        assert!(error.to_string().contains("thirdparty/gadget"));
        assert_eq!(
            std::fs::read_to_string(gadget.join("file.txt")).expect("read file"),
            "local work\n"
        );
    }

    #[test]
    fn no_index_submodule_at_pin_is_repaired() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source = temp.path().join("source");
        let pinned = init_repo(&source);
        let main = temp.path().join("main");
        init_repo(&main);
        add_submodule(&main, &source, "thirdparty/gadget", "thirdparty/gadget");
        commit_all(&main, "add submodule");

        let gadget = main.join("thirdparty/gadget");
        let index = drop_checkout(&gadget);
        assert!(moved(&main).expect("moved submodules").is_empty());

        let repaired = init_missing_selected(&main, Selection::NonFont, GIT_ENV)
            .expect("repair no-index submodule");
        assert!(repaired);
        assert!(index.is_file());
        assert_eq!(git(&gadget, &["rev-parse", "HEAD"]), pinned);
    }

    #[test]
    fn no_index_submodule_on_other_commit_is_repaired() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source = temp.path().join("source");
        let pinned = init_repo(&source);
        let main = temp.path().join("main");
        init_repo(&main);
        add_submodule(&main, &source, "thirdparty/gadget", "thirdparty/gadget");
        commit_all(&main, "add submodule");

        let gadget = main.join("thirdparty/gadget");
        std::fs::write(gadget.join("file.txt"), "other\n").expect("modify submodule");
        commit_all(&gadget, "other commit");
        assert_ne!(git(&gadget, &["rev-parse", "HEAD"]), pinned);
        let index = drop_checkout(&gadget);
        assert!(moved(&main).expect("moved submodules").is_empty());

        let repaired = init_missing_selected(&main, Selection::NonFont, GIT_ENV)
            .expect("repair no-index submodule");
        assert!(repaired);
        assert!(index.is_file());
        assert_eq!(git(&gadget, &["rev-parse", "HEAD"]), pinned);
    }

    #[test]
    fn linked_worktree_submodule_borrows_main_objects() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source = temp.path().join("source");
        init_repo(&source);
        let main = temp.path().join("main");
        init_repo(&main);
        add_cargo_toml(&main);
        add_submodule(&main, &source, "gadget-module", "thirdparty/gadget");
        commit_all(&main, "add submodule");

        let linked = temp.path().join("linked");
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                linked.to_str().expect("UTF-8 path"),
                "-b",
                "linked-test",
            ],
        );

        ensure_selected_with_env(&linked, Selection::NonFont, GIT_ENV)
            .expect("initialise linked submodules");

        let linked_submodule = linked.join("thirdparty/gadget");
        let linked_git_dir = crate::git::open_repo(&linked_submodule)
            .expect("open linked submodule")
            .git_dir()
            .to_path_buf();
        let alternates = linked_git_dir.join("objects/info/alternates");
        let alternates_contents = std::fs::read_to_string(&alternates).expect("read alternates");
        let main_objects = std::fs::canonicalize(main.join(".git/modules/gadget-module"))
            .expect("canonical main module")
            .join("objects");
        assert_eq!(alternates_contents.trim(), main_objects.to_string_lossy());
    }

    #[test]
    fn linked_worktree_nested_submodule_borrows_main_objects() {
        let temp = tempfile::tempdir().expect("tempdir");
        let inner_source = temp.path().join("inner-source");
        init_repo(&inner_source);
        let outer_source = temp.path().join("outer-source");
        init_repo(&outer_source);
        add_submodule(&outer_source, &inner_source, "inner-module", "deps/inner");
        commit_all(&outer_source, "add nested submodule");

        let main = temp.path().join("main");
        init_repo(&main);
        add_cargo_toml(&main);
        add_submodule(&main, &outer_source, "outer-module", "thirdparty/outer");
        commit_all(&main, "add outer submodule");
        git(
            &main,
            &[
                "submodule",
                "update",
                "--init",
                "--recursive",
                "--",
                "thirdparty/outer",
            ],
        );

        let linked = temp.path().join("linked");
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                linked.to_str().expect("UTF-8 path"),
                "-b",
                "linked-nested",
            ],
        );

        ensure_selected_with_env(&linked, Selection::NonFont, GIT_ENV)
            .expect("initialise linked nested submodules");

        let linked_inner = linked.join("thirdparty/outer/deps/inner");
        let linked_inner_git_dir = crate::git::open_repo(&linked_inner)
            .expect("open linked nested submodule")
            .git_dir()
            .to_path_buf();
        let alternates = linked_inner_git_dir.join("objects/info/alternates");
        let alternates_contents = std::fs::read_to_string(&alternates).expect("read alternates");
        let main_objects =
            std::fs::canonicalize(main.join(".git/modules/outer-module/modules/inner-module"))
                .expect("canonical main nested module")
                .join("objects");
        assert_eq!(alternates_contents.trim(), main_objects.to_string_lossy());

        let inner_head = git(&linked_inner, &["rev-parse", "HEAD"]);
        let inner_index = drop_checkout(&linked_inner);
        assert!(moved(&linked).expect("moved submodules").is_empty());
        let repaired = init_missing_selected(&linked, Selection::NonFont, GIT_ENV)
            .expect("repair nested no-index submodule");
        assert!(repaired);
        assert!(inner_index.is_file());
        assert_eq!(git(&linked_inner, &["rev-parse", "HEAD"]), inner_head);
    }

    #[test]
    fn moved_parent_whose_pin_drops_a_moved_child_is_updated() {
        let temp = tempfile::tempdir().expect("tempdir");
        let inner_source = temp.path().join("inner-source");
        init_repo(&inner_source);
        let outer_source = temp.path().join("outer-source");
        let pinned = init_repo(&outer_source);
        let main = temp.path().join("main");
        init_repo(&main);
        add_submodule(&main, &outer_source, "outer", "thirdparty/outer");
        commit_all(&main, "add submodule");

        let outer = main.join("thirdparty/outer");
        add_submodule(&outer, &inner_source, "inner", "deps/inner");
        commit_all(&outer, "add nested submodule");
        let inner = outer.join("deps/inner");
        std::fs::write(inner.join("file.txt"), "moved\n").expect("modify nested submodule");
        commit_all(&inner, "move nested submodule");

        ensure_selected_with_env(&main, Selection::NonFont, GIT_ENV)
            .expect("update moved submodules");
        assert_eq!(git(&outer, &["rev-parse", "HEAD"]), pinned);
    }

    #[test]
    fn shallow_main_module_falls_back_to_no_reference() {
        let temp = tempfile::tempdir().expect("tempdir");
        let source = temp.path().join("source");
        init_repo(&source);
        let main = temp.path().join("main");
        init_repo(&main);
        add_cargo_toml(&main);
        add_submodule(&main, &source, "thirdparty/gadget", "thirdparty/gadget");
        commit_all(&main, "add submodule");

        let main_module = main.join(".git/modules/thirdparty/gadget");
        std::fs::write(main_module.join("shallow"), "").expect("write shallow marker");
        let linked = temp.path().join("linked");
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                linked.to_str().expect("UTF-8 path"),
                "-b",
                "linked-shallow",
            ],
        );

        ensure_selected_with_env(&linked, Selection::NonFont, GIT_ENV)
            .expect("initialise linked submodules");

        let linked_submodule = linked.join("thirdparty/gadget");
        let linked_git_dir = crate::git::open_repo(&linked_submodule)
            .expect("open linked submodule")
            .git_dir()
            .to_path_buf();
        assert!(!linked_git_dir.join("objects/info/alternates").exists());
        assert_eq!(
            git(&linked_submodule, &["rev-parse", "HEAD"]),
            git(&source, &["rev-parse", "HEAD"])
        );
    }

    #[test]
    fn ensure_submodules_skips_fonts_and_font_helper_initialises_only_fonts() {
        let temp = tempfile::tempdir().expect("tempdir");
        let zlib_source = temp.path().join("zlib-source");
        init_repo(&zlib_source);
        let noto_source = temp.path().join("noto-source");
        init_repo(&noto_source);
        let main = temp.path().join("main");
        init_repo(&main);
        add_submodule(&main, &zlib_source, "thirdparty/zlib", "thirdparty/zlib");
        add_submodule(
            &main,
            &noto_source,
            "thirdparty/noto-fonts",
            "thirdparty/noto-fonts",
        );
        commit_all(&main, "add submodules");

        let clone = temp.path().join("clone");
        git(
            temp.path(),
            &[
                "clone",
                "-q",
                "--no-recurse-submodules",
                main.to_str().expect("UTF-8 path"),
                clone.to_str().expect("UTF-8 path"),
            ],
        );
        git(&clone, &["config", "protocol.file.allow", "always"]);

        ensure_selected_with_env(&clone, Selection::NonFont, GIT_ENV)
            .expect("initialise non-font submodules");
        assert!(clone.join("thirdparty/zlib/.git").exists());
        assert!(!clone.join("thirdparty/noto-fonts/.git").exists());

        let zlib_head = git(&clone.join("thirdparty/zlib"), &["rev-parse", "HEAD"]);
        ensure_font_submodules_with_env(&clone, GIT_ENV).expect("initialise font submodules");
        assert!(clone.join("thirdparty/noto-fonts/.git").exists());
        assert_eq!(
            git(&clone.join("thirdparty/zlib"), &["rev-parse", "HEAD"]),
            zlib_head
        );

        let noto = clone.join("thirdparty/noto-fonts");
        std::fs::write(noto.join("file.txt"), "moved\n").expect("modify font submodule");
        commit_all(&noto, "move font");
        let noto_head = git(&noto, &["rev-parse", "HEAD"]);
        let err = ensure_font_submodules(&clone).expect_err("moved font must be rejected");
        let message = err.to_string();
        assert!(message.contains("thirdparty/noto-fonts"));
        assert!(
            message.contains("git submodule update --init --recursive -- thirdparty/noto-fonts")
        );
        assert_eq!(git(&noto, &["rev-parse", "HEAD"]), noto_head);
    }
}
