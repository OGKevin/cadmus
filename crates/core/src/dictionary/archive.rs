//! Dictionary archive inspection and streaming unpack.
//!
//! A downloaded archive is held in memory when it fits, and in a temporary file
//! otherwise ([`download_buffer`]). Its contents always go to disk as they are
//! decoded: dictionaries are read from disk, so collecting up to
//! [`MAX_UNPACKED_BYTES`] in memory first would cost memory and save no writes.
//!
//! Only the file name of an entry is used, never its path.

use std::collections::HashSet;
use std::path::{Component, Path};

use async_zip::base::read1::seek::ZipArchiveReader;
use async_zip::error::ZipError;
use async_zip::spec::constructs::CDR;
use futures_lite::io::{AsyncBufRead, AsyncSeek, Cursor};
use tokio::io::AsyncReadExt;
use tokio::io::AsyncWriteExt;
use tokio_util::compat::{FuturesAsyncReadCompatExt, TokioAsyncReadCompatExt};

use super::errors::DictionaryError;
use crate::memory::{BufferPath, choose_buffer_path};
use cadmus_http::CancelFlag;

fn is_cancelled(cancel: Option<&CancelFlag>) -> bool {
    cancel.is_some_and(CancelFlag::is_cancelled)
}

/// Largest total unpacked size accepted from one archive: the largest file that
/// FAT32 can hold, because dictionaries live on the Kobo's FAT32 partition.
const MAX_UNPACKED_BYTES: u64 = u32::MAX as u64;

const COPY_CHUNK_SIZE: usize = 64 * 1024;

/// Decides where an archive is read from before unpacking.
pub(crate) fn download_buffer(size: u64) -> BufferPath {
    choose_buffer_path(size.saturating_mul(2))
}

/// Reads the exact sum of bytes that unpacking a ZIP will write.
pub(crate) async fn zip_unpacked_size_bytes(
    bytes: &[u8],
    file_stem: &str,
) -> Result<u64, DictionaryError> {
    let reader = ZipArchiveReader::open(Cursor::new(bytes))
        .await
        .map_err(zip_open_error)?;
    zip_unpacked_size(reader.cdrs(), file_stem)
}

/// Reads the exact sum of bytes that unpacking a ZIP file will write.
pub(crate) async fn zip_unpacked_size_file(
    path: &Path,
    file_stem: &str,
) -> Result<u64, DictionaryError> {
    let file = tokio::fs::File::open(path).await?;
    let reader = ZipArchiveReader::open(tokio::io::BufReader::new(file).compat())
        .await
        .map_err(zip_open_error)?;
    zip_unpacked_size(reader.cdrs(), file_stem)
}

fn zip_unpacked_size(cdrs: &[CDR], file_stem: &str) -> Result<u64, DictionaryError> {
    Ok(zip_targets(cdrs, file_stem, MAX_UNPACKED_BYTES)?
        .iter()
        .fold(0u64, |total, (_, _, size)| total.saturating_add(*size)))
}

/// Unpacks a ZIP held in memory into `dest`.
pub(crate) async fn unpack_zip_bytes(
    bytes: Vec<u8>,
    dest: &Path,
    file_stem: &str,
    cancel: Option<&CancelFlag>,
) -> Result<(), DictionaryError> {
    let reader = ZipArchiveReader::open(Cursor::new(bytes))
        .await
        .map_err(zip_open_error)?;
    unpack_zip(reader, dest, file_stem, MAX_UNPACKED_BYTES, cancel).await
}

/// Unpacks a ZIP file into `dest`.
pub(crate) async fn unpack_zip_file(
    path: &Path,
    dest: &Path,
    file_stem: &str,
    cancel: Option<&CancelFlag>,
) -> Result<(), DictionaryError> {
    let file = tokio::fs::File::open(path).await?;
    let reader = ZipArchiveReader::open(tokio::io::BufReader::new(file).compat())
        .await
        .map_err(zip_open_error)?;
    unpack_zip(reader, dest, file_stem, MAX_UNPACKED_BYTES, cancel).await
}

async fn unpack_zip<R>(
    mut reader: ZipArchiveReader<R>,
    dest: &Path,
    file_stem: &str,
    limit: u64,
    cancel: Option<&CancelFlag>,
) -> Result<(), DictionaryError>
where
    R: AsyncBufRead + AsyncSeek + Unpin,
{
    let targets = zip_targets(reader.cdrs(), file_stem, limit)?;
    let mut total = 0u64;
    for (index, target_name, declared) in targets {
        if is_cancelled(cancel) {
            return Err(DictionaryError::Cancelled);
        }
        let entry = reader.file(index).await.map_err(zip_entry_error)?;
        let mut source = entry.compat();
        let mut out = tokio::fs::File::create(dest.join(&target_name)).await?;
        let mut buffer = [0u8; COPY_CHUNK_SIZE];
        let mut written = 0u64;
        loop {
            if is_cancelled(cancel) {
                return Err(DictionaryError::Cancelled);
            }
            let count = source
                .read(&mut buffer)
                .await
                .map_err(|error| DictionaryError::Damaged(zip_body_error(&error)))?;
            if count == 0 {
                break;
            }
            written = written.saturating_add(count as u64);
            if written > declared {
                return Err(DictionaryError::Damaged(
                    "zip member exceeds its declared size".to_owned(),
                ));
            }
            if total.saturating_add(written) > limit {
                return Err(DictionaryError::TooLarge {
                    size: total.saturating_add(written),
                    limit,
                });
            }
            out.write_all(&buffer[..count]).await?;
        }
        out.flush().await?;
        out.sync_all().await?;
        total = total.saturating_add(written);
    }
    validate_complete_pair(dest).await
}

/// Keeps only `.index`, `.dict` and `.dict.dz` members and renames them to
/// `file_stem`. Other members are skipped, and a complete pair is validated
/// afterwards, so a ZIP may hold only one dictionary pair.
///
/// Refuses the archive when the kept members declare more than `limit` bytes
/// together, so that nothing is written for it.
fn zip_targets(
    cdrs: &[CDR],
    file_stem: &str,
    limit: u64,
) -> Result<Vec<(usize, String, u64)>, DictionaryError> {
    let mut targets = Vec::new();
    let mut seen = HashSet::new();
    for (index, cdr) in cdrs.iter().enumerate() {
        let name = cdr
            .insecure_file_name
            .as_str()
            .ok_or_else(|| DictionaryError::Damaged(format!("zip entry {index} is not UTF-8")))?;
        if name.ends_with('/') {
            continue;
        }
        let Some(base) = safe_basename(name) else {
            return Err(DictionaryError::Damaged(format!(
                "unsafe archive path: {name}"
            )));
        };
        let Some(target) = target_name_from_base(&base, file_stem) else {
            continue;
        };
        if !seen.insert(target.clone()) {
            return Err(DictionaryError::Damaged(format!(
                "duplicate archive entry: {target}"
            )));
        }
        let size = cdr
            .uncompressed_size()
            .map_err(|error| DictionaryError::Damaged(error.to_string()))?;
        targets.push((index, target, size));
    }
    let size = targets
        .iter()
        .fold(0u64, |total, (_, _, size)| total.saturating_add(*size));
    if size > limit {
        return Err(DictionaryError::TooLarge { size, limit });
    }
    Ok(targets)
}

fn safe_basename(name: &str) -> Option<String> {
    let trimmed = name.trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let path = Path::new(trimmed);
    if path.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return None;
    }
    path.file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
}

fn target_name_from_base(base: &str, file_stem: &str) -> Option<String> {
    for extension in [".dict.dz", ".dict", ".index"] {
        if base.ends_with(extension) {
            return Some(format!("{file_stem}{extension}"));
        }
    }
    None
}

fn zip_open_error(error: ZipError) -> DictionaryError {
    DictionaryError::Damaged(format!("failed to open zip archive: {error}"))
}

fn zip_entry_error(error: ZipError) -> DictionaryError {
    DictionaryError::Damaged(format!("failed to read zip entry: {error}"))
}

fn zip_body_error(error: &std::io::Error) -> String {
    match error
        .get_ref()
        .and_then(|source| source.downcast_ref::<ZipError>())
    {
        Some(ZipError::CRC32CheckError) => "CRC32 checksum mismatch".to_owned(),
        _ => error.to_string(),
    }
}

/// Checks that a staging directory holds exactly one complete dictionary.
pub(crate) async fn validate_complete_pair(dir: &Path) -> Result<(), DictionaryError> {
    let dir = dir.to_path_buf();
    crate::runtime::spawn_blocking(move || validate_complete_pair_sync(&dir))
        .await
        .map_err(|error| DictionaryError::Storage(error.to_string()))?
}

fn validate_complete_pair_sync(dir: &Path) -> Result<(), DictionaryError> {
    let entries = std::fs::read_dir(dir)?;
    let mut index: Option<String> = None;
    let mut dict: Option<String> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !path.is_file() {
            continue;
        }
        if let Some(stem) = name.strip_suffix(".index") {
            if index.replace(stem.to_owned()).is_some() {
                return Err(DictionaryError::Damaged(
                    "archive holds more than one index file".to_owned(),
                ));
            }
        } else if let Some(stem) = name
            .strip_suffix(".dict.dz")
            .or_else(|| name.strip_suffix(".dict"))
            && dict.replace(stem.to_owned()).is_some()
        {
            return Err(DictionaryError::Damaged(
                "archive holds more than one dictionary file".to_owned(),
            ));
        }
    }
    match (index, dict) {
        (Some(index), Some(dict)) if index == dict => Ok(()),
        _ => Err(DictionaryError::Damaged(
            "archive did not contain exactly one complete .index and .dict pair".to_owned(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_basename_accepts_nested_names_and_rejects_traversal() {
        assert_eq!(
            safe_basename("dir/deu-eng.index").as_deref(),
            Some("deu-eng.index")
        );
        assert_eq!(safe_basename("../deu-eng.index"), None);
        assert_eq!(safe_basename("/deu-eng.index"), None);
    }

    #[test]
    fn target_names_use_the_requested_stem() {
        assert_eq!(
            target_name_from_base("dictorg-fr-fr.dict.dz", "Reader-Dict-fr").as_deref(),
            Some("Reader-Dict-fr.dict.dz")
        );
        assert_eq!(target_name_from_base("README", "Reader-Dict-fr"), None);
    }

    #[tokio::test]
    async fn archive_declaring_more_than_the_limit_writes_nothing() {
        let mut bytes = Vec::new();
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut bytes));
        for name in ["a.index", "a.dict"] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .expect("zip entry");
            std::io::Write::write_all(&mut zip, &[0u8; 6]).expect("zip content");
        }
        zip.finish().expect("finish zip");
        let reader = ZipArchiveReader::open(Cursor::new(bytes))
            .await
            .expect("open zip");
        let dest = tempfile::tempdir().expect("temp dir");

        let error = unpack_zip(reader, dest.path(), "stem", 10, None)
            .await
            .expect_err("over the limit");

        assert!(matches!(
            error,
            DictionaryError::TooLarge {
                size: 12,
                limit: 10
            }
        ));
        assert_eq!(std::fs::read_dir(dest.path()).expect("read dir").count(), 0);
    }
}
