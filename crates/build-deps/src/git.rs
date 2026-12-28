//! Repository access, submodule handling and the git-describe version string
//! shared by the build helpers.

pub mod submodules;

use std::path::{Path, PathBuf};

/// Opens the git repository at `path` with isolated options, ignoring the
/// caller's user and system git configuration.
///
/// Returns `None` when `path` is not inside a repository, so tarball builds
/// degrade to their documented fallbacks instead of failing.
pub fn open_repo(path: &Path) -> Option<gix::Repository> {
    gix::open_opts(path, gix::open::Options::isolated()).ok()
}

/// Opens the main checkout when `root` is a linked git worktree.
///
/// Returns `None` for a main checkout, a bare repository, a submodule or a
/// directory outside any repository. The main checkout is only accepted when
/// its git directory is named `.git` and sits next to a `Cargo.toml`, so a
/// linked worktree of an unrelated repository does not borrow history from
/// an unexpected location. The returned repository always has a working tree.
pub fn main_checkout(root: &Path) -> Option<gix::Repository> {
    let repo = open_repo(root)?;
    let workdir = repo.workdir()?;
    let root_canon = std::fs::canonicalize(root).ok()?;
    let workdir_canon = std::fs::canonicalize(workdir).ok()?;
    if root_canon != workdir_canon {
        return None;
    }
    let git_dir = std::fs::canonicalize(repo.git_dir()).ok()?;
    let common_dir = std::fs::canonicalize(repo.common_dir()).ok()?;
    if git_dir == common_dir {
        return None;
    }
    if common_dir.file_name()? != ".git" {
        return None;
    }
    let main = open_repo(common_dir.parent()?)?;
    if !main.workdir()?.join("Cargo.toml").is_file() {
        return None;
    }
    Some(main)
}

/// `vX.Y.Z`, then `-N-ghash` when the commit is ahead of the tag, then
/// `-dirty`.
///
/// `root` is the repository root. A repository that cannot be read, or a
/// `HEAD` without a `[v]X.Y.Z` tag yields `v0.0.0`.
pub fn git_version(root: &Path) -> String {
    let Some(repo) = open_repo(root) else {
        return "v0.0.0".to_string();
    };
    let Ok(head) = repo.head_commit() else {
        return "v0.0.0".to_string();
    };
    let Ok(Some(resolution)) = head
        .describe()
        .names(gix::commit::describe::SelectRef::AllTags)
        .try_resolve()
    else {
        return "v0.0.0".to_string();
    };
    let Some(name) = resolution.outcome.name.as_deref() else {
        return "v0.0.0".to_string();
    };
    let Some((major, minor, patch)) = parse_tag(&String::from_utf8_lossy(name)) else {
        return "v0.0.0".to_string();
    };

    let mut version = format!("v{major}.{minor}.{patch}");
    let depth = resolution.outcome.depth;
    if depth > 0 {
        let short = resolution
            .id
            .shorten()
            .map(|id| id.to_string())
            .unwrap_or_else(|_| resolution.outcome.id.to_string());
        version.push_str(&format!("-{depth}-g{short}"));
    }
    if repo.is_dirty().unwrap_or(false) {
        version.push_str("-dirty");
    }
    version
}

/// Files whose change can alter [`git_version`]: `HEAD`, the ref it names,
/// `packed-refs`, and the `refs/tags` directory, whose mtime changes when a
/// loose tag is created or removed. Cargo reruns a build script on every
/// invocation when a `rerun-if-changed` path is missing, so absent paths are
/// left out.
pub fn version_inputs(root: &Path) -> Vec<PathBuf> {
    let Some(repo) = open_repo(root) else {
        return Vec::new();
    };
    let mut paths = vec![
        repo.git_dir().join("HEAD"),
        repo.common_dir().join("packed-refs"),
        repo.common_dir().join("refs").join("tags"),
    ];
    if let Ok(Some(name)) = repo.head_name() {
        paths.push(repo.common_dir().join(name.to_string()));
    }
    paths.retain(|path| path.exists());
    paths
}

/// Split `vX.Y.Z` or `X.Y.Z` into its three numbers. Extra components are
/// rejected.
fn parse_tag(name: &str) -> Option<(u64, u64, u64)> {
    let rest = name.strip_prefix('v').unwrap_or(name);
    let mut parts = rest.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

#[cfg(test)]
mod tests {
    use super::{git_version, main_checkout, parse_tag, version_inputs};
    use gix::actor::Signature;
    use gix::objs::tree::EntryKind;
    use gix::refs::transaction::PreviousValue;
    use std::path::Path;
    use std::process::Command;

    /// Runs git in `dir` with isolated test configuration and returns trimmed
    /// stdout, panicking on failure.
    fn git(dir: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {args:?} in {} failed: {}",
            dir.display(),
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// Creates a repository with a committed `Cargo.toml`.
    fn repo_with_cargo(dir: &Path) {
        std::fs::create_dir_all(dir).expect("create repo dir");
        git(dir, &["init", "-q"]);
        std::fs::write(dir.join("Cargo.toml"), "[workspace]\n").expect("write Cargo.toml");
        git(dir, &["add", "Cargo.toml"]);
        git(dir, &["commit", "-q", "-m", "initial"]);
    }

    fn signature() -> Signature {
        Signature {
            name: "Test".into(),
            email: "test@example.com".into(),
            time: gix::date::Time::new(0, 0),
        }
    }

    fn commit(
        repo: &gix::Repository,
        message: &str,
        tree: gix::ObjectId,
        parents: impl IntoIterator<Item = gix::ObjectId>,
    ) -> gix::ObjectId {
        let signature = signature();
        let mut time_buf = gix::date::parse::TimeBuf::default();
        let signature_ref = signature.to_ref(&mut time_buf);
        repo.commit_as(signature_ref, signature_ref, "HEAD", message, tree, parents)
            .expect("commit")
            .detach()
    }

    fn commit_file(
        repo: &gix::Repository,
        dir: &Path,
        message: &str,
        content: &[u8],
        parents: impl IntoIterator<Item = gix::ObjectId>,
    ) -> gix::ObjectId {
        std::fs::write(dir.join("tracked.txt"), content).expect("write tracked file");
        let blob = repo.write_blob(content).expect("write blob").detach();
        let mut editor = repo.empty_tree().edit().expect("edit tree");
        editor
            .upsert("tracked.txt", EntryKind::Blob, blob)
            .expect("upsert file");
        let tree = editor.write().expect("write tree").detach();
        let mut index = repo.index_from_tree(&tree).expect("index from tree");
        index
            .write(gix::index::write::Options::default(), Default::default())
            .expect("write index");
        commit(repo, message, tree, parents)
    }

    fn repo_with_commit() -> (tempfile::TempDir, gix::Repository, gix::ObjectId) {
        let dir = tempfile::tempdir().expect("tempdir");
        let repo = gix::init(dir.path()).expect("init repository");
        let head = commit_file(&repo, dir.path(), "initial", b"initial\n", []);
        (dir, repo, head)
    }

    #[test]
    fn parse_tag_accepts_exactly_three_numbers() {
        assert_eq!(parse_tag("v0.12.0"), Some((0, 12, 0)));
        assert_eq!(parse_tag("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(parse_tag("0.12.0"), Some((0, 12, 0)));
        assert_eq!(parse_tag("v0.12"), None);
        assert_eq!(parse_tag("v0.12.0.1"), None);
        assert_eq!(parse_tag("v0.12.0-rc1"), None);
    }

    #[test]
    fn tag_at_head_yields_tag_version() {
        let (dir, repo, head) = repo_with_commit();
        repo.tag_reference("v1.2.3", head, PreviousValue::MustNotExist)
            .expect("tag");
        assert_eq!(git_version(dir.path()), "v1.2.3");
    }

    #[test]
    fn commits_ahead_of_tag_yield_depth_and_short_hash() {
        let (dir, repo, head) = repo_with_commit();
        repo.tag_reference("v1.2.3", head, PreviousValue::MustNotExist)
            .expect("tag");
        let second = commit_file(&repo, dir.path(), "second", b"second\n", [head]);
        let head = commit_file(&repo, dir.path(), "third", b"third\n", [second]);
        let short = repo
            .find_commit(head)
            .expect("find head")
            .id()
            .shorten()
            .expect("shorten")
            .to_string();
        assert_eq!(git_version(dir.path()), format!("v1.2.3-2-g{short}"));
    }

    #[test]
    fn dirty_tracked_file_appends_dirty_suffix() {
        let (dir, repo, head) = repo_with_commit();
        repo.tag_reference("v1.2.3", head, PreviousValue::MustNotExist)
            .expect("tag");
        std::fs::write(dir.path().join("tracked.txt"), b"changed\n").expect("modify tracked file");
        assert_eq!(git_version(dir.path()), "v1.2.3-dirty");
    }

    #[test]
    fn non_semver_tag_yields_zero_version() {
        let (dir, repo, head) = repo_with_commit();
        repo.tag_reference("release-1", head, PreviousValue::MustNotExist)
            .expect("tag");
        assert_eq!(git_version(dir.path()), "v0.0.0");
    }

    #[test]
    fn version_inputs_include_the_loose_tag_directory() {
        let dir = tempfile::tempdir().expect("tempdir");
        gix::init(dir.path()).expect("init repository");
        let tags = dir.path().join(".git").join("refs").join("tags");
        std::fs::create_dir_all(&tags).expect("tags dir");
        assert!(version_inputs(dir.path()).contains(&tags));
    }

    #[test]
    fn missing_repository_yields_zero_version() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(git_version(dir.path()), "v0.0.0");
    }

    #[test]
    fn main_checkout_is_none_for_main_checkout_and_no_repository() {
        let temp = tempfile::tempdir().expect("tempdir");
        let main = temp.path().join("main");
        repo_with_cargo(&main);
        assert!(main_checkout(&main).is_none());

        let outside = temp.path().join("outside");
        std::fs::create_dir_all(&outside).expect("create outside dir");
        assert!(main_checkout(&outside).is_none());
    }

    #[test]
    fn main_checkout_returns_main_for_linked_worktree_but_not_clone() {
        let temp = tempfile::tempdir().expect("tempdir");
        let main = temp.path().join("main");
        repo_with_cargo(&main);
        let linked = temp.path().join("linked");
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                linked.to_str().expect("UTF-8 path"),
                "-b",
                "linked-main-checkout",
            ],
        );
        let expected = std::fs::canonicalize(&main).expect("canonical main");
        let found = main_checkout(&linked).expect("main checkout");
        assert_eq!(found.workdir(), Some(expected.as_path()));
        assert_eq!(found.git_dir(), expected.join(".git"));

        let clone = temp.path().join("clone");
        git(
            temp.path(),
            &[
                "clone",
                "-q",
                main.to_str().expect("UTF-8 path"),
                clone.to_str().expect("UTF-8 path"),
            ],
        );
        assert!(main_checkout(&clone).is_none());
    }
}
