//! Filesystem helpers.

use std::io;
use std::path::{Path, PathBuf};

/// Reads the filesystem statistics of the device that holds `path`.
///
/// `statvfs(2)` has no async equivalent, so it runs on the blocking pool.
pub(crate) async fn filesystem_stats(path: &Path) -> io::Result<nix::sys::statvfs::Statvfs> {
    let path = path.to_owned();
    let stats = crate::runtime::spawn_blocking(move || {
        nix::sys::statvfs::statvfs(&path).map_err(io::Error::from)
    })
    .await
    .map_err(io::Error::other)??;
    Ok(stats)
}

/// Bytes kept free on top of what Cadmus is about to write.
///
/// Nickel and the user keep writing to the internal storage while an update or
/// a dictionary is written.
pub(crate) const SPACE_HEADROOM_BYTES: u64 = 16 * 1024 * 1024;

/// Why [`ensure_free_space`] failed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum FreeSpaceError {
    /// `required` includes [`SPACE_HEADROOM_BYTES`].
    #[error("not enough space at {path}: need {required} bytes, {available} bytes available")]
    Insufficient {
        path: PathBuf,
        required: u64,
        available: u64,
    },
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// Checks that `bytes` plus [`SPACE_HEADROOM_BYTES`] can be written below
/// `path` without root rights. When `path` does not exist yet, its nearest
/// existing parent is checked.
pub(crate) async fn ensure_free_space(path: &Path, bytes: u64) -> Result<(), FreeSpaceError> {
    let mut existing = path;
    while !tokio::fs::try_exists(existing).await? {
        let Some(parent) = existing.parent() else {
            break;
        };
        existing = parent;
    }
    let stats = filesystem_stats(existing).await?;
    let available = stats.blocks_available() as u64 * stats.fragment_size() as u64;
    let required = bytes.saturating_add(SPACE_HEADROOM_BYTES);
    tracing::debug!(path = ?path, available, required, "checking free space");
    if available < required {
        tracing::error!(path = ?path, available, required, "not enough free space");
        return Err(FreeSpaceError::Insufficient {
            path: path.to_owned(),
            required,
            available,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn free_space_is_checked_before_the_folder_exists() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        let missing = dir.path().join("dictionaries/manual");

        ensure_free_space(&missing, 0).await.expect("enough space");
        let error = ensure_free_space(&missing, u64::MAX).await;
        let Err(FreeSpaceError::Insufficient {
            path,
            required,
            available,
        }) = error
        else {
            panic!("expected too little space, got {error:?}");
        };
        assert_eq!(path, missing);
        assert!(required > available);
    }
}
