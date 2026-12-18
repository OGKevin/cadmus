//! Reads or creates the device encryption key file.
//!
//! The key file holds the 32-byte device encryption key. Its location is chosen
//! by the device; this module only receives the path. New keys are written with
//! private modes: the parent directory is created with mode 0700 and the key
//! file with mode 0600. Creation is atomic: the key is written to a temporary
//! file in the destination directory, synced, and renamed into place. An
//! existing file with the wrong length is logged and replaced with a new key.

use std::{fs::Permissions, io, os::unix::fs::PermissionsExt, path::Path};

use secrecy::{SecretBox, zeroize::Zeroizing};
use tokio::{
    fs::{DirBuilder, File, OpenOptions, set_permissions},
    io::AsyncWriteExt,
};

use super::KEY_LEN;

const KEY_FILE_MODE: u32 = 0o600;
const KEY_DIR_MODE: u32 = 0o700;

/// What [`load_existing`] found at the key path.
enum Existing {
    /// A valid key.
    Key(SecretBox<[u8; KEY_LEN]>),
    /// No key file.
    Missing,
    /// A key file with the wrong length, to be replaced.
    WrongLength,
}

/// How a new key is put at the key path.
#[derive(Clone, Copy)]
enum Publish {
    /// Only if no key exists; a key published first by another process wins.
    Exclusive,
    /// Over a damaged key file.
    Replace,
}

/// Loads the key from `path`, creating a new one when it is missing.
///
/// An existing file with the wrong length is replaced after a warning, so the
/// device recovers by generating a fresh key.
pub(super) async fn load_or_create(path: &Path) -> io::Result<SecretBox<[u8; KEY_LEN]>> {
    match load_existing(path).await? {
        Existing::Key(key) => Ok(key),
        Existing::Missing => create_key(path, Publish::Exclusive).await,
        Existing::WrongLength => create_key(path, Publish::Replace).await,
    }
}

/// Reads the key file at `path` and reports whether it holds a valid key.
async fn load_existing(path: &Path) -> io::Result<Existing> {
    let bytes = match tokio::fs::read(path).await {
        Ok(bytes) => Zeroizing::new(bytes),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Existing::Missing),
        Err(error) => return Err(error),
    };
    if bytes.len() != KEY_LEN {
        tracing::warn!(
            path = %path.display(),
            len = bytes.len(),
            "device key has wrong length; replacing"
        );
        return Ok(Existing::WrongLength);
    }
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    key.copy_from_slice(&bytes);
    Ok(Existing::Key(SecretBox::new(Box::new(*key))))
}

/// Generates a fresh random key and publishes it at `path`.
///
/// With [`Publish::Exclusive`], a key that another process published first is
/// loaded and returned instead, so every process uses the key in the file.
async fn create_key(path: &Path, publish: Publish) -> io::Result<SecretBox<[u8; KEY_LEN]>> {
    let parent = path.parent().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "device key path has no parent directory",
        )
    })?;
    ensure_directory(parent).await?;
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    getrandom::fill(&mut key[..]).map_err(io::Error::other)?;
    match write_key_file(path, parent, &key[..], publish).await {
        Ok(()) => Ok(SecretBox::new(Box::new(*key))),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => load_published(path).await,
        Err(error) => Err(error),
    }
}

/// Loads the key another process published while this one was creating its own.
async fn load_published(path: &Path) -> io::Result<SecretBox<[u8; KEY_LEN]>> {
    match load_existing(path).await? {
        Existing::Key(key) => Ok(key),
        Existing::Missing | Existing::WrongLength => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "device key published by another process is not usable",
        )),
    }
}

/// Ensures `dir` exists with private directory permissions.
///
/// Creates missing parents recursively, then applies mode 0700 so a
/// pre-existing directory with broader permissions is also tightened.
async fn ensure_directory(dir: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    builder.mode(KEY_DIR_MODE);
    builder.create(dir).await?;
    set_permissions(dir, Permissions::from_mode(KEY_DIR_MODE)).await
}

/// Atomically writes `key` to `path` using a uniquely named temporary file in
/// `dir`.
///
/// The temporary file is created exclusively with mode 0600, written and
/// synced, then published: hard-linked to `path` for [`Publish::Exclusive`],
/// which fails with `AlreadyExists` if a key is already there, or renamed over
/// `path` for [`Publish::Replace`]. Readers never observe a partially written
/// key. The temporary file is always removed, and the directory is synced
/// best-effort to persist the change.
async fn write_key_file(path: &Path, dir: &Path, key: &[u8], publish: Publish) -> io::Result<()> {
    let temp_path = dir.join(temp_file_name()?);
    let result = write_and_publish(path, &temp_path, key, publish).await;
    if result.is_err() || matches!(publish, Publish::Exclusive) {
        let _ = tokio::fs::remove_file(&temp_path).await;
    }
    if result.is_ok() {
        sync_directory(dir).await;
    }
    result
}

/// Writes `key` to `temp_path`, syncs it, and publishes it at `path`.
async fn write_and_publish(
    path: &Path,
    temp_path: &Path,
    key: &[u8],
    publish: Publish,
) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(KEY_FILE_MODE)
        .open(temp_path)
        .await?;
    file.write_all(key).await?;
    file.set_permissions(Permissions::from_mode(KEY_FILE_MODE))
        .await?;
    file.sync_all().await?;
    drop(file);
    match publish {
        Publish::Exclusive => tokio::fs::hard_link(temp_path, path).await,
        Publish::Replace => tokio::fs::rename(temp_path, path).await,
    }
}

/// Returns a temporary file name that no other process uses.
fn temp_file_name() -> io::Result<String> {
    let mut suffix = [0u8; 8];
    getrandom::fill(&mut suffix).map_err(io::Error::other)?;
    Ok(format!(
        ".device.key.{:016x}.tmp",
        u64::from_ne_bytes(suffix)
    ))
}

/// Flushes the directory entry change, ignoring filesystems that reject it.
async fn sync_directory(dir: &Path) {
    if let Ok(file) = File::open(dir).await {
        let _ = file.sync_all().await;
    }
}

#[cfg(test)]
mod tests {
    use secrecy::ExposeSecret;

    use super::*;

    #[tokio::test]
    async fn exclusive_publish_keeps_a_key_written_first() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("cadmus").join("device.key");
        let first = load_or_create(&path).await.unwrap();

        let second = create_key(&path, Publish::Exclusive).await.unwrap();

        assert_eq!(second.expose_secret(), first.expose_secret());
        assert_eq!(
            &tokio::fs::read(&path).await.unwrap()[..],
            &first.expose_secret()[..]
        );
        let leftovers = std::fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(leftovers, 1, "temporary key files must be removed");
    }
}
