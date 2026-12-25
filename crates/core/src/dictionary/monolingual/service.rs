//! High-level service for monolingual dictionary management.
//!
//! [`MonolingualDictionaryService`] is the single public entry point for all
//! monolingual dictionary operations: querying the remote catalogue, listing
//! installed dictionaries, and installing a new one.

use super::client::MonolingualClient;
use super::db::Db;
use super::errors::MonolingualError;
use super::metadata::{DictionariesResponse, DictionaryEntry};
use crate::db::Database;
use crate::db::types::UnixTimestamp;
use crate::memory::{BufferPath, choose_buffer_path};
use async_zip::base::read1::ZipFileReader;
use async_zip::base::read1::seek::ZipArchiveReader;
use async_zip::error::ZipError;
use async_zip::spec::constructs::CDR;
use cadmus_http::CancelFlag;
use futures_lite::io::{AsyncBufRead, AsyncSeek, Cursor};
use std::collections::HashSet;
#[cfg(test)]
use std::fs;
use std::io::{self};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::io::AsyncWriteExt;
use tokio_util::compat::{FuturesAsyncReadCompatExt, TokioAsyncReadCompatExt};

/// Subdirectory inside the dictionaries root where reader-dict downloads live.
const READER_DICT_SUBDIR: &str = "reader-dict";
const STAGING_SUFFIX: &str = ".partial";
const REPLACED_SUFFIX: &str = ".replaced";
const DOWNLOAD_TMP_NAME: &str = ".download.tmp";

/// Provides monolingual dictionary management: querying available dictionaries,
/// listing installed ones, and downloading + extracting new ones.
///
/// All network metadata is cached in the application SQLite database.
/// Downloaded dictionaries are extracted to
/// `<dict_dir>/reader-dict/<lang>/`.
///
/// The service is cheaply cloneable (`Arc`-backed). All clones share the same
/// `pending_installs` set, so a concurrent-download guard holds whether it was
/// taken from the view tree or from a background task on the same runtime.
#[derive(Clone, Debug)]
pub struct MonolingualDictionaryService {
    client: MonolingualClient,
    db: Db,
    dict_dir: PathBuf,
    pending_installs: Arc<Mutex<HashSet<String>>>,
}

impl MonolingualDictionaryService {
    /// Creates a new service.
    ///
    /// # Arguments
    ///
    /// * `database` - Application SQLite database used for metadata caching.
    /// * `dict_dir` - Root directory where dictionaries are stored. Downloads
    ///   are placed in `<dict_dir>/reader-dict/<lang>/`.
    ///
    /// # Errors
    ///
    /// Returns an error if the HTTP client cannot be built.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(database), fields(dict_dir = %dict_dir.display())))]
    pub fn new(database: &Database, dict_dir: &Path) -> Result<Self, MonolingualError> {
        let client = MonolingualClient::new()?;
        let db = Db::new(database);
        Ok(Self {
            client,
            db,
            dict_dir: dict_dir.to_path_buf(),
            pending_installs: Arc::new(Mutex::new(HashSet::new())),
        })
    }

    /// Creates a service whose catalogue and archive requests go to
    /// `base_url` instead of the Reader-Dict host.
    ///
    /// # Errors
    ///
    /// Returns an error if the HTTP client cannot be built.
    #[cfg(test)]
    pub(crate) fn with_base_url(
        database: &Database,
        dict_dir: &Path,
        base_url: String,
    ) -> Result<Self, MonolingualError> {
        let mut service = Self::new(database, dict_dir)?;
        service.client = service.client.with_base_url(base_url);
        Ok(service)
    }

    /// Returns all dictionaries available for download from the remote API.
    ///
    /// Metadata is served from the SQLite cache when available; otherwise a
    /// network request is made and the result is cached.
    ///
    /// # Errors
    ///
    /// Returns an error if the metadata cannot be loaded from cache or network.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub async fn get_available_dictionaries(
        &self,
    ) -> Result<Vec<(String, DictionaryEntry)>, MonolingualError> {
        let metadata = self.load_metadata().await?;

        let monolingual = metadata
            .into_iter()
            .filter_map(|(lang, mut targets)| targets.remove(&lang).map(|entry| (lang, entry)))
            .collect();

        Ok(monolingual)
    }

    /// Returns monolingual dictionaries from the SQLite metadata cache only.
    ///
    /// Does not make any network requests. Returns an empty list when nothing
    /// has been cached yet.
    ///
    /// # Errors
    ///
    /// Returns an error if the database read fails.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub async fn get_cached_available_dictionaries(
        &self,
    ) -> Result<Vec<(String, DictionaryEntry)>, MonolingualError> {
        let metadata = match self.get_cached_metadata().await? {
            Some(metadata) => metadata,
            None => return Ok(Vec::new()),
        };

        let monolingual = metadata
            .into_iter()
            .filter_map(|(lang, mut targets)| targets.remove(&lang).map(|entry| (lang, entry)))
            .collect();

        Ok(monolingual)
    }

    /// Returns the cached metadata entry for a single language.
    ///
    /// This does not make any network requests. Returns `None` if no entry for
    /// `lang` has been cached yet.
    ///
    /// # Errors
    ///
    /// Returns an error if the database read fails.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(lang = %lang)))]
    pub async fn get_entry_for_lang(
        &self,
        lang: &str,
    ) -> Result<Option<DictionaryEntry>, MonolingualError> {
        Ok(self.db.get_entry(lang).await?)
    }

    /// Returns the language codes of all locally installed dictionaries.
    ///
    /// A dictionary is listed only when it is recorded in the registry and its
    /// language directory contains a complete `.index` + `.dict`/`.dict.dz` pair.
    ///
    /// # Errors
    ///
    /// Returns an error if the registry cannot be read.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub async fn get_installed_dictionaries(&self) -> Result<Vec<String>, MonolingualError> {
        let registered = self.db.list_installed_langs().await?;
        let mut installed = Vec::new();
        for lang in registered {
            if has_dict_pair(&self.lang_dir(&lang)).await {
                installed.push(lang);
            }
        }
        Ok(installed)
    }

    /// Returns `true` if a download is already in progress for `lang`.
    ///
    /// This can be used by callers to suppress duplicate install requests before
    /// spawning a background thread.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), ret(level=tracing::Level::TRACE)))]
    pub fn is_installing(&self, lang: &str) -> bool {
        #[cfg(feature = "tracing")]
        let _span = tracing::info_span!("lock").entered();
        self.pending_installs().contains(lang)
    }

    fn pending_installs(&self) -> MutexGuard<'_, HashSet<String>> {
        self.pending_installs.lock().unwrap_or_else(|poisoned| {
            tracing::warn!("Pending installs lock poisoned; continuing anyway");
            poisoned.into_inner()
        })
    }

    /// Reserves a language for installation before work moves to a background thread.
    ///
    /// Returns `false` when another install for the same language is already active.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), ret(level=tracing::Level::TRACE)))]
    pub(crate) fn try_begin_install(&self, lang: &str) -> bool {
        #[cfg(feature = "tracing")]
        let _span = tracing::info_span!("lock").entered();

        let mut pending = self.pending_installs();

        if pending.contains(lang) {
            return false;
        }

        pending.insert(lang.to_string());
        true
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub(crate) fn finish_install(&self, lang: &str) {
        #[cfg(feature = "tracing")]
        let _span = tracing::info_span!("lock").entered();
        self.pending_installs().remove(lang);
    }

    /// Downloads and installs a dictionary for the given language.
    ///
    /// The archive is downloaded into a hidden staging directory, extracted
    /// there, then moved to `<dict_dir>/reader-dict/<lang>/` with a single
    /// rename. Files are named `Reader-Dict-<lang>.index` and
    /// `Reader-Dict-<lang>.dict[.dz]`. An existing language directory is
    /// moved aside before that rename and restored if publishing or registry
    /// recording fails. Installation is recorded in the registry only after
    /// the dest exists; the aside is removed only after that write succeeds.
    ///
    /// Returns [`MonolingualError::InstallationInProgress`] immediately if a
    /// download for the same language is already running. Callers that need to
    /// update UI state before spawning a thread can reserve the language with
    /// [`Self::try_begin_install`] and finish with [`Self::install_reserved_dictionary`].
    ///
    /// # Arguments
    ///
    /// * `entry` - Metadata entry for the dictionary to install. The language
    ///   code and version are derived from this entry.
    /// * `include_etymologies` - When `true`, the full archive (with
    ///   etymologies) is downloaded; when `false`, the smaller no-etymology
    ///   variant is used.
    /// * `progress_callback` - Called after each downloaded chunk with
    ///   `(bytes_downloaded_so_far, total_bytes)`.
    ///
    /// # Errors
    ///
    /// Returns an error if a download for the language is already in progress,
    /// if the download fails, if the archive cannot be parsed, or if files
    /// cannot be written to disk.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, entry, progress_callback), fields(lang = %lang, include_etymologies = include_etymologies)))]
    pub async fn install_dictionary<F>(
        &self,
        lang: &str,
        entry: &DictionaryEntry,
        include_etymologies: bool,
        progress_callback: &mut F,
    ) -> Result<(), MonolingualError>
    where
        F: FnMut(u64, u64),
    {
        if !self.try_begin_install(lang) {
            return Err(MonolingualError::InstallationInProgress(lang.to_string()));
        }

        self.install_reserved_dictionary(lang, entry, include_etymologies, progress_callback, None)
            .await
    }

    /// Installs a dictionary after [`Self::try_begin_install`] reserves its language.
    ///
    /// This keeps UI state synchronous with background work by allowing callers to
    /// mark a language as installing before spawning a thread.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, entry, progress_callback), fields(lang = %lang, include_etymologies = include_etymologies)))]
    pub(crate) async fn install_reserved_dictionary<F>(
        &self,
        lang: &str,
        entry: &DictionaryEntry,
        include_etymologies: bool,
        progress_callback: &mut F,
        should_cancel: Option<&CancelFlag>,
    ) -> Result<(), MonolingualError>
    where
        F: FnMut(u64, u64),
    {
        let result = self
            .do_install(
                lang,
                entry,
                include_etymologies,
                progress_callback,
                should_cancel,
            )
            .await;
        self.finish_install(lang);

        result
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, entry, progress_callback), fields(lang = %lang, include_etymologies = include_etymologies))
    )]
    async fn do_install<F>(
        &self,
        lang: &str,
        entry: &DictionaryEntry,
        include_etymologies: bool,
        progress_callback: &mut F,
        should_cancel: Option<&CancelFlag>,
    ) -> Result<(), MonolingualError>
    where
        F: FnMut(u64, u64),
    {
        let dest = self.lang_dir(lang);
        let staging = staging_dir(&self.reader_dict_dir(), lang);
        if tokio::fs::try_exists(&staging).await? {
            tokio::fs::remove_dir_all(&staging).await?;
        }
        tokio::fs::create_dir_all(&staging).await?;
        let mut staging_guard = cadmus_fs::RemovePathOnDrop::dir(staging.clone());
        let temp_path = staging.join(DOWNLOAD_TMP_NAME);

        self.client
            .download(
                lang,
                include_etymologies,
                &temp_path,
                progress_callback,
                should_cancel,
            )
            .await?;

        tracing::debug!(lang, dest = %dest.display(), "Extracting dictionary archive");

        extract_zip_renamed(&temp_path, &staging, lang).await?;
        if let Err(error) = tokio::fs::remove_file(&temp_path).await {
            tracing::warn!(
                path = %temp_path.display(),
                error = %error,
                "failed to remove dictionary download temp file"
            );
        }

        let previous =
            commit_extracted_dictionary(&dest, &staging, lang, &mut staging_guard).await?;
        if let Err(registry) = self.db.record_install(lang, entry.updated.into()).await {
            if let Err(restore) =
                restore_previous_dictionary_after_registry_failure(&dest, previous.as_ref()).await
            {
                return Err(MonolingualError::InstallRecordAndRestore {
                    registry: registry.to_string(),
                    restore: restore.to_string(),
                });
            }
            return Err(registry.into());
        }
        discard_replaced_aside(previous.as_ref()).await;

        tracing::info!(lang, dest = %dest.display(), "Dictionary installed");

        Ok(())
    }

    /// Removes the installed dictionary record for `lang` and leftover install trees.
    ///
    /// Also deletes `.{lang}.replaced`, `.{lang}.partial`, and the language
    /// destination, in that order, so startup reconcile cannot restore a
    /// dictionary the user just removed. Logs a warning on failure rather than
    /// propagating the error, as this is a best-effort cleanup step called from
    /// event handlers.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub async fn remove_installed(&self, lang: &str) {
        let root = self.reader_dict_dir();
        for path in [
            replaced_dir(&root, lang),
            staging_dir(&root, lang),
            self.lang_dir(lang),
        ] {
            if tokio::fs::try_exists(&path).await.unwrap_or(false)
                && let Err(error) = tokio::fs::remove_dir_all(&path).await
            {
                tracing::warn!(
                    lang,
                    path = %path.display(),
                    error = %error,
                    "Failed to remove leftover dictionary install directory"
                );
            }
        }
        if let Err(e) = self.db.remove_installed(lang).await {
            tracing::warn!(lang, error = %e, "Failed to remove installed dictionary record");
        }
    }

    /// Returns `true` if a newer version of the dictionary for `lang` is
    /// available on the server than the currently installed version.
    ///
    /// Returns `false` on any error to avoid surfacing spurious update badges.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub async fn is_update_available(&self, lang: &str) -> bool {
        self.db.is_update_available(lang).await.unwrap_or(false)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    async fn load_metadata(&self) -> Result<DictionariesResponse, MonolingualError> {
        if let Some(cached_at) = self.db.get_most_recent_cached_at().await? {
            let use_cache = match self.client.is_metadata_modified_since(cached_at).await {
                Ok(false) => {
                    tracing::debug!("Cache is fresh (304), using cached metadata");
                    true
                }
                Ok(true) => {
                    tracing::debug!("API has newer data (200), refreshing cache");
                    false
                }
                Err(e) => {
                    tracing::warn!(error = %e, "HEAD check failed, falling back to cache");
                    true
                }
            };
            if use_cache && let Some(cached) = self.get_cached_metadata().await? {
                return Ok(cached);
            }
        }

        match self.fetch_and_cache_metadata().await {
            Ok(metadata) => Ok(metadata),
            Err(_) => self
                .get_cached_metadata()
                .await?
                .ok_or_else(|| MonolingualError::NotFound("metadata unavailable".to_string())),
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    async fn fetch_and_cache_metadata(&self) -> Result<DictionariesResponse, MonolingualError> {
        let metadata = self.client.fetch_metadata().await?;

        for (source_lang, targets) in &metadata {
            if let Some(entry) = targets.get(source_lang.as_str()) {
                self.db.upsert_entry(source_lang, entry).await?;
            }
        }

        tracing::debug!("Cached monolingual metadata to database");
        Ok(metadata)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    async fn get_cached_metadata(&self) -> Result<Option<DictionariesResponse>, MonolingualError> {
        let entries = self.db.get_all_entries().await?;

        if entries.is_empty() {
            tracing::debug!("No cached metadata found in database");
            return Ok(None);
        }

        let mut response = DictionariesResponse::new();
        for (lang, entry) in entries {
            response
                .entry(lang.clone())
                .or_default()
                .insert(lang, entry);
        }

        tracing::debug!("Loaded cached metadata from database");
        Ok(Some(response))
    }

    fn reader_dict_dir(&self) -> PathBuf {
        self.dict_dir.join(READER_DICT_SUBDIR)
    }

    fn lang_dir(&self, lang: &str) -> PathBuf {
        self.reader_dict_dir().join(lang)
    }

    #[cfg(test)]
    async fn reconcile(&self) -> Result<(), MonolingualError> {
        reconcile_reader_dict_tree(&self.db, &self.reader_dict_dir()).await
    }
}

/// Registers complete disk installs and removes abandoned staging directories.
///
/// Cadmus automatically indexes downloads, updates, and re-downloads. Manually
/// copied dictionaries require restarting Cadmus before they appear in the
/// installed list. Invoked at process startup so a hand-placed complete
/// dictionary becomes listed, and leftover `.lang.partial` trees from interrupted
/// installs go away.
#[cfg_attr(
    feature = "tracing",
    tracing::instrument(skip(database), fields(dict_dir = %dict_dir.display()))
)]
pub(crate) async fn reconcile_installed_dictionaries(
    database: &Database,
    dict_dir: &Path,
) -> Result<(), MonolingualError> {
    let db = Db::new(database);
    reconcile_reader_dict_tree(&db, &dict_dir.join(READER_DICT_SUBDIR)).await
}

#[cfg_attr(
    feature = "tracing",
    tracing::instrument(skip(db), fields(root = %root.display()))
)]
async fn reconcile_reader_dict_tree(db: &Db, root: &Path) -> Result<(), MonolingualError> {
    if !tokio::fs::try_exists(root).await.unwrap_or(false) {
        tracing::debug!(root = %root.display(), "no reader-dict directory to reconcile");
        return Ok(());
    }

    let mut registered: HashSet<String> = db.list_installed_langs().await?.into_iter().collect();
    tracing::debug!(
        registered = registered.len(),
        "reconciling dictionary installs"
    );

    let mut stagings = Vec::new();
    let mut replaced = Vec::new();
    let mut dests = Vec::new();

    let mut entries = tokio::fs::read_dir(root).await?;
    while let Some(entry) = entries.next_entry().await? {
        let file_type = entry.file_type().await?;
        let path = entry.path();
        let Some(name) = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(ToOwned::to_owned)
        else {
            continue;
        };

        if let Some(lang) = staging_lang(&name).map(str::to_owned) {
            stagings.push((path, lang));
            continue;
        }
        if let Some(lang) = replaced_lang(&name).map(str::to_owned) {
            replaced.push((path, lang));
            continue;
        }
        if !name.starts_with('.') && file_type.is_dir() {
            dests.push((path, name));
        }
    }

    let mut failures = Vec::new();
    for (path, lang) in stagings {
        if let Err(error) = reconcile_staging_dir(db, root, &path, &lang, &mut registered).await {
            tracing::warn!(
                lang,
                path = %path.display(),
                error = %error,
                "failed to reconcile dictionary staging directory"
            );
            failures.push((lang, error));
        }
    }
    for (path, lang) in replaced {
        if let Err(error) = reconcile_replaced_dir(root, &path, &lang, &registered).await {
            tracing::warn!(
                lang,
                path = %path.display(),
                error = %error,
                "failed to reconcile replaced dictionary directory"
            );
            failures.push((lang, error));
        }
    }
    for (path, name) in dests {
        if has_dict_pair(&path).await
            && registered.insert(name.clone())
            && let Err(error) = register_complete_install(db, &name).await
        {
            registered.remove(&name);
            tracing::warn!(
                lang = name.as_str(),
                path = %path.display(),
                error = %error,
                "failed to register complete dictionary install"
            );
            failures.push((name, error));
        }
    }

    if !failures.is_empty() {
        let count = failures.len();
        let summary = failures
            .iter()
            .map(|(lang, error)| format!("{lang}: {error}"))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(MonolingualError::ReconcileIncomplete { count, summary });
    }

    tracing::debug!("dictionary install reconciliation complete");
    Ok(())
}

#[cfg_attr(
    feature = "tracing",
    tracing::instrument(skip(db, root, registered), fields(lang = %lang, staging = %staging.display()))
)]
async fn reconcile_staging_dir(
    db: &Db,
    root: &Path,
    staging: &Path,
    lang: &str,
    registered: &mut HashSet<String>,
) -> Result<(), MonolingualError> {
    let dest = root.join(lang);
    if has_dict_pair(staging).await && !has_dict_pair(&dest).await {
        if tokio::fs::try_exists(&dest).await? {
            tokio::fs::remove_dir_all(&dest).await?;
            tracing::info!(
                lang,
                dest = %dest.display(),
                "removed incomplete dictionary dest before promoting staging"
            );
        }
        tokio::fs::rename(staging, &dest).await?;
        tracing::info!(
            lang,
            dest = %dest.display(),
            "promoted complete dictionary staging"
        );
        if !registered.contains(lang) {
            register_complete_install(db, lang).await?;
            registered.insert(lang.to_owned());
        }
        return Ok(());
    }

    if let Err(error) = tokio::fs::remove_dir_all(staging).await {
        tracing::warn!(
            path = %staging.display(),
            error = %error,
            "failed to remove abandoned dictionary staging directory"
        );
    } else {
        tracing::debug!(
            lang,
            path = %staging.display(),
            "removed abandoned dictionary staging"
        );
    }
    Ok(())
}

#[cfg_attr(
    feature = "tracing",
    tracing::instrument(skip(root, registered), fields(lang = %lang, replaced = %replaced.display()))
)]
async fn reconcile_replaced_dir(
    root: &Path,
    replaced: &Path,
    lang: &str,
    registered: &HashSet<String>,
) -> Result<(), MonolingualError> {
    let dest = root.join(lang);
    let dest_complete = has_dict_pair(&dest).await;
    let aside_complete = has_dict_pair(replaced).await;
    let is_registered = registered.contains(lang);

    if dest_complete {
        discard_replaced_tree(replaced, lang).await;
        return Ok(());
    }

    if aside_complete && is_registered {
        restore_replaced_to_dest(&dest, replaced, lang).await?;
        return Ok(());
    }

    discard_replaced_tree(replaced, lang).await;
    Ok(())
}

async fn restore_replaced_to_dest(
    dest: &Path,
    replaced: &Path,
    lang: &str,
) -> Result<(), MonolingualError> {
    if tokio::fs::try_exists(dest).await? {
        tokio::fs::remove_dir_all(dest).await?;
        tracing::info!(
            lang,
            dest = %dest.display(),
            "removed dictionary dest before restoring replaced"
        );
    }
    tokio::fs::rename(replaced, dest).await?;
    tracing::info!(
        lang,
        dest = %dest.display(),
        "restored replaced dictionary directory"
    );
    Ok(())
}

async fn discard_replaced_tree(replaced: &Path, lang: &str) {
    if let Err(error) = tokio::fs::remove_dir_all(replaced).await {
        tracing::warn!(
            path = %replaced.display(),
            error = %error,
            "failed to remove leftover replaced dictionary directory"
        );
    } else {
        tracing::debug!(
            lang,
            path = %replaced.display(),
            "removed leftover replaced dictionary directory"
        );
    }
}

#[cfg_attr(feature = "tracing", tracing::instrument(skip(db), fields(lang = %lang)))]
async fn register_complete_install(db: &Db, lang: &str) -> Result<(), MonolingualError> {
    let version = install_version_for_registration(db, lang).await?;
    db.record_install(lang, version).await?;
    tracing::info!(lang, "registered complete dictionary install");
    Ok(())
}

/// Version to record when registering a complete on-disk install.
///
/// Uses the cached catalogue `updated` date when known. Otherwise records the
/// Unix epoch so any later published build is treated as newer.
async fn install_version_for_registration(
    db: &Db,
    lang: &str,
) -> Result<UnixTimestamp, MonolingualError> {
    Ok(match db.get_entry(lang).await? {
        Some(entry) => entry.updated.into(),
        None => UnixTimestamp::from(0),
    })
}

fn staging_dir(root: &Path, lang: &str) -> PathBuf {
    root.join(format!(".{lang}{STAGING_SUFFIX}"))
}

fn replaced_dir(root: &Path, lang: &str) -> PathBuf {
    root.join(format!(".{lang}{REPLACED_SUFFIX}"))
}

fn staging_lang(name: &str) -> Option<&str> {
    name.strip_prefix('.')?
        .strip_suffix(STAGING_SUFFIX)
        .filter(|lang| !lang.is_empty())
}

fn replaced_lang(name: &str) -> Option<&str> {
    name.strip_prefix('.')?
        .strip_suffix(REPLACED_SUFFIX)
        .filter(|lang| !lang.is_empty())
}

#[cfg_attr(
    feature = "tracing",
    tracing::instrument(skip(staging_guard), fields(lang = %lang, dest = %dest.display(), staging = %staging.display()))
)]
async fn commit_extracted_dictionary(
    dest: &Path,
    staging: &Path,
    lang: &str,
    staging_guard: &mut cadmus_fs::RemovePathOnDrop,
) -> Result<Option<PathBuf>, MonolingualError> {
    if !has_dict_pair(staging).await {
        return Err(MonolingualError::Extraction(
            "archive did not contain a complete .index and .dict pair".to_string(),
        ));
    }
    Ok(publish_extracted_dictionary(dest, staging, lang, staging_guard).await?)
}

#[cfg_attr(
    feature = "tracing",
    tracing::instrument(skip(staging_guard), fields(lang = %lang, dest = %dest.display(), staging = %staging.display()))
)]
async fn publish_extracted_dictionary(
    dest: &Path,
    staging: &Path,
    lang: &str,
    staging_guard: &mut cadmus_fs::RemovePathOnDrop,
) -> Result<Option<PathBuf>, io::Error> {
    let aside = dest
        .parent()
        .map(|root| replaced_dir(root, lang))
        .unwrap_or_else(|| dest.with_file_name(format!(".{lang}{REPLACED_SUFFIX}")));
    if tokio::fs::try_exists(&aside).await? {
        tokio::fs::remove_dir_all(&aside).await?;
    }

    let mut restore = None;
    let mut previous = None;
    if tokio::fs::try_exists(dest).await? {
        tokio::fs::rename(dest, &aside).await?;
        restore = Some(cadmus_fs::RestorePathOnDrop::new(
            aside.clone(),
            dest.to_path_buf(),
        ));
        previous = Some(aside.clone());
    }

    tokio::fs::rename(staging, dest).await?;
    staging_guard.disarm();
    if let Some(mut restore) = restore {
        restore.disarm();
    }
    Ok(previous)
}

async fn restore_previous_dictionary_after_registry_failure(
    dest: &Path,
    previous: Option<&PathBuf>,
) -> Result<(), MonolingualError> {
    let Some(aside) = previous else {
        return Ok(());
    };

    if tokio::fs::try_exists(dest).await? {
        tokio::fs::remove_dir_all(dest).await?;
    }
    tokio::fs::rename(aside, dest).await?;
    tracing::warn!(
        dest = %dest.display(),
        aside = %aside.display(),
        "restored previous dictionary after registry write failed"
    );
    Ok(())
}

async fn discard_replaced_aside(previous: Option<&PathBuf>) {
    let Some(aside) = previous else {
        return;
    };

    if let Err(error) = tokio::fs::remove_dir_all(aside).await {
        tracing::warn!(
            path = %aside.display(),
            error = %error,
            "failed to remove replaced dictionary directory"
        );
    }
}

/// Returns `true` when `dir` contains at least one `.index` file that is
/// paired with a `.dict` or `.dict.dz` file sharing the same stem.
async fn has_dict_pair(dir: &Path) -> bool {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return false;
    };

    while let Some(entry) = cadmus_fs::next_dir_entry(&mut entries).await {
        let path = entry.path();
        let name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n.to_string(),
            None => continue,
        };

        if !name.ends_with(".index") {
            continue;
        }

        let stem = &name[..name.len() - ".index".len()];
        let dict = dir.join(format!("{stem}.dict"));
        let dict_dz = dir.join(format!("{stem}.dict.dz"));

        if tokio::fs::try_exists(&dict).await.unwrap_or(false)
            || tokio::fs::try_exists(&dict_dz).await.unwrap_or(false)
        {
            return true;
        }
    }

    false
}

/// Extracts all entries from a ZIP archive into `dest`, renaming each
/// file to `Reader-Dict-<lang><ext>` where `<ext>` is `.index`, `.dict`,
/// or `.dict.dz`.
///
/// Files with unrecognised extensions are skipped. Directories inside the ZIP
/// are ignored because all output files land flat in `dest`. When available RAM
/// covers the archive plus working room, the zip is loaded into memory first;
/// otherwise entries are inflated straight from disk. Each entry is written as
/// it is inflated so inflated members are never held all at once.
#[cfg_attr(feature = "tracing", tracing::instrument(skip(zip_path, dest)))]
async fn extract_zip_renamed(
    zip_path: &Path,
    dest: &Path,
    lang: &str,
) -> Result<(), MonolingualError> {
    let zip_size = tokio::fs::metadata(zip_path).await?.len();
    let needed = zip_size.saturating_mul(2);
    match choose_buffer_path(needed) {
        BufferPath::InMemory => {
            let bytes = tokio::fs::read(zip_path).await?;
            let reader = ZipArchiveReader::open(Cursor::new(bytes))
                .await
                .map_err(zip_open_error)?;
            extract_renamed_entries(reader, dest, lang).await
        }
        BufferPath::Stream => {
            let file = tokio::fs::File::open(zip_path).await?;
            let reader = ZipArchiveReader::open(tokio::io::BufReader::new(file).compat())
                .await
                .map_err(zip_open_error)?;
            extract_renamed_entries(reader, dest, lang).await
        }
    }
}

/// Writes the recognised dictionary members of an opened archive into `dest`.
///
/// Members are inflated one at a time. A CRC mismatch while reading a member is
/// reported as `CRC32 checksum mismatch`.
///
/// # Errors
///
/// Returns [`MonolingualError::Extraction`] when an entry name is not UTF-8 or
/// an entry cannot be opened or read. Creating or flushing an output file
/// returns [`MonolingualError::Io`].
async fn extract_renamed_entries<R>(
    mut reader: ZipArchiveReader<R>,
    dest: &Path,
    lang: &str,
) -> Result<(), MonolingualError>
where
    R: AsyncBufRead + AsyncSeek + Unpin,
{
    let targets = collect_renamed_dict_targets(reader.cdrs(), lang)?;
    for (index, target_name) in targets {
        let mut entry = reader.file(index).await.map_err(zip_entry_error)?;
        let out_path = dest.join(&target_name);
        stream_zip_entry_to_path(&mut entry, &out_path).await?;
        tracing::debug!(path = %out_path.display(), "Extracted file");
    }
    Ok(())
}

/// Maps a failure to open a ZIP archive to [`MonolingualError::Extraction`].
fn zip_open_error(error: ZipError) -> MonolingualError {
    MonolingualError::Extraction(format!("failed to open zip archive: {error}"))
}

/// Maps a failure to open one ZIP entry to [`MonolingualError::Extraction`].
fn zip_entry_error(error: ZipError) -> MonolingualError {
    MonolingualError::Extraction(format!("failed to read zip entry: {error}"))
}

/// Turns an entry-body read error into the extraction message callers match on.
///
/// `read1` reports a CRC mismatch as [`ZipError::CRC32CheckError`] inside an
/// [`io::Error`]. That case is rewritten to `CRC32 checksum mismatch`.
fn zip_body_error(error: &io::Error) -> String {
    match error
        .get_ref()
        .and_then(|source| source.downcast_ref::<ZipError>())
    {
        Some(ZipError::CRC32CheckError) => "CRC32 checksum mismatch".to_owned(),
        _ => error.to_string(),
    }
}

/// Selects dictionary files from a ZIP central directory and names their outputs.
///
/// Directory entries, unsafe paths, and unrecognised extensions are skipped. The
/// returned index is the position of the central-directory record.
///
/// # Errors
///
/// Returns [`MonolingualError::Extraction`] when an entry name is not UTF-8.
fn collect_renamed_dict_targets(
    cdrs: &[CDR],
    lang: &str,
) -> Result<Vec<(usize, String)>, MonolingualError> {
    let mut targets = Vec::new();
    for (index, cdr) in cdrs.iter().enumerate() {
        let name = cdr.insecure_file_name.as_str().ok_or_else(|| {
            MonolingualError::Extraction(format!(
                "failed to inspect zip entry {index}: {}",
                ZipError::StringNotUtf8
            ))
        })?;
        if name.ends_with('/') {
            continue;
        }

        let Some(original_name) = zip_entry_basename(name) else {
            tracing::warn!(index, "Skipping zip entry with unsafe path");
            continue;
        };

        let Some(target_name) = dict_file_target_name(&original_name, lang) else {
            tracing::debug!(
                original_name,
                "Skipping zip entry with unrecognised extension"
            );
            continue;
        };

        targets.push((index, target_name));
    }
    Ok(targets)
}

/// Returns the final path component of `filename` when it is safe to write.
///
/// Returns [`None`] for an empty name or any component equal to `..`.
fn zip_entry_basename(filename: &str) -> Option<String> {
    let trimmed = filename.trim_end_matches('/');
    if trimmed.is_empty() || trimmed.split('/').any(|part| part == "..") {
        return None;
    }
    Path::new(trimmed)
        .file_name()
        .and_then(|name| name.to_str())
        .map(str::to_owned)
}

/// Inflates one ZIP entry into `out_path`.
///
/// # Errors
///
/// Returns [`MonolingualError::Extraction`] when the entry cannot be read,
/// including a CRC mismatch. Creating or flushing the output file returns
/// [`MonolingualError::Io`].
async fn stream_zip_entry_to_path<R>(
    entry: &mut ZipFileReader<R>,
    out_path: &Path,
) -> Result<(), MonolingualError>
where
    R: AsyncBufRead + Unpin,
{
    let mut compat = entry.compat();
    let mut out = tokio::fs::File::create(out_path).await?;
    tokio::io::copy(&mut compat, &mut out)
        .await
        .map_err(|error| MonolingualError::Extraction(zip_body_error(&error)))?;
    out.flush().await?;
    Ok(())
}

/// Maps a ZIP entry filename to its renamed output filename `<lang>.<ext>`.
///
/// Recognised extensions (in priority order):
/// - `.dict.dz` → `Reader-Dict-<lang>.dict.dz`
/// - `.dict`    → `Reader-Dict-<lang>.dict`
/// - `.index`   → `Reader-Dict-<lang>.index`
///
/// Returns `None` for any other extension.
fn dict_file_target_name(original: &str, lang: &str) -> Option<String> {
    for ext in &[".dict.dz", ".dict", ".index"] {
        if original.ends_with(ext) {
            return Some(format!("Reader-Dict-{lang}{ext}"));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::dictionary::monolingual::metadata::DictionaryEntry;
    use chrono::NaiveDate;
    use std::io::Cursor;
    use std::io::Write;
    use tempfile::TempDir;

    async fn create_test_service() -> (MonolingualDictionaryService, TempDir, Database) {
        crate::crypto::init_crypto_provider();
        let dir = TempDir::new().expect("failed to create temp dir");
        let mut database = Database::new(":memory:")
            .await
            .expect("failed to create in-memory database");
        database
            .init_for_test(0)
            .await
            .expect("failed to run migrations");
        let service = MonolingualDictionaryService::new(&database, dir.path())
            .expect("failed to create service");
        (service, dir, database)
    }

    async fn create_test_service_with_unavailable_archives()
    -> (MonolingualDictionaryService, TempDir, Database) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        crate::crypto::init_crypto_provider();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let port = listener.local_addr().expect("addr").port();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut buf = [0u8; 2048];
                if stream.read(&mut buf).await.is_err() {
                    continue;
                }
                let _ = stream
                    .write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    )
                    .await;
                let _ = stream.shutdown().await;
            }
        });

        let dir = TempDir::new().expect("failed to create temp dir");
        let mut database = Database::new(":memory:")
            .await
            .expect("failed to create in-memory database");
        database
            .init_for_test(0)
            .await
            .expect("failed to run migrations");
        let service = MonolingualDictionaryService::with_base_url(
            &database,
            dir.path(),
            format!("http://127.0.0.1:{port}"),
        )
        .expect("failed to create service");
        (service, dir, database)
    }

    fn make_entry(year: i32, month: u32, day: u32) -> DictionaryEntry {
        DictionaryEntry {
            formats: "df,dic,dictorg,kobo,mobi,stardict".to_string(),
            updated: NaiveDate::from_ymd_opt(year, month, day).unwrap(),
            words: 1_381_375,
            name: Some("English".to_string()),
            name_loc: Some("English".to_string()),
        }
    }

    #[tokio::test]
    async fn test_get_installed_empty_when_no_dir() {
        let (service, _dir, _db) = create_test_service().await;
        let installed = service.get_installed_dictionaries().await.unwrap();
        assert!(installed.is_empty());
    }

    #[tokio::test]
    async fn test_get_installed_empty_when_dir_exists_but_empty() {
        let (service, dir, _db) = create_test_service().await;
        fs::create_dir_all(dir.path().join(READER_DICT_SUBDIR)).unwrap();
        let installed = service.get_installed_dictionaries().await.unwrap();
        assert!(installed.is_empty());
    }

    #[tokio::test]
    async fn test_get_installed_detects_dict_pair() {
        let (service, dir, _db) = create_test_service().await;
        let lang_dir = dir.path().join(READER_DICT_SUBDIR).join("en");
        fs::create_dir_all(&lang_dir).unwrap();
        fs::File::create(lang_dir.join("dict.index")).unwrap();
        fs::File::create(lang_dir.join("dict.dict")).unwrap();
        service
            .db
            .record_install("en", UnixTimestamp::now())
            .await
            .unwrap();

        let installed = service.get_installed_dictionaries().await.unwrap();
        assert_eq!(installed, vec!["en".to_string()]);
    }

    #[tokio::test]
    async fn test_get_installed_detects_dict_dz_pair() {
        let (service, dir, _db) = create_test_service().await;
        let lang_dir = dir.path().join(READER_DICT_SUBDIR).join("fr");
        fs::create_dir_all(&lang_dir).unwrap();
        fs::File::create(lang_dir.join("dict.index")).unwrap();
        fs::File::create(lang_dir.join("dict.dict.dz")).unwrap();
        service
            .db
            .record_install("fr", UnixTimestamp::now())
            .await
            .unwrap();

        let installed = service.get_installed_dictionaries().await.unwrap();
        assert_eq!(installed, vec!["fr".to_string()]);
    }

    #[tokio::test]
    async fn test_get_installed_ignores_complete_files_without_registry() {
        let (service, dir, _db) = create_test_service().await;
        let lang_dir = dir.path().join(READER_DICT_SUBDIR).join("en");
        fs::create_dir_all(&lang_dir).unwrap();
        fs::File::create(lang_dir.join("dict.index")).unwrap();
        fs::File::create(lang_dir.join("dict.dict")).unwrap();

        let installed = service.get_installed_dictionaries().await.unwrap();
        assert!(installed.is_empty());
    }

    #[tokio::test]
    async fn test_partial_extract_is_not_installed_and_does_not_block_dest() {
        let (service, dir, _db) = create_test_service().await;
        let staging = staging_dir(&dir.path().join(READER_DICT_SUBDIR), "en");
        fs::create_dir_all(&staging).unwrap();
        fs::File::create(staging.join("dict.index")).unwrap();

        assert!(
            service
                .get_installed_dictionaries()
                .await
                .unwrap()
                .is_empty()
        );

        let lang_dir = dir.path().join(READER_DICT_SUBDIR).join("en");
        fs::create_dir_all(&lang_dir).unwrap();
        fs::File::create(lang_dir.join("dict.index")).unwrap();
        fs::File::create(lang_dir.join("dict.dict")).unwrap();
        service
            .db
            .record_install("en", UnixTimestamp::now())
            .await
            .unwrap();

        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
        assert!(staging.exists());

        service.reconcile().await.unwrap();
        assert!(
            !staging.exists(),
            "incomplete staging must not block a later install"
        );
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
    }

    #[tokio::test]
    async fn test_reconcile_promotes_complete_staging_over_incomplete_dest() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let dest = root.join("en");
        let staging = staging_dir(&root, "en");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("dict.index"), b"old").unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("dict.index"), b"new").unwrap();
        fs::write(staging.join("dict.dict"), b"new").unwrap();

        service.reconcile().await.unwrap();

        assert!(!staging.exists());
        assert_eq!(fs::read(dest.join("dict.index")).unwrap(), b"new");
        assert!(has_dict_pair(&dest).await);
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
    }

    #[tokio::test]
    async fn test_reconcile_keeps_complete_dest_and_drops_complete_staging() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let dest = root.join("en");
        let staging = staging_dir(&root, "en");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("dict.index"), b"old").unwrap();
        fs::write(dest.join("dict.dict"), b"old").unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("dict.index"), b"new").unwrap();
        fs::write(staging.join("dict.dict"), b"new").unwrap();
        service
            .db
            .record_install("en", UnixTimestamp::now())
            .await
            .unwrap();

        service.reconcile().await.unwrap();

        assert!(!staging.exists());
        assert_eq!(fs::read(dest.join("dict.index")).unwrap(), b"old");
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
    }

    #[tokio::test]
    async fn test_reconcile_promotes_complete_staging_when_dest_missing() {
        let (service, dir, _db) = create_test_service().await;
        let staging = staging_dir(&dir.path().join(READER_DICT_SUBDIR), "en");
        fs::create_dir_all(&staging).unwrap();
        fs::File::create(staging.join("dict.index")).unwrap();
        fs::File::create(staging.join("dict.dict")).unwrap();

        assert!(
            service
                .get_installed_dictionaries()
                .await
                .unwrap()
                .is_empty()
        );
        service.reconcile().await.unwrap();
        assert!(!staging.exists());
        assert!(has_dict_pair(&dir.path().join(READER_DICT_SUBDIR).join("en")).await);
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
    }

    #[tokio::test]
    async fn test_reconcile_registers_complete_unrecorded_install() {
        let (service, dir, _db) = create_test_service().await;
        let lang_dir = dir.path().join(READER_DICT_SUBDIR).join("en");
        fs::create_dir_all(&lang_dir).unwrap();
        fs::File::create(lang_dir.join("dict.index")).unwrap();
        fs::File::create(lang_dir.join("dict.dict")).unwrap();

        assert!(
            service
                .get_installed_dictionaries()
                .await
                .unwrap()
                .is_empty()
        );
        service.reconcile().await.unwrap();
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
    }

    #[tokio::test]
    async fn test_reconcile_removes_abandoned_temps_without_accumulating() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);

        for _ in 0..2 {
            let staging = staging_dir(&root, "en");
            fs::create_dir_all(&staging).unwrap();
            fs::File::create(staging.join(DOWNLOAD_TMP_NAME)).unwrap();
            fs::File::create(staging.join("dict.index")).unwrap();
            service.reconcile().await.unwrap();
        }

        let leftover: Vec<_> = fs::read_dir(&root)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name())
            .collect();
        assert!(
            leftover.is_empty(),
            "expected no leftover staging or temp files, got {leftover:?}"
        );
        assert!(
            service
                .get_installed_dictionaries()
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn test_incomplete_extract_does_not_replace_installed_dest() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let dest = root.join("en");
        let staging = staging_dir(&root, "en");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("dict.index"), b"old").unwrap();
        fs::write(dest.join("dict.dict"), b"old").unwrap();
        service
            .db
            .record_install("en", UnixTimestamp::now())
            .await
            .unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("dict.index"), b"new").unwrap();

        let mut guard = cadmus_fs::RemovePathOnDrop::dir(staging.clone());
        let err = commit_extracted_dictionary(&dest, &staging, "en", &mut guard)
            .await
            .expect_err("incomplete extract must not publish");
        drop(guard);

        assert!(matches!(err, MonolingualError::Extraction(_)));
        assert_eq!(fs::read(dest.join("dict.index")).unwrap(), b"old");
        assert_eq!(fs::read(dest.join("dict.dict")).unwrap(), b"old");
        assert!(!replaced_dir(&root, "en").exists());
        assert!(!staging.exists());
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
    }

    #[tokio::test]
    async fn test_publish_replaces_existing_dest_and_keeps_aside() {
        let (_service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let dest = root.join("en");
        let staging = staging_dir(&root, "en");
        let aside = replaced_dir(&root, "en");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("dict.index"), b"old").unwrap();
        fs::write(dest.join("dict.dict"), b"old").unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("dict.index"), b"new").unwrap();
        fs::write(staging.join("dict.dict"), b"new").unwrap();

        let mut guard = cadmus_fs::RemovePathOnDrop::dir(staging.clone());
        let previous = publish_extracted_dictionary(&dest, &staging, "en", &mut guard)
            .await
            .unwrap();

        assert_eq!(fs::read(dest.join("dict.index")).unwrap(), b"new");
        assert_eq!(previous.as_ref(), Some(&aside));
        assert!(aside.exists());
        assert_eq!(fs::read(aside.join("dict.index")).unwrap(), b"old");
        assert!(!staging.exists());

        discard_replaced_aside(previous.as_ref()).await;
        assert!(!aside.exists());
    }

    #[tokio::test]
    async fn test_restore_previous_dest_after_failed_registry_write() {
        let (_service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let dest = root.join("en");
        let staging = staging_dir(&root, "en");
        let aside = replaced_dir(&root, "en");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("dict.index"), b"old").unwrap();
        fs::write(dest.join("dict.dict"), b"old").unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("dict.index"), b"new").unwrap();
        fs::write(staging.join("dict.dict"), b"new").unwrap();

        let mut guard = cadmus_fs::RemovePathOnDrop::dir(staging.clone());
        let previous = publish_extracted_dictionary(&dest, &staging, "en", &mut guard)
            .await
            .unwrap();
        restore_previous_dictionary_after_registry_failure(&dest, previous.as_ref())
            .await
            .unwrap();

        assert_eq!(fs::read(dest.join("dict.index")).unwrap(), b"old");
        assert_eq!(fs::read(dest.join("dict.dict")).unwrap(), b"old");
        assert!(!aside.exists());
        assert!(!staging.exists());
    }

    #[tokio::test]
    async fn test_reconcile_prefers_complete_staging_over_replaced_aside() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let staging = staging_dir(&root, "en");
        let aside = replaced_dir(&root, "en");
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("dict.index"), b"new").unwrap();
        fs::write(staging.join("dict.dict"), b"new").unwrap();
        fs::create_dir_all(&aside).unwrap();
        fs::write(aside.join("dict.index"), b"old").unwrap();
        fs::write(aside.join("dict.dict"), b"old").unwrap();

        service.reconcile().await.unwrap();

        let dest = root.join("en");
        assert_eq!(fs::read(dest.join("dict.index")).unwrap(), b"new");
        assert!(!staging.exists());
        assert!(!aside.exists());
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
    }

    #[tokio::test]
    async fn test_reconcile_discards_replaced_aside_when_not_registered() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let dest = root.join("en");
        let aside = replaced_dir(&root, "en");
        fs::create_dir_all(&aside).unwrap();
        fs::File::create(aside.join("dict.index")).unwrap();
        fs::File::create(aside.join("dict.dict")).unwrap();

        service.reconcile().await.unwrap();

        assert!(!aside.exists());
        assert!(!dest.exists());
        assert!(
            service
                .get_installed_dictionaries()
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn test_reconcile_restores_replaced_aside_when_registered_and_dest_missing() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let aside = replaced_dir(&root, "en");
        fs::create_dir_all(&aside).unwrap();
        fs::File::create(aside.join("dict.index")).unwrap();
        fs::File::create(aside.join("dict.dict")).unwrap();
        service
            .db
            .record_install("en", UnixTimestamp::now())
            .await
            .unwrap();

        service.reconcile().await.unwrap();

        assert!(!aside.exists());
        assert!(has_dict_pair(&root.join("en")).await);
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
    }

    #[tokio::test]
    async fn test_reconcile_restores_replaced_aside_over_incomplete_dest() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let dest = root.join("en");
        let aside = replaced_dir(&root, "en");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("dict.index"), b"incomplete").unwrap();
        fs::create_dir_all(&aside).unwrap();
        fs::write(aside.join("dict.index"), b"complete").unwrap();
        fs::write(aside.join("dict.dict"), b"complete").unwrap();
        service
            .db
            .record_install("en", UnixTimestamp::now())
            .await
            .unwrap();

        service.reconcile().await.unwrap();

        assert!(!aside.exists());
        assert_eq!(fs::read(dest.join("dict.index")).unwrap(), b"complete");
        assert!(has_dict_pair(&dest).await);
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
    }

    #[tokio::test]
    async fn test_reconcile_keeps_complete_dest_when_aside_leftover_and_update_pending() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let dest = root.join("en");
        let aside = replaced_dir(&root, "en");
        let old_version: UnixTimestamp = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().into();
        service
            .db
            .upsert_entry("en", &make_entry(2026, 4, 1))
            .await
            .unwrap();
        service.db.record_install("en", old_version).await.unwrap();
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("dict.index"), b"new").unwrap();
        fs::write(dest.join("dict.dict"), b"new").unwrap();
        fs::create_dir_all(&aside).unwrap();
        fs::write(aside.join("dict.index"), b"old").unwrap();
        fs::write(aside.join("dict.dict"), b"old").unwrap();

        assert!(service.is_update_available("en").await);
        service.reconcile().await.unwrap();

        assert!(!aside.exists());
        assert_eq!(fs::read(dest.join("dict.index")).unwrap(), b"new");
        assert!(
            service.is_update_available("en").await,
            "complete dest wins; leftover aside must not hide an update"
        );
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
    }

    #[tokio::test]
    async fn test_reconcile_promotes_staging_without_restamping_existing_install() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let dest = root.join("en");
        let staging = staging_dir(&root, "en");
        let old_version: UnixTimestamp = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().into();
        service
            .db
            .upsert_entry("en", &make_entry(2026, 4, 1))
            .await
            .unwrap();
        service.db.record_install("en", old_version).await.unwrap();
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("dict.index"), b"incomplete").unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("dict.index"), b"new").unwrap();
        fs::write(staging.join("dict.dict"), b"new").unwrap();

        assert!(service.is_update_available("en").await);
        service.reconcile().await.unwrap();

        assert!(!staging.exists());
        assert_eq!(fs::read(dest.join("dict.index")).unwrap(), b"new");
        assert!(
            service.is_update_available("en").await,
            "promoting staging must keep the existing installed_version"
        );
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
    }

    #[tokio::test]
    async fn test_reconcile_discards_aside_when_install_already_recorded() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let dest = root.join("en");
        let aside = replaced_dir(&root, "en");
        let version: UnixTimestamp = NaiveDate::from_ymd_opt(2026, 4, 1).unwrap().into();
        service
            .db
            .upsert_entry("en", &make_entry(2026, 4, 1))
            .await
            .unwrap();
        service.db.record_install("en", version).await.unwrap();
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("dict.index"), b"new").unwrap();
        fs::write(dest.join("dict.dict"), b"new").unwrap();
        fs::create_dir_all(&aside).unwrap();
        fs::write(aside.join("dict.index"), b"old").unwrap();
        fs::write(aside.join("dict.dict"), b"old").unwrap();

        assert!(!service.is_update_available("en").await);
        service.reconcile().await.unwrap();

        assert!(!aside.exists());
        assert_eq!(fs::read(dest.join("dict.index")).unwrap(), b"new");
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
    }

    #[test]
    fn test_staging_and_replaced_lang_reject_empty_names() {
        assert_eq!(staging_lang(".en.partial"), Some("en"));
        assert_eq!(replaced_lang(".en.replaced"), Some("en"));
        assert_eq!(staging_lang("..partial"), None);
        assert_eq!(replaced_lang("..replaced"), None);
        assert_eq!(staging_lang(".partial"), None);
        assert_eq!(replaced_lang(".replaced"), None);
    }

    #[tokio::test]
    async fn test_reconcile_ignores_empty_lang_staging_dir() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let empty_lang_staging = root.join("..partial");
        let keep = root.join("en");
        fs::create_dir_all(&empty_lang_staging).unwrap();
        fs::write(empty_lang_staging.join("dict.index"), b"x").unwrap();
        fs::write(empty_lang_staging.join("dict.dict"), b"x").unwrap();
        fs::create_dir_all(&keep).unwrap();
        fs::write(keep.join("dict.index"), b"en").unwrap();
        fs::write(keep.join("dict.dict"), b"en").unwrap();

        service.reconcile().await.unwrap();

        assert!(
            empty_lang_staging.exists(),
            "malformed empty-lang staging must not be treated as a language"
        );
        assert!(
            has_dict_pair(&keep).await,
            "existing language dirs must survive empty-lang staging"
        );
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
        assert!(root.exists());
    }

    #[tokio::test]
    async fn test_reconcile_ignores_dot_prefixed_dest_dir() {
        let (service, dir, _db) = create_test_service().await;
        let hidden = dir.path().join(READER_DICT_SUBDIR).join(".hidden");
        fs::create_dir_all(&hidden).unwrap();
        fs::write(hidden.join("dict.index"), b"x").unwrap();
        fs::write(hidden.join("dict.dict"), b"x").unwrap();

        service.reconcile().await.unwrap();

        assert!(hidden.exists());
        assert!(
            service
                .get_installed_dictionaries()
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn test_reconcile_restored_aside_keeps_existing_install_version() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let dest = root.join("en");
        let aside = replaced_dir(&root, "en");
        let old_version: UnixTimestamp = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap().into();
        service
            .db
            .upsert_entry("en", &make_entry(2026, 4, 1))
            .await
            .unwrap();
        service.db.record_install("en", old_version).await.unwrap();
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("dict.index"), b"incomplete").unwrap();
        fs::create_dir_all(&aside).unwrap();
        fs::write(aside.join("dict.index"), b"old").unwrap();
        fs::write(aside.join("dict.dict"), b"old").unwrap();

        assert!(service.is_update_available("en").await);
        service.reconcile().await.unwrap();

        assert!(!aside.exists());
        assert_eq!(fs::read(dest.join("dict.index")).unwrap(), b"old");
        assert!(
            service.is_update_available("en").await,
            "restoring aside must keep the older installed_version"
        );
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["en".to_string()]
        );
    }

    #[test]
    fn test_install_record_and_restore_error_includes_both_failures() {
        let err = MonolingualError::InstallRecordAndRestore {
            registry: "db locked".to_string(),
            restore: "permission denied".to_string(),
        };
        let message = err.to_string();
        assert!(
            message.contains("db locked") && message.contains("permission denied"),
            "combined error must keep both failures, got {message}"
        );
    }

    #[tokio::test]
    async fn test_restore_previous_fails_when_dest_cannot_be_removed() {
        let (_service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let dest = root.join("en");
        let aside = replaced_dir(&root, "en");
        fs::create_dir_all(&root).unwrap();
        fs::write(&dest, b"not-a-directory").unwrap();
        fs::create_dir_all(&aside).unwrap();
        fs::write(aside.join("dict.index"), b"old").unwrap();
        fs::write(aside.join("dict.dict"), b"old").unwrap();

        restore_previous_dictionary_after_registry_failure(&dest, Some(&aside))
            .await
            .expect_err("file dest must block restore");
        assert!(dest.is_file());
        assert!(aside.exists());
    }

    #[tokio::test]
    async fn test_reconcile_continues_after_staging_failure() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        fs::create_dir_all(&root).unwrap();

        let blocked_dest = root.join("en");
        fs::write(&blocked_dest, b"not-a-directory").unwrap();
        let blocked_staging = staging_dir(&root, "en");
        fs::create_dir_all(&blocked_staging).unwrap();
        fs::write(blocked_staging.join("dict.index"), b"new").unwrap();
        fs::write(blocked_staging.join("dict.dict"), b"new").unwrap();

        let ok_staging = staging_dir(&root, "fr");
        fs::create_dir_all(&ok_staging).unwrap();
        fs::write(ok_staging.join("dict.index"), b"fr").unwrap();
        fs::write(ok_staging.join("dict.dict"), b"fr").unwrap();

        let err = service
            .reconcile()
            .await
            .expect_err("blocked staging promotion must surface after other work");

        assert!(
            matches!(err, MonolingualError::ReconcileIncomplete { count: 1, .. }),
            "expected one aggregated failure, got {err:?}"
        );
        assert!(
            !ok_staging.exists(),
            "successful staging must still be promoted"
        );
        assert!(has_dict_pair(&root.join("fr")).await);
        assert_eq!(
            service.get_installed_dictionaries().await.unwrap(),
            vec!["fr".to_string()]
        );
        assert!(
            blocked_staging.exists(),
            "failed staging should remain for a later retry"
        );
    }

    #[tokio::test]
    async fn test_remove_installed_clears_dest_and_aside_so_reconcile_cannot_restore() {
        let (service, dir, _db) = create_test_service().await;
        let root = dir.path().join(READER_DICT_SUBDIR);
        let dest = root.join("en");
        let staging = staging_dir(&root, "en");
        let aside = replaced_dir(&root, "en");
        fs::create_dir_all(&dest).unwrap();
        fs::File::create(dest.join("dict.index")).unwrap();
        fs::File::create(dest.join("dict.dict")).unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::File::create(staging.join("dict.index")).unwrap();
        fs::File::create(staging.join("dict.dict")).unwrap();
        fs::create_dir_all(&aside).unwrap();
        fs::File::create(aside.join("dict.index")).unwrap();
        fs::File::create(aside.join("dict.dict")).unwrap();
        service
            .db
            .record_install("en", UnixTimestamp::now())
            .await
            .unwrap();

        service.remove_installed("en").await;
        service.reconcile().await.unwrap();

        assert!(!aside.exists());
        assert!(!staging.exists());
        assert!(!dest.exists());
        assert!(
            service
                .get_installed_dictionaries()
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn test_get_installed_ignores_index_without_dict() {
        let (service, dir, _db) = create_test_service().await;
        let lang_dir = dir.path().join(READER_DICT_SUBDIR).join("de");
        fs::create_dir_all(&lang_dir).unwrap();
        fs::File::create(lang_dir.join("dict.index")).unwrap();

        let installed = service.get_installed_dictionaries().await.unwrap();
        assert!(installed.is_empty());
    }

    #[tokio::test]
    async fn test_install_dictionary_extracts_zip_renamed() {
        let (_service, dir, _db) = create_test_service().await;

        let zip_bytes = make_test_zip(&[
            ("dictorg-en-en.index", b"index content"),
            ("dictorg-en-en.dict", b"dict content"),
        ]);

        let dest = dir.path().join(READER_DICT_SUBDIR).join("en");
        fs::create_dir_all(&dest).unwrap();
        let zip_path = dir.path().join("dict.zip");
        fs::write(&zip_path, &zip_bytes).unwrap();
        extract_zip_renamed(&zip_path, &dest, "en").await.unwrap();

        assert!(dest.join("Reader-Dict-en.index").exists());
        assert!(dest.join("Reader-Dict-en.dict").exists());
    }

    #[tokio::test]
    async fn test_extract_zip_renamed_rejects_crc_mismatch() {
        use async_zip::tokio::write::ZipFileWriter;
        use async_zip::{Compression, ZipEntryBuilder};

        let (_service, dir, _db) = create_test_service().await;
        let payload = b"CRC-MISMATCH-PAYLOAD-0123456789";
        let mut zip_bytes = Vec::new();
        {
            let mut writer = ZipFileWriter::with_tokio(&mut zip_bytes);
            let builder = ZipEntryBuilder::new("dictorg-en-en.index".into(), Compression::Stored);
            writer.write_entry_whole(builder, payload).await.unwrap();
            writer.close().await.unwrap();
        }
        let offset = zip_bytes
            .windows(payload.len())
            .position(|window| window == payload)
            .expect("payload present in stored entry");
        zip_bytes[offset] ^= 0xFF;

        let dest = dir.path().join(READER_DICT_SUBDIR).join("en");
        fs::create_dir_all(&dest).unwrap();
        let zip_path = dir.path().join("dict.zip");
        fs::write(&zip_path, &zip_bytes).unwrap();

        let error = extract_zip_renamed(&zip_path, &dest, "en")
            .await
            .expect_err("crc mismatch");
        let message = error.to_string();
        assert!(message.contains("CRC32 checksum mismatch"), "{message}");
    }

    fn make_test_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let cursor = Cursor::new(&mut buf);
            let mut zip = zip::ZipWriter::new(cursor);
            let options = zip::write::SimpleFileOptions::default();
            for (name, content) in entries {
                zip.start_file(*name, options).unwrap();
                zip.write_all(content).unwrap();
            }
            zip.finish().unwrap();
        }
        buf
    }

    #[tokio::test]
    async fn test_is_installing_false_initially() {
        let (service, _dir, _db) = create_test_service().await;
        assert!(!service.is_installing("en"));
    }

    #[tokio::test]
    async fn test_is_installing_true_while_pending() {
        let (service, _dir, _db) = create_test_service().await;
        service
            .pending_installs
            .lock()
            .unwrap()
            .insert("fr".to_string());
        assert!(service.is_installing("fr"));
        assert!(!service.is_installing("en"));
    }

    #[tokio::test]
    async fn test_try_begin_install_marks_pending_and_blocks_duplicate() {
        let (service, _dir, _db) = create_test_service().await;

        assert!(service.try_begin_install("en"));
        assert!(service.is_installing("en"));
        assert!(!service.try_begin_install("en"));
    }

    #[tokio::test]
    async fn test_pending_installs_recovers_from_poisoned_lock() {
        let (service, _dir, _db) = create_test_service().await;
        let service_clone = service.clone();

        let result = std::thread::spawn(move || {
            let _guard = service_clone.pending_installs.lock().unwrap();
            panic!("poison pending installs lock");
        })
        .join();

        assert!(result.is_err());
        assert!(service.try_begin_install("en"));
        assert!(service.is_installing("en"));
        service.finish_install("en");
        assert!(!service.is_installing("en"));
    }

    #[tokio::test]
    async fn test_is_installing_false_after_removal() {
        let (service, _dir, _db) = create_test_service().await;
        service
            .pending_installs
            .lock()
            .unwrap()
            .insert("en".to_string());
        service.pending_installs.lock().unwrap().remove("en");
        assert!(!service.is_installing("en"));
    }

    #[tokio::test]
    async fn test_concurrent_install_same_lang_returns_error() {
        let (service, _dir, _db) = create_test_service().await;
        service
            .pending_installs
            .lock()
            .unwrap()
            .insert("de".to_string());

        let entry = make_entry(2026, 4, 1);
        let err = service
            .install_dictionary("de", &entry, false, &mut |_, _| {})
            .await
            .expect_err("expected InstallationInProgress error");

        assert!(
            matches!(err, MonolingualError::InstallationInProgress(_)),
            "unexpected error variant: {err}"
        );
    }

    #[tokio::test]
    async fn test_pending_cleared_after_failed_install() {
        let (service, _dir, _db) = create_test_service_with_unavailable_archives().await;

        let entry = make_entry(2026, 4, 1);
        let result = service
            .install_dictionary("zz", &entry, false, &mut |_, _| {})
            .await;
        assert!(result.is_err(), "archive probe should fail with 404");
        assert!(!service.is_installing("zz"));
    }

    #[tokio::test]
    async fn test_reserved_install_clears_after_failed_install() {
        let (service, _dir, _db) = create_test_service_with_unavailable_archives().await;
        let entry = make_entry(2026, 4, 1);

        assert!(service.try_begin_install("zz"));

        let result = service
            .install_reserved_dictionary("zz", &entry, false, &mut |_, _| {}, None)
            .await;
        assert!(result.is_err(), "archive probe should fail with 404");
        assert!(!service.is_installing("zz"));
    }

    #[tokio::test]
    async fn test_is_installing_shared_across_clones() {
        let (service, _dir, _db) = create_test_service().await;
        let clone = service.clone();

        service
            .pending_installs
            .lock()
            .unwrap()
            .insert("ja".to_string());

        assert!(clone.is_installing("ja"));
    }

    #[tokio::test]
    async fn test_get_cached_available_dictionaries_empty_without_cache() {
        let (service, _dir, _db) = create_test_service().await;
        let dicts = service.get_cached_available_dictionaries().await.unwrap();
        assert!(dicts.is_empty());
    }

    #[tokio::test]
    async fn test_get_cached_available_dictionaries_returns_monolingual_entries() {
        let (service, _dir, _db) = create_test_service().await;

        let entry = make_entry(2026, 4, 1);
        service.db.upsert_entry("en", &entry).await.unwrap();
        service.db.upsert_entry("fr", &entry).await.unwrap();

        let dicts = service.get_cached_available_dictionaries().await.unwrap();
        assert_eq!(dicts.len(), 2);
        assert!(dicts.iter().any(|(lang, _)| lang == "en"));
        assert!(dicts.iter().any(|(lang, _)| lang == "fr"));
    }

    #[tokio::test]
    async fn test_get_entry_for_lang_returns_none_when_not_cached() {
        let (service, _dir, _db) = create_test_service().await;
        let result = service.get_entry_for_lang("en").await.unwrap();
        assert!(result.is_none());
    }

    #[tokio::test]
    async fn test_get_entry_for_lang_returns_entry_after_cache() {
        let (service, _dir, _db) = create_test_service().await;

        let entry = make_entry(2026, 4, 1);
        service.db.upsert_entry("en", &entry).await.unwrap();

        let result = service.get_entry_for_lang("en").await.unwrap();
        assert!(result.is_some());
        let fetched = result.unwrap();
        assert_eq!(fetched.words, 1_381_375);
        assert_eq!(
            fetched.updated,
            NaiveDate::from_ymd_opt(2026, 4, 1).unwrap()
        );
    }

    /// Downloads and installs the English dictionary from the live API, then
    /// verifies that at least one `.index` + `.dict`/`.dict.dz` pair is present.
    ///
    /// Run with: `cargo test -- --ignored`
    #[tokio::test]
    #[ignore = "requires network access to www.reader-dict.com"]
    async fn test_install_dictionary_live() {
        let (service, dir, _db) = create_test_service().await;

        let entry = service
            .get_available_dictionaries()
            .await
            .unwrap()
            .into_iter()
            .find(|(l, _)| l == "en")
            .map(|(_, e)| e)
            .expect("English dictionary should be available");

        service
            .install_dictionary("en", &entry, false, &mut |_, _| {})
            .await
            .expect("install_dictionary failed");

        let lang_dir = dir.path().join(READER_DICT_SUBDIR).join("en");
        assert!(
            lang_dir.exists(),
            "language directory should exist after install"
        );
        assert!(
            has_dict_pair(&lang_dir).await,
            "expected .index + .dict/.dict.dz pair in {lang_dir:?}"
        );

        let installed = service
            .get_installed_dictionaries()
            .await
            .expect("get_installed_dictionaries failed");
        assert!(
            installed.contains(&"en".to_string()),
            "expected 'en' in installed list, got {installed:?}"
        );
    }

    /// Requests an archive Reader-Dict does not publish and verifies the
    /// install fails and releases its reservation.
    ///
    /// Run with: `cargo test -- --ignored`
    #[tokio::test]
    #[ignore = "requires network access to www.reader-dict.com"]
    async fn test_install_unavailable_dictionary_live() {
        let (service, _dir, _db) = create_test_service().await;
        let entry = make_entry(2026, 4, 1);

        let result = service
            .install_dictionary("zz", &entry, false, &mut |_, _| {})
            .await;

        assert!(
            result.is_err(),
            "unpublished archive should fail to install"
        );
        assert!(!service.is_installing("zz"));
    }
}
