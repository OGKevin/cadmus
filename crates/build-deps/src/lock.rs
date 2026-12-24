//! Advisory file locks shared by build orchestration.
//!
//! Cargo build scripts and `cadmuscli` can build the same target
//! directories concurrently. Locks live under `target/` so cooperating
//! processes serialise cache-miss builds instead of deleting each
//! other's partially built trees.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

use anyhow::{Context, Result};

/// Holds an advisory lock file handle and releases the lock on drop.
#[derive(Debug)]
pub struct FileLock {
    file: File,
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

/// Acquires an exclusive lock at `path`, creating parents and the lock
/// file when needed.
///
/// Prints a waiting notice only when another holder already owns the
/// lock, then blocks until the lock becomes available.
///
/// # Errors
///
/// Returns an error if the lock file cannot be opened or locked.
pub fn exclusive(path: &Path) -> Result<FileLock> {
    let file = open_lock_file(path)?;

    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            println!("Waiting for {}...", path.display());
            file.lock()
                .with_context(|| format!("failed to acquire lock {}", path.display()))?;
        }
        Err(TryLockError::Error(err)) => {
            return Err(err).with_context(|| format!("failed to try locking {}", path.display()));
        }
    }

    Ok(FileLock { file })
}

/// Tries to acquire a shared lock at `path`, creating parents and the lock
/// file when needed.
///
/// The file has to exist to be locked: treating a missing one as free would
/// let a writer create and take the lock while the caller is still reading.
///
/// Returns `Ok(None)` when an exclusive lock is held elsewhere.
///
/// # Errors
///
/// Returns an error if the lock file cannot be opened or locked.
pub fn try_shared(path: &Path) -> Result<Option<FileLock>> {
    let file = open_lock_file(path)?;

    match file.try_lock_shared() {
        Ok(()) => Ok(Some(FileLock { file })),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(err)) => {
            Err(err).with_context(|| format!("failed to try locking {}", path.display()))
        }
    }
}

/// Opens the lock file at `path`, creating it and its parents when absent.
fn open_lock_file(path: &Path) -> Result<File> {
    create_parent_dirs(path)?;
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .with_context(|| format!("failed to open lock file {}", path.display()))
}

/// Creates the parent directories of `path` when it has a non-empty
/// parent component.
fn create_parent_dirs(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create {}", parent.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn exclusive_blocks_second_holder_until_dropped() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("locks/.lock");
        let first = exclusive(&path).unwrap();
        let (tx, rx) = mpsc::channel();
        let thread_path = path.clone();
        let handle = std::thread::spawn(move || {
            let second = exclusive(&thread_path).unwrap();
            tx.send(()).unwrap();
            drop(second);
        });

        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err());
        drop(first);
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        handle.join().unwrap();
    }

    #[test]
    fn try_shared_returns_none_while_exclusive_held() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(".lock");
        let _exclusive = exclusive(&path).unwrap();
        assert!(try_shared(&path).unwrap().is_none());
    }

    #[test]
    fn try_shared_on_missing_file_blocks_a_later_writer() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("missing/.lock");
        let shared = try_shared(&path).unwrap().unwrap();

        let writer = File::open(&path).unwrap();
        assert!(matches!(writer.try_lock(), Err(TryLockError::WouldBlock)));
        drop(shared);
        writer.try_lock().unwrap();
    }

    #[test]
    fn try_shared_allows_multiple_readers() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join(".lock");
        let _exclusive = exclusive(&path).unwrap();
        drop(_exclusive);

        let first = try_shared(&path).unwrap().unwrap();
        let second = try_shared(&path).unwrap();
        assert!(second.is_some());
        drop((first, second));
    }
}
