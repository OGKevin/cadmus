//! Uploaded dictionaries: staging, validation and publishing.
//!
//! Files arrive in a hidden staging folder below the dictionaries folder and
//! are never addressed by a client or archive name. Publishing renames a
//! validated folder into `dictionaries/manual/<slug>/` in one step, so a crash
//! never leaves a half dictionary.

use super::archive;
use super::dictreader::{MAX_BYTES_FOR_BUFFER, load_dict};
use super::errors::DictionaryError;
pub(crate) use super::id::upload_slug;
use super::id::{DictionaryId, dictionary_id_from_relative_path};
use super::indexing::decode_number;
use crate::fs::{FreeSpaceError, ensure_free_space};
use crate::helpers::IsHidden;
use cadmus_fs::next_dir_entry;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use tokio::io::AsyncReadExt;
use walkdir::WalkDir;

/// Largest announced total and largest unpacked total accepted for an upload.
pub(crate) const MAX_UPLOAD_BYTES: u64 = 512 * 1024 * 1024;
/// Largest data chunk one upload part may carry.
pub(crate) const MAX_PART_BYTES: u32 = 1024 * 1024;
/// Prefix of hidden staging folders below the dictionaries folder. The leading
/// dot keeps them out of dictionary listings and indexing; startup
/// reconciliation removes folders left by a crash.
pub(crate) const STAGING_PREFIX: &str = ".upload-";

const MANUAL_DIR: &str = "manual";
const LABEL_SUFFIX: &str = ".name";
const MAX_NAME_CHARS: usize = 100;
const MAX_INDEX_LINE_BYTES: usize = 4096;

/// The files a dictionary can be uploaded as.
///
/// Cadmus reads `.dict` and `.dict.dz` with their `.index`. A `.zip` is only
/// a container for such a pair: it is unpacked and not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UploadFileKind {
    Zip,
    Dict,
    DictDz,
    Index,
}

impl UploadFileKind {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".dict.dz") {
            Some(Self::DictDz)
        } else if lower.ends_with(".dict") {
            Some(Self::Dict)
        } else if lower.ends_with(".index") {
            Some(Self::Index)
        } else if lower.ends_with(".zip") {
            Some(Self::Zip)
        } else {
            None
        }
    }

    fn final_extension(self) -> Option<&'static str> {
        match self {
            Self::Dict => Some(".dict"),
            Self::DictDz => Some(".dict.dz"),
            Self::Zip | Self::Index => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum UploadRefusal {
    FileType,
    FileSet,
    Name,
    NameTaken,
    TooLarge,
    InsufficientSpace,
    Unreadable,
    Storage,
}

#[derive(Debug, Clone)]
pub(crate) struct AnnouncedFile {
    pub(crate) kind: UploadFileKind,
    pub(crate) size: u64,
}

#[derive(Debug)]
pub(crate) struct StagedFile {
    pub(crate) kind: UploadFileKind,
    pub(crate) announced: u64,
    pub(crate) written: u64,
    pub(crate) path: PathBuf,
}

pub(crate) fn validate_name(name: &str) -> Result<String, UploadRefusal> {
    if name.chars().any(char::is_control) {
        return Err(UploadRefusal::Name);
    }
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.chars().count() > MAX_NAME_CHARS
        || !trimmed.chars().any(char::is_alphanumeric)
    {
        return Err(UploadRefusal::Name);
    }
    Ok(trimmed.to_owned())
}

/// Accepts exactly one `.zip`, or one `.dict` or `.dict.dz` with one `.index`.
/// Extensions are matched ignoring case. Anything else is refused before data
/// is sent.
pub(crate) fn validate_file_set(
    files: &[(String, u64)],
) -> Result<Vec<AnnouncedFile>, UploadRefusal> {
    let mut announced = Vec::with_capacity(files.len());
    for (name, size) in files {
        let kind = UploadFileKind::from_name(name).ok_or(UploadRefusal::FileType)?;
        announced.push(AnnouncedFile { kind, size: *size });
    }
    let zips = announced
        .iter()
        .filter(|file| file.kind == UploadFileKind::Zip)
        .count();
    let dictionaries = announced
        .iter()
        .filter(|file| matches!(file.kind, UploadFileKind::Dict | UploadFileKind::DictDz))
        .count();
    let indexes = announced
        .iter()
        .filter(|file| file.kind == UploadFileKind::Index)
        .count();
    let valid = (announced.len() == 1 && zips == 1)
        || (announced.len() == 2 && dictionaries == 1 && indexes == 1);
    if !valid {
        return Err(UploadRefusal::FileSet);
    }
    Ok(announced)
}

pub(crate) fn total_announced(files: &[AnnouncedFile]) -> Result<u64, UploadRefusal> {
    let mut total = 0u64;
    for file in files {
        total = total
            .checked_add(file.size)
            .ok_or(UploadRefusal::TooLarge)?;
        if total > MAX_UPLOAD_BYTES {
            return Err(UploadRefusal::TooLarge);
        }
    }
    Ok(total)
}

pub(crate) fn staging_dir(dict_dir: &Path, upload_id: &str) -> PathBuf {
    dict_dir.join(format!("{STAGING_PREFIX}{upload_id}"))
}

pub(crate) async fn create_staging(
    dict_dir: &Path,
    upload_id: &str,
) -> Result<PathBuf, DictionaryError> {
    let path = staging_dir(dict_dir, upload_id);
    tokio::fs::create_dir_all(dict_dir).await?;
    tokio::fs::create_dir(&path).await?;
    Ok(path)
}

/// Checks free space below `dict_dir`. Called at `Start` and again before
/// unpacking.
pub(crate) async fn ensure_space(
    dict_dir: &Path,
    required: u64,
    available_override: Option<u64>,
) -> Result<(), UploadRefusal> {
    if let Some(available) = available_override {
        return if available < required {
            Err(UploadRefusal::InsufficientSpace)
        } else {
            Ok(())
        };
    }
    match ensure_free_space(dict_dir, required).await {
        Ok(()) => Ok(()),
        Err(FreeSpaceError::Insufficient { .. }) => Err(UploadRefusal::InsufficientSpace),
        Err(FreeSpaceError::Io(_)) => Err(UploadRefusal::Storage),
    }
}

pub(crate) async fn manual_name_taken(
    dict_dir: &Path,
    name: &str,
    slug: &str,
) -> Result<bool, DictionaryError> {
    let root = dict_dir.to_path_buf();
    let target = root.join(MANUAL_DIR).join(slug);
    let wanted = name.trim().to_lowercase();
    crate::runtime::spawn_blocking(move || {
        if target.exists() {
            return true;
        }
        for entry in WalkDir::new(&root)
            .min_depth(1)
            .into_iter()
            .filter_entry(|entry| !entry.is_hidden())
            .filter_map(Result::ok)
        {
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("index") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            let label = std::fs::read_to_string(label_path_for_index(path))
                .ok()
                .map(|text| text.trim().to_owned())
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| stem.to_owned());
            if label.to_lowercase() == wanted {
                return true;
            }
        }
        false
    })
    .await
    .map_err(|error| DictionaryError::Storage(error.to_string()))
}

fn label_path_from_stem(stem: &Path) -> PathBuf {
    let mut path = stem.as_os_str().to_os_string();
    path.push(LABEL_SUFFIX);
    PathBuf::from(path)
}

pub(crate) fn label_path_for_index(index_path: &Path) -> PathBuf {
    let mut stem = index_path.to_path_buf();
    stem.set_extension("");
    label_path_from_stem(&stem)
}

pub(crate) fn label_path_for_relative(dict_dir: &Path, relative: &str) -> PathBuf {
    label_path_from_stem(&dict_dir.join(relative))
}

/// Reads the label from the `<slug>.name` file beside the pair. The label is
/// the name the user typed and is used by the e-reader and by the overview.
pub(crate) async fn read_manual_label(index_path: &Path) -> Option<String> {
    let text = tokio::fs::read_to_string(label_path_for_index(index_path))
        .await
        .ok()?;
    let text = text.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_owned())
    }
}

/// Removes hidden upload folders left by a crash. Called at startup.
pub(crate) async fn reconcile_upload_staging(dict_dir: &Path) -> Result<(), DictionaryError> {
    let mut entries = match tokio::fs::read_dir(dict_dir).await {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    while let Some(entry) = next_dir_entry(&mut entries).await {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(STAGING_PREFIX) {
            continue;
        }
        if let Err(error) = tokio::fs::remove_dir_all(entry.path()).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            return Err(error.into());
        }
    }
    Ok(())
}

pub(crate) enum PublishOutcome {
    Published(DictionaryId),
    Discarded,
}

/// Validates a staged upload and publishes it in one rename.
///
/// Before publishing, the index must parse, every offset and length must lie
/// inside the unpacked content, and the first and last entries must be
/// readable; `.dict.dz` content is read as dictzip. The validated folder is
/// renamed to `manual/<slug>/`, and the chosen name is written to
/// `<slug>.name`. Returns `Discarded` when the session is gone.
pub(crate) async fn publish_upload(
    dict_dir: &Path,
    staging: &Path,
    slug: &str,
    name: &str,
    files: &[StagedFile],
    available_override: Option<u64>,
    session_alive: impl Fn() -> bool,
) -> Result<PublishOutcome, UploadRefusal> {
    for file in files {
        if file.written != file.announced {
            return Err(UploadRefusal::Unreadable);
        }
        let metadata = match tokio::fs::metadata(&file.path).await {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Err(UploadRefusal::Unreadable);
            }
            Err(_) => return Err(UploadRefusal::Storage),
        };
        if metadata.len() != file.announced {
            return Err(UploadRefusal::Unreadable);
        }
        sync_file(&file.path).await?;
    }
    let out = staging.join("out");
    match classify_staged(files)? {
        StagedSet::Zip(zip) => {
            check_signature(zip).await?;
            let unpacked = archive::zip_unpacked_size_file(&zip.path, slug)
                .await
                .map_err(archive_refusal)?;
            if unpacked > MAX_UPLOAD_BYTES {
                return Err(UploadRefusal::TooLarge);
            }
            ensure_space(dict_dir, unpacked, available_override).await?;
            tokio::fs::create_dir_all(&out)
                .await
                .map_err(|_| UploadRefusal::Storage)?;
            archive::unpack_zip_file(&zip.path, &out, slug, None)
                .await
                .map_err(archive_refusal)?;
        }
        StagedSet::Pair { dict, index } => {
            if dict.kind == UploadFileKind::DictDz {
                check_signature(dict).await?;
            }
            let extension = dict.kind.final_extension().ok_or(UploadRefusal::FileSet)?;
            tokio::fs::create_dir_all(&out)
                .await
                .map_err(|_| UploadRefusal::Storage)?;
            tokio::fs::rename(&dict.path, out.join(format!("{slug}{extension}")))
                .await
                .map_err(|_| UploadRefusal::Storage)?;
            tokio::fs::rename(&index.path, out.join(format!("{slug}.index")))
                .await
                .map_err(|_| UploadRefusal::Storage)?;
        }
    }
    validate_uploaded_dictionary(out.clone(), slug.to_owned()).await?;
    let label_path = out.join(format!("{slug}{LABEL_SUFFIX}"));
    tokio::fs::write(&label_path, name.as_bytes())
        .await
        .map_err(|_| UploadRefusal::Storage)?;
    sync_file(&label_path).await?;
    let manual_root = dict_dir.join(MANUAL_DIR);
    let dest = manual_root.join(slug);
    if tokio::fs::try_exists(&dest).await.unwrap_or(false) {
        return Err(UploadRefusal::NameTaken);
    }
    if manual_name_taken(dict_dir, name, slug)
        .await
        .map_err(|_| UploadRefusal::Storage)?
    {
        return Err(UploadRefusal::NameTaken);
    }
    if !session_alive() {
        return Ok(PublishOutcome::Discarded);
    }
    tokio::fs::create_dir_all(&manual_root)
        .await
        .map_err(|_| UploadRefusal::Storage)?;
    tokio::fs::rename(&out, &dest)
        .await
        .map_err(|_| UploadRefusal::Storage)?;
    let relative = Path::new(MANUAL_DIR)
        .join(slug)
        .join(format!("{slug}.index"));
    Ok(PublishOutcome::Published(dictionary_id_from_relative_path(
        &relative,
    )))
}

async fn sync_file(path: &Path) -> Result<(), UploadRefusal> {
    let file = tokio::fs::OpenOptions::new()
        .write(true)
        .open(path)
        .await
        .map_err(|_| UploadRefusal::Storage)?;
    file.sync_all().await.map_err(|_| UploadRefusal::Storage)
}

enum StagedSet<'a> {
    Zip(&'a StagedFile),
    Pair {
        dict: &'a StagedFile,
        index: &'a StagedFile,
    },
}

fn classify_staged(files: &[StagedFile]) -> Result<StagedSet<'_>, UploadRefusal> {
    match files {
        [zip] if zip.kind == UploadFileKind::Zip => Ok(StagedSet::Zip(zip)),
        [first, second] => {
            let (dict, index) = match (first.kind, second.kind) {
                (UploadFileKind::Dict | UploadFileKind::DictDz, UploadFileKind::Index) => {
                    (first, second)
                }
                (UploadFileKind::Index, UploadFileKind::Dict | UploadFileKind::DictDz) => {
                    (second, first)
                }
                _ => return Err(UploadRefusal::FileSet),
            };
            Ok(StagedSet::Pair { dict, index })
        }
        _ => Err(UploadRefusal::FileSet),
    }
}

/// A complete `.zip` must begin with `PK\x03\x04`; a `.dict.dz` must begin
/// with the gzip signature.
async fn check_signature(file: &StagedFile) -> Result<(), UploadRefusal> {
    let expected: &[u8] = match file.kind {
        UploadFileKind::Zip => b"PK\x03\x04",
        UploadFileKind::DictDz => &[0x1f, 0x8b],
        UploadFileKind::Dict | UploadFileKind::Index => return Ok(()),
    };
    let mut opened = tokio::fs::File::open(&file.path).await.map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            UploadRefusal::Unreadable
        } else {
            UploadRefusal::Storage
        }
    })?;
    let mut prefix = vec![0u8; expected.len()];
    let count = opened
        .read(&mut prefix)
        .await
        .map_err(|_| UploadRefusal::Storage)?;
    if count != expected.len() || prefix != expected {
        return Err(UploadRefusal::FileType);
    }
    Ok(())
}

fn archive_refusal(error: DictionaryError) -> UploadRefusal {
    match error {
        DictionaryError::Damaged(_) => UploadRefusal::Unreadable,
        DictionaryError::Storage(_) => UploadRefusal::Storage,
        DictionaryError::InsufficientSpace { .. } => UploadRefusal::InsufficientSpace,
        DictionaryError::TooLarge { .. } => UploadRefusal::TooLarge,
        _ => UploadRefusal::Unreadable,
    }
}

/// Checks that the unpacked index parses, every offset and length lies inside
/// the unpacked content, and the first and last entries are readable. A
/// `.dict.dz` content file is read as dictzip.
async fn validate_uploaded_dictionary(out: PathBuf, slug: String) -> Result<(), UploadRefusal> {
    crate::runtime::spawn_blocking(move || validate_uploaded_dictionary_sync(&out, &slug))
        .await
        .map_err(|_| UploadRefusal::Unreadable)?
}

fn validate_uploaded_dictionary_sync(out: &Path, slug: &str) -> Result<(), UploadRefusal> {
    let index_path = out.join(format!("{slug}.index"));
    let dict_dz = out.join(format!("{slug}.dict.dz"));
    let dict_path = if dict_dz.is_file() {
        dict_dz
    } else {
        out.join(format!("{slug}.dict"))
    };
    let mut content = load_dict(&dict_path).map_err(|_| UploadRefusal::Unreadable)?;
    let content_len = content.content_length();
    let index_len = std::fs::metadata(&index_path)
        .map_err(|_| UploadRefusal::Unreadable)?
        .len();
    if content_len.saturating_add(index_len) > MAX_UPLOAD_BYTES {
        return Err(UploadRefusal::TooLarge);
    }
    let file = std::fs::File::open(&index_path).map_err(|_| UploadRefusal::Unreadable)?;
    let mut reader = BufReader::new(file);
    let mut first = None;
    let mut last = None;
    let mut line = String::new();
    while next_index_line(&mut reader, &mut line)? {
        if line.is_empty() {
            continue;
        }
        let mut columns = line.split('\t');
        let _word = columns.next();
        let offset_text = columns.next().ok_or(UploadRefusal::Unreadable)?;
        let size_text = columns.next().ok_or(UploadRefusal::Unreadable)?;
        let offset = decode_number(offset_text).ok_or(UploadRefusal::Unreadable)?;
        let size = decode_number(size_text).ok_or(UploadRefusal::Unreadable)?;
        if size > MAX_BYTES_FOR_BUFFER {
            return Err(UploadRefusal::Unreadable);
        }
        let end = offset.checked_add(size).ok_or(UploadRefusal::Unreadable)?;
        if end > content_len {
            return Err(UploadRefusal::Unreadable);
        }
        let entry = IndexEntry { offset, size };
        if first.is_none() {
            first = Some(entry);
        }
        last = Some(entry);
    }
    let (Some(first), Some(last)) = (first, last) else {
        return Err(UploadRefusal::Unreadable);
    };
    content
        .fetch_definition(first.offset, first.size)
        .map_err(|_| UploadRefusal::Unreadable)?;
    content
        .fetch_definition(last.offset, last.size)
        .map_err(|_| UploadRefusal::Unreadable)?;
    Ok(())
}

fn next_index_line<R: BufRead>(reader: &mut R, line: &mut String) -> Result<bool, UploadRefusal> {
    let mut bytes = Vec::new();
    loop {
        let available = reader.fill_buf().map_err(|_| UploadRefusal::Unreadable)?;
        if available.is_empty() {
            if bytes.is_empty() {
                return Ok(false);
            }
            break;
        }
        if let Some(position) = available.iter().position(|byte| *byte == b'\n') {
            if bytes.len().saturating_add(position) > MAX_INDEX_LINE_BYTES {
                return Err(UploadRefusal::Unreadable);
            }
            bytes.extend_from_slice(&available[..position]);
            reader.consume(position + 1);
            break;
        }
        let length = available.len();
        if bytes.len().saturating_add(length) > MAX_INDEX_LINE_BYTES {
            return Err(UploadRefusal::Unreadable);
        }
        bytes.extend_from_slice(available);
        reader.consume(length);
    }
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    *line = String::from_utf8(bytes).map_err(|_| UploadRefusal::Unreadable)?;
    Ok(true)
}

#[derive(Debug, Clone, Copy)]
struct IndexEntry {
    offset: u64,
    size: u64,
}
