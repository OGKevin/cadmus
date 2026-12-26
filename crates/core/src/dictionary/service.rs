//! One install service shared by every dictionary source.
//!
//! Downloads are verified and unpacked into a staging folder. The previous
//! dictionary is moved aside and restored if recording the install fails. The
//! replace and registry step runs in its own task, so dropping the caller's
//! future cannot interrupt it halfway.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use super::archive;
use super::errors::DictionaryError;
use super::id::{DictionaryId, dictionary_id_from_relative_path, valid_manual_path};
use super::registry::{Db, InstalledRow, SourceRow};
use super::source::{
    CatalogueEntry, CheckOutcome, DictionaryKind, DictionarySource, DownloadSpec, Price, Source,
    SourceId, SourceLanguages, probe_size, valid_source_key,
};
use crate::db::Database;
use crate::db::types::UnixTimestamp;
use crate::fs::ensure_free_space;
use crate::helpers::IsHidden;
use crate::memory::BufferPath;
use cadmus_fs::{RemovePathOnDrop, RestorePathOnDrop};
use cadmus_http::CancelFlag;
use walkdir::WalkDir;

const STAGING_SUFFIX: &str = ".partial";
const REPLACED_SUFFIX: &str = ".replaced";
const DOWNLOAD_TMP_NAME: &str = ".download.tmp";
const EPOCH_VERSION: &str = "1970-01-01";

/// Progress reported while installing one dictionary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallProgress {
    Downloading { done: u64, total: u64 },
    Unpacking,
}

/// One way to download a catalogue entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallOption {
    pub etymologies: bool,
    pub size: Option<u64>,
}

/// An installed dictionary as shown to callers.
#[derive(Debug, Clone)]
pub struct InstalledDictionary {
    pub id: DictionaryId,
    pub source: Option<SourceId>,
    pub key: String,
    pub name: Option<String>,
    pub native_name: Option<String>,
    pub from_lang: Option<String>,
    pub to_lang: Option<String>,
    pub version: String,
    pub etymologies: bool,
    pub size_on_disk: u64,
    pub update_version: Option<String>,
}

/// The state of one source after a check.
#[derive(Debug, Clone)]
pub struct SourceState {
    pub source: SourceId,
    pub checked_at: Option<i64>,
    pub failure: Option<String>,
}

/// Dictionary catalogue, install and reconciliation service.
///
/// Clones share the set of IDs reserved by installs and deletes and the last
/// per-source failure.
#[derive(Clone, Debug)]
pub struct DictionaryService {
    db: Db,
    dict_dir: PathBuf,
    sources: Arc<BTreeMap<SourceId, Source>>,
    reserved: Arc<Mutex<HashSet<DictionaryId>>>,
    source_failures: Arc<Mutex<HashMap<SourceId, String>>>,
    #[cfg(test)]
    buffer_override: Option<BufferPath>,
    #[cfg(test)]
    replace_notify: Option<Arc<tokio::sync::Notify>>,
}

impl DictionaryService {
    /// Creates the service with every source.
    pub fn new(database: &Database, dict_dir: &Path) -> Result<Self, DictionaryError> {
        Self::with_sources(database, dict_dir, SourceId::open)
    }

    fn with_sources(
        database: &Database,
        dict_dir: &Path,
        open: impl Fn(SourceId) -> Result<Source, DictionaryError>,
    ) -> Result<Self, DictionaryError> {
        let sources = SourceId::ALL
            .into_iter()
            .map(|source| Ok((source, open(source)?)))
            .collect::<Result<_, DictionaryError>>()?;
        Ok(Self {
            db: Db::new(database),
            dict_dir: dict_dir.to_path_buf(),
            sources: Arc::new(sources),
            reserved: Arc::new(Mutex::new(HashSet::new())),
            source_failures: Arc::new(Mutex::new(HashMap::new())),
            #[cfg(test)]
            buffer_override: None,
            #[cfg(test)]
            replace_notify: None,
        })
    }

    /// Creates a service whose source requests go to loopback servers.
    #[cfg(test)]
    pub(crate) fn with_base_urls(
        database: &Database,
        dict_dir: &Path,
        reader_dict_url: Option<String>,
    ) -> Result<Self, DictionaryError> {
        Self::with_sources(database, dict_dir, |source| {
            reader_dict_url
                .as_deref()
                .map_or_else(|| source.open(), |url| source.open_at(url))
        })
    }

    #[cfg(test)]
    pub(crate) fn with_buffer_override(mut self, path: BufferPath) -> Self {
        self.buffer_override = Some(path);
        self
    }

    #[cfg(test)]
    pub(crate) fn with_replace_notify(mut self, notify: Arc<tokio::sync::Notify>) -> Self {
        self.replace_notify = Some(notify);
        self
    }

    /// Lists the download choices for a catalogue entry, asking the server for
    /// sizes the catalogue does not have.
    pub async fn install_options(
        &self,
        id: &DictionaryId,
    ) -> Result<Vec<InstallOption>, DictionaryError> {
        let DictionaryId::Source { source, key } = id else {
            return Err(DictionaryError::NotFound(id.to_string()));
        };
        if !valid_source_key(key) {
            return Err(DictionaryError::NotFound(id.to_string()));
        }
        let entry = self
            .db
            .catalogue_entry(*source, key)
            .await?
            .ok_or_else(|| DictionaryError::NotFound(id.to_string()))?;
        if source.info().paid {
            return Ok(vec![
                InstallOption {
                    etymologies: false,
                    size: None,
                },
                InstallOption {
                    etymologies: true,
                    size: None,
                },
            ]);
        }
        let Some(client) = self.sources.get(source) else {
            return Err(DictionaryError::NotFound(id.to_string()));
        };
        if !source.info().offers_etymologies {
            let spec = client.download(&entry, false);
            let size = probe_size(client.http(), &spec.url).await.ok();
            return Ok(vec![InstallOption {
                etymologies: false,
                size,
            }]);
        }
        let short = client.download(&entry, false);
        let full = client.download(&entry, true);
        let (short_size, full_size) = tokio::join!(
            probe_size(client.http(), &short.url),
            probe_size(client.http(), &full.url)
        );
        Ok(vec![
            InstallOption {
                etymologies: false,
                size: short_size.ok(),
            },
            InstallOption {
                etymologies: true,
                size: full_size.ok(),
            },
        ])
    }

    /// Lists every known catalogue entry without making a network request.
    pub async fn list_available(&self) -> Result<Vec<CatalogueEntry>, DictionaryError> {
        Ok(self.db.list_catalogue(None).await?)
    }

    /// Returns one known catalogue entry.
    pub async fn catalogue_entry(
        &self,
        source: SourceId,
        key: &str,
    ) -> Result<Option<CatalogueEntry>, DictionaryError> {
        self.db.catalogue_entry(source, key).await
    }

    /// Returns the last known prices without making a network request.
    pub async fn prices(&self) -> Result<HashMap<DictionaryKind, Price>, DictionaryError> {
        let mut prices = HashMap::new();
        for row in self.db.list_prices().await? {
            let kind = match row.kind.as_str() {
                "single" => DictionaryKind::Bilingual,
                "universal" => DictionaryKind::Universal,
                _ => continue,
            };
            let Ok(cents) = u32::try_from(row.cents) else {
                continue;
            };
            prices.insert(
                kind,
                Price {
                    cents,
                    currency: row.currency,
                },
            );
        }
        Ok(prices)
    }

    /// Lists installed dictionaries with their disk size and known update.
    pub async fn list_installed(&self) -> Result<Vec<InstalledDictionary>, DictionaryError> {
        let mut installed = Vec::new();
        let mut source_dirs = HashSet::new();
        for row in self.db.list_installed(None).await? {
            let dir = self.entry_dir(row.source, &row.key);
            if !has_dict_pair(&dir).await {
                continue;
            }
            source_dirs.insert(dir.clone());
            installed.push(installed_dictionary(row, dir_size(&dir).await));
        }
        installed.extend(self.manual_dictionaries(&source_dirs).await?);
        Ok(installed)
    }

    fn reserve(&self, id: &DictionaryId) -> Result<Reservation, DictionaryError> {
        if !self.reserved_ids().insert(id.clone()) {
            return Err(DictionaryError::AlreadyRunning(id.to_string()));
        }
        Ok(Reservation {
            ids: Arc::clone(&self.reserved),
            id: id.clone(),
        })
    }

    fn reserved_ids(&self) -> MutexGuard<'_, HashSet<DictionaryId>> {
        self.reserved.lock().unwrap_or_else(|poisoned| {
            tracing::warn!("Reserved dictionary IDs lock poisoned; continuing anyway");
            poisoned.into_inner()
        })
    }

    fn buffer_path(&self, archive_size: u64) -> BufferPath {
        #[cfg(test)]
        if let Some(path) = self.buffer_override {
            return path;
        }
        archive::download_buffer(archive_size)
    }

    fn notify_replace(&self) {
        #[cfg(test)]
        if let Some(notify) = &self.replace_notify {
            notify.notify_one();
        }
    }

    /// Checks all sources once.
    pub async fn refresh_sources(&self) -> Vec<SourceState> {
        let mut states = Vec::new();
        for source in SourceId::ALL {
            states.push(self.check_source(source).await);
        }
        states
    }

    /// Checks one source, keeping its old catalogue and reporting failures.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(source = %source)))]
    pub async fn check_source(&self, source: SourceId) -> SourceState {
        let row = match self.db.source_row(source).await {
            Ok(row) => row,
            Err(error) => {
                let failure = error.to_string();
                self.record_failure(source, &failure);
                return self.source_state(source, None, Some(failure));
            }
        };
        let validator = row.as_ref().and_then(|row| row.validator.as_deref());
        let Some(client) = self.sources.get(&source) else {
            let failure = format!("no client for source {source}");
            self.record_failure(source, &failure);
            return self.source_state(source, row, Some(failure));
        };

        let previous = row.as_ref().map(|row| row.checked_at);
        let checked = self
            .check_and_store(source, client, validator, previous)
            .await;

        match checked {
            Ok(now) => {
                self.source_failures().remove(&source);
                let row = SourceRow {
                    validator: validator.map(str::to_owned),
                    checked_at: now,
                };
                self.source_state(source, Some(row), None)
            }
            Err(error) => {
                let failure = error.to_string();
                self.record_failure(source, &failure);
                let row = self.db.source_row(source).await.ok().flatten().or(row);
                self.source_state(source, row, Some(failure))
            }
        }
    }

    /// Asks the source for everything it knows and stores what arrived.
    ///
    /// The check time moves only when every part succeeded, so a source whose
    /// prices failed is asked again the next time instead of a day later. A
    /// source that never had a complete check is stored with time zero.
    async fn check_and_store(
        &self,
        source: SourceId,
        client: &Source,
        validator: Option<&str>,
        previous: Option<UnixTimestamp>,
    ) -> Result<UnixTimestamp, DictionaryError> {
        let catalogue = client.check(validator).await?;
        let prices = client.prices().await;
        let now = UnixTimestamp::now();
        let checked_at = if prices.is_ok() {
            now
        } else {
            previous.unwrap_or(UnixTimestamp::from(0))
        };
        match catalogue {
            CheckOutcome::Unchanged => {
                self.db.touch_source(source, validator, checked_at).await?;
            }
            CheckOutcome::Changed { entries, validator } => {
                self.db
                    .replace_source_catalogue(source, validator.as_deref(), checked_at, &entries)
                    .await?;
            }
        }
        if let Some(prices) = prices? {
            self.db.replace_prices(&prices).await?;
        }
        Ok(now)
    }

    /// Returns the persisted check time and last failure of every source.
    pub async fn source_states(&self) -> Result<Vec<SourceState>, DictionaryError> {
        let failures = self.source_failures().clone();
        let mut states = Vec::new();
        for source in SourceId::ALL {
            let row = self.db.source_row(source).await?;
            states.push(self.source_state(source, row, failures.get(&source).cloned()));
        }
        Ok(states)
    }

    fn source_state(
        &self,
        source: SourceId,
        row: Option<SourceRow>,
        failure: Option<String>,
    ) -> SourceState {
        SourceState {
            source,
            checked_at: row
                .map(|row| i64::from(row.checked_at))
                .filter(|checked_at| *checked_at != 0),
            failure,
        }
    }

    fn source_failures(&self) -> MutexGuard<'_, HashMap<SourceId, String>> {
        self.source_failures.lock().unwrap_or_else(|poisoned| {
            tracing::warn!("Source failure lock poisoned; continuing anyway");
            poisoned.into_inner()
        })
    }

    fn record_failure(&self, source: SourceId, failure: &str) {
        self.source_failures().insert(source, failure.to_owned());
    }

    /// Installs a catalogue entry, replacing any installed version only after
    /// the new dictionary is complete.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, progress), fields(id = %id, etymologies = etymologies))
    )]
    pub async fn install<F>(
        &self,
        id: &DictionaryId,
        etymologies: bool,
        progress: &mut F,
        cancel: Option<&CancelFlag>,
    ) -> Result<(), DictionaryError>
    where
        F: FnMut(InstallProgress),
    {
        let (source, key) = source_key(id)?;
        if source.info().paid {
            return Err(DictionaryError::NotIncluded(id.to_string()));
        }
        let reservation = self.reserve(id)?;
        if !valid_source_key(key) {
            return Err(DictionaryError::NotFound(key.to_owned()));
        }
        let entry = self
            .db
            .catalogue_entry(source, key)
            .await?
            .ok_or_else(|| DictionaryError::NotFound(format!("{source}:{key}")))?;
        let client = self
            .sources
            .get(&source)
            .ok_or_else(|| DictionaryError::NotFound(format!("no client for source {source}")))?;
        if etymologies && !source.info().offers_etymologies {
            return Err(DictionaryError::NotFound(format!(
                "no etymologies for {source}:{key}"
            )));
        }

        let spec = client.download(&entry, etymologies);
        let archive_size = probe_size(client.http(), &spec.url).await?;
        tokio::fs::create_dir_all(&self.dict_dir).await?;
        ensure_free_space(&self.dict_dir, archive_size).await?;

        let root = self.source_dir(source);
        tokio::fs::create_dir_all(&root).await?;
        let staging = staging_dir(&root, key);
        if tokio::fs::try_exists(&staging).await? {
            tokio::fs::remove_dir_all(&staging).await?;
        }
        tokio::fs::create_dir_all(&staging).await?;
        let staging_guard = RemovePathOnDrop::dir(staging.clone());
        let file_stem = spec.file_stem.clone();

        let buffer = self.buffer_path(archive_size);
        let archive = match buffer {
            BufferPath::InMemory => {
                let bytes = self
                    .download_bytes(client, &spec, archive_size, progress, cancel)
                    .await?;
                DownloadedArchive::Memory(bytes)
            }
            BufferPath::Stream => {
                let path = staging.join(DOWNLOAD_TMP_NAME);
                self.download_file(client, &spec, archive_size, &path, progress, cancel)
                    .await?;
                DownloadedArchive::File(path)
            }
        };

        let (archive, unpacked_size) = match archive {
            DownloadedArchive::Memory(bytes) => {
                let size = archive::zip_unpacked_size_bytes(&bytes, &file_stem).await?;
                (DownloadedArchive::Memory(bytes), size)
            }
            DownloadedArchive::File(path) => {
                let size = archive::zip_unpacked_size_file(&path, &file_stem).await?;
                (DownloadedArchive::File(path), size)
            }
        };
        ensure_free_space(&self.dict_dir, unpacked_size).await?;
        progress(InstallProgress::Unpacking);

        let staging_for_task = staging.clone();
        let temp_to_remove = match &archive {
            DownloadedArchive::File(path) => Some(path.clone()),
            DownloadedArchive::Memory(_) => None,
        };
        let unpack_flag = cancel.cloned().unwrap_or_else(CancelFlag::new);
        let mut cancel_on_drop = CancelOnDrop::new(unpack_flag.clone());
        let flag_for_task = unpack_flag.clone();
        let staged = StagedInstall {
            folder: staging_guard,
            _reservation: reservation,
        };
        let staged = crate::runtime::spawn(async move {
            let cancel_ref = Some(&flag_for_task);
            let result = match archive {
                DownloadedArchive::Memory(bytes) => {
                    archive::unpack_zip_bytes(bytes, &staging_for_task, &file_stem, cancel_ref)
                        .await
                }
                DownloadedArchive::File(path) => {
                    archive::unpack_zip_file(&path, &staging_for_task, &file_stem, cancel_ref).await
                }
            };
            result.map(|()| staged)
        })
        .await
        .map_err(|error| DictionaryError::Storage(error.to_string()))??;
        cancel_on_drop.disarm();

        if let Some(path) = temp_to_remove
            && let Err(error) = tokio::fs::remove_file(&path).await
            && error.kind() != tokio::io::ErrorKind::NotFound
        {
            return Err(error.into());
        }

        if cancel.is_some_and(|cancel| !cancel.try_commit()) {
            return Err(DictionaryError::Cancelled);
        }

        let key_owned = key.to_owned();
        let db = self.db.clone();
        let commit = CommitInstall {
            source,
            key: key_owned,
            version: entry.version.clone(),
            etymologies,
            dest: self.entry_dir(source, key),
            staging,
        };
        self.notify_replace();
        crate::runtime::spawn(commit_install(db, commit, staged))
            .await
            .map_err(|error| DictionaryError::Storage(error.to_string()))?
    }

    async fn download_bytes<F>(
        &self,
        client: &Source,
        spec: &DownloadSpec,
        archive_size: u64,
        progress: &mut F,
        cancel: Option<&CancelFlag>,
    ) -> Result<Vec<u8>, DictionaryError>
    where
        F: FnMut(InstallProgress),
    {
        let http = client.http();
        http.download_to_vec(
            &spec.url,
            Some(archive_size),
            |url| http.get(url),
            &mut |done, total| progress(InstallProgress::Downloading { done, total }),
            cancel,
        )
        .await
        .map_err(Into::into)
    }

    async fn download_file<F>(
        &self,
        client: &Source,
        spec: &DownloadSpec,
        archive_size: u64,
        path: &Path,
        progress: &mut F,
        cancel: Option<&CancelFlag>,
    ) -> Result<(), DictionaryError>
    where
        F: FnMut(InstallProgress),
    {
        let http = client.http();
        http.download(
            &spec.url,
            Some(archive_size),
            path,
            |url| http.get(url),
            &mut |done, total| progress(InstallProgress::Downloading { done, total }),
            cancel,
        )
        .await
        .map_err(Into::into)
    }

    /// Removes an installed dictionary and leftover install trees.
    pub async fn delete(&self, id: &DictionaryId) -> Result<(), DictionaryError> {
        let _reservation = self.reserve(id)?;
        match id {
            DictionaryId::Source { .. } => {
                let (source, key) = source_key(id)?;
                if self.db.installed_row(source, key).await?.is_some() {
                    let root = self.source_dir(source);
                    for path in [
                        replaced_dir(&root, key),
                        staging_dir(&root, key),
                        self.entry_dir(source, key),
                    ] {
                        if tokio::fs::try_exists(&path).await?
                            && let Err(error) = tokio::fs::remove_dir_all(&path).await
                        {
                            return Err(error.into());
                        }
                    }
                    self.db.remove_installed(source, key).await?;
                    return Ok(());
                }
                self.delete_unregistered(id).await
            }
            DictionaryId::Manual { .. } => self.delete_unregistered(id).await,
        }
    }

    async fn unregistered_pairs(
        &self,
        registered_dirs: &HashSet<PathBuf>,
    ) -> Result<Vec<(String, DictionaryId, u64)>, DictionaryError> {
        let root = self.dict_dir.clone();
        let registered = registered_dirs.clone();
        let pairs = crate::runtime::spawn_blocking(move || {
            let mut pairs = Vec::new();
            for entry in WalkDir::new(&root)
                .min_depth(1)
                .into_iter()
                .filter_entry(|entry| !entry.is_hidden())
                .filter_map(Result::ok)
            {
                let path = entry.path();
                if !entry.file_type().is_file() {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let Some(stem) = name.strip_suffix(".index") else {
                    continue;
                };
                let sizes = ["index", "dict", "dict.dz"].map(|extension| {
                    std::fs::metadata(path.with_file_name(format!("{stem}.{extension}")))
                        .ok()
                        .filter(std::fs::Metadata::is_file)
                        .map(|metadata| metadata.len())
                });
                if sizes[1].is_none() && sizes[2].is_none() {
                    continue;
                }
                if registered.contains(path.parent().unwrap_or(&root)) {
                    continue;
                }
                let Ok(relative) = path.strip_prefix(&root) else {
                    continue;
                };
                let id = dictionary_id_from_relative_path(relative);
                let mut without_extension = relative.to_path_buf();
                without_extension.set_extension("");
                pairs.push((
                    without_extension.to_string_lossy().into_owned(),
                    id,
                    sizes.into_iter().flatten().sum::<u64>(),
                ));
            }
            pairs.sort_by(|left, right| left.1.cmp(&right.1));
            pairs
        })
        .await
        .map_err(|error| DictionaryError::Storage(error.to_string()))?;
        Ok(pairs)
    }

    async fn manual_dictionaries(
        &self,
        registered_dirs: &HashSet<PathBuf>,
    ) -> Result<Vec<InstalledDictionary>, DictionaryError> {
        Ok(self
            .unregistered_pairs(registered_dirs)
            .await?
            .into_iter()
            .map(|(_, id, size_on_disk)| InstalledDictionary {
                id,
                source: None,
                key: String::new(),
                name: None,
                native_name: None,
                from_lang: None,
                to_lang: None,
                version: String::new(),
                etymologies: false,
                size_on_disk,
                update_version: None,
            })
            .collect())
    }

    async fn delete_unregistered(&self, id: &DictionaryId) -> Result<(), DictionaryError> {
        if let DictionaryId::Manual { path } = id
            && !valid_manual_path(path)
        {
            return Err(DictionaryError::NotFound(id.to_string()));
        }
        let mut registered = HashSet::new();
        for row in self.db.list_installed(None).await? {
            registered.insert(self.entry_dir(row.source, &row.key));
        }
        let pairs: Vec<String> = self
            .unregistered_pairs(&registered)
            .await?
            .into_iter()
            .filter(|(_, pair_id, _)| pair_id == id)
            .map(|(relative, _, _)| relative)
            .collect();
        if pairs.is_empty() {
            return Err(DictionaryError::NotFound(id.to_string()));
        }

        for relative in pairs {
            for extension in [".index", ".dict", ".dict.dz"] {
                let path = self.dict_dir.join(format!("{relative}{extension}"));
                if tokio::fs::try_exists(&path).await? {
                    tokio::fs::remove_file(&path).await?;
                }
            }
            let base = self.dict_dir.join(&relative);
            let label = super::upload::label_path_for_relative(&self.dict_dir, &relative);
            if tokio::fs::try_exists(&label).await? {
                tokio::fs::remove_file(&label).await?;
            }

            let mut dir = base.parent();
            while let Some(current) = dir {
                if current == self.dict_dir {
                    break;
                }
                let mut entries = tokio::fs::read_dir(current).await?;
                if entries.next_entry().await?.is_some() {
                    break;
                }
                tokio::fs::remove_dir(current).await?;
                dir = current.parent();
            }
        }
        Ok(())
    }

    fn source_dir(&self, source: SourceId) -> PathBuf {
        self.dict_dir.join(source.info().folder)
    }

    fn entry_dir(&self, source: SourceId, key: &str) -> PathBuf {
        self.source_dir(source).join(key)
    }

    #[cfg(test)]
    async fn reconcile(&self) -> Result<(), DictionaryError> {
        reconcile_all(&self.db, &self.dict_dir).await
    }

    #[cfg(test)]
    pub(crate) async fn seed_catalogue_for_test(
        &self,
        entries: &[CatalogueEntry],
    ) -> Result<(), DictionaryError> {
        for source in SourceId::ALL {
            let source_entries: Vec<CatalogueEntry> = entries
                .iter()
                .filter(|entry| entry.source == source)
                .cloned()
                .collect();
            if !source_entries.is_empty() {
                self.db
                    .replace_source_catalogue(source, None, UnixTimestamp::now(), &source_entries)
                    .await?;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) async fn seed_prices_for_test(
        &self,
        prices: &[(DictionaryKind, Price)],
    ) -> Result<(), DictionaryError> {
        let mut rows = HashMap::new();
        for (kind, price) in prices {
            let stored = match kind {
                DictionaryKind::Bilingual => "single",
                DictionaryKind::Universal => "universal",
                DictionaryKind::Monolingual => continue,
            };
            rows.insert(stored.to_owned(), price.clone());
        }
        self.db.replace_prices(&rows).await?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) async fn seed_installed_for_test(
        &self,
        source: SourceId,
        key: &str,
        version: &str,
        etymologies: bool,
    ) -> Result<PathBuf, DictionaryError> {
        let dest = self.entry_dir(source, key);
        tokio::fs::create_dir_all(&dest).await?;
        tokio::fs::write(dest.join("seed.index"), b"index").await?;
        tokio::fs::write(dest.join("seed.dict"), b"dict").await?;
        self.db
            .record_install(source, key, version, etymologies, UnixTimestamp::now())
            .await?;
        Ok(dest)
    }
}

enum DownloadedArchive {
    Memory(Vec<u8>),
    File(PathBuf),
}

struct CommitInstall {
    source: SourceId,
    key: String,
    version: String,
    etymologies: bool,
    dest: PathBuf,
    staging: PathBuf,
}

/// Holds one ID reserved by an install or a delete until dropped.
struct Reservation {
    ids: Arc<Mutex<HashSet<DictionaryId>>>,
    id: DictionaryId,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.ids
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&self.id);
    }
}

/// Field order matters: the folder must be gone before the ID is released to a new operation.
struct StagedInstall {
    folder: RemovePathOnDrop,
    _reservation: Reservation,
}

struct CancelOnDrop {
    flag: Option<CancelFlag>,
}

impl CancelOnDrop {
    fn new(flag: CancelFlag) -> Self {
        Self { flag: Some(flag) }
    }

    fn disarm(&mut self) {
        self.flag = None;
    }
}

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        if let Some(flag) = self.flag.take() {
            flag.request_cancel();
        }
    }
}

fn source_key(id: &DictionaryId) -> Result<(SourceId, &str), DictionaryError> {
    match id {
        DictionaryId::Source { source, key } if valid_source_key(key) => Ok((*source, key)),
        _ => Err(DictionaryError::NotFound(id.to_string())),
    }
}

fn installed_dictionary(row: InstalledRow, size_on_disk: u64) -> InstalledDictionary {
    let update_version = row
        .catalogue_version
        .filter(|version| version != &row.version);
    let id = DictionaryId::Source {
        source: row.source,
        key: row.key.clone(),
    };
    let (from_lang, to_lang) = match (row.source.info().languages)(&row.key) {
        Some(SourceLanguages::Pair { from, to }) => (Some(from), Some(to)),
        Some(SourceLanguages::Universal { to }) => (Some("all".to_owned()), Some(to)),
        None => (row.from_lang, row.to_lang),
    };
    InstalledDictionary {
        id,
        source: Some(row.source),
        key: row.key,
        name: row.name,
        native_name: row.native_name,
        from_lang,
        to_lang,
        version: row.version,
        etymologies: row.etymologies,
        size_on_disk,
        update_version,
    }
}

async fn commit_install(
    db: Db,
    commit: CommitInstall,
    mut staged: StagedInstall,
) -> Result<(), DictionaryError> {
    let CommitInstall {
        source,
        key,
        version,
        etymologies,
        dest,
        staging,
    } = commit;
    let previous = publish_extracted_dictionary(&dest, &staging, &key, &mut staged.folder).await?;
    if let Err(registry) = db
        .record_install(source, &key, &version, etymologies, UnixTimestamp::now())
        .await
    {
        if let Err(restore) =
            restore_previous_dictionary_after_registry_failure(&dest, previous.as_ref()).await
        {
            return Err(DictionaryError::InstallRecordAndRestore {
                registry: registry.to_string(),
                restore: restore.to_string(),
            });
        }
        return Err(registry.into());
    }
    discard_replaced_aside(previous.as_ref()).await;
    Ok(())
}

async fn publish_extracted_dictionary(
    dest: &Path,
    staging: &Path,
    key: &str,
    staging_guard: &mut RemovePathOnDrop,
) -> Result<Option<PathBuf>, DictionaryError> {
    let aside = dest
        .parent()
        .map(|root| replaced_dir(root, key))
        .unwrap_or_else(|| dest.with_file_name(format!(".{key}{REPLACED_SUFFIX}")));
    if tokio::fs::try_exists(&aside).await? {
        tokio::fs::remove_dir_all(&aside).await?;
    }

    let mut restore = None;
    let mut previous = None;
    if tokio::fs::try_exists(dest).await? {
        tokio::fs::rename(dest, &aside).await?;
        restore = Some(RestorePathOnDrop::new(aside.clone(), dest.to_path_buf()));
        previous = Some(aside);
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
) -> Result<(), DictionaryError> {
    if tokio::fs::try_exists(dest).await? {
        tokio::fs::remove_dir_all(dest).await?;
    }
    if let Some(aside) = previous {
        tokio::fs::rename(aside, dest).await?;
    }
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

/// Registers complete disk installs and cleans up abandoned install trees.
/// A crash after unpacking but before the swap leaves the complete staging
/// tree promoted on the next start and registered without etymologies. That
/// is accepted: the dictionary is usable and still shows an update when the
/// catalogue has a newer version.
pub(crate) async fn reconcile_installed_dictionaries(
    database: &Database,
    dict_dir: &Path,
) -> Result<(), DictionaryError> {
    reconcile_all(&Db::new(database), dict_dir).await
}

async fn reconcile_all(db: &Db, dict_dir: &Path) -> Result<(), DictionaryError> {
    let mut failures = Vec::new();
    if let Err(error) = super::upload::reconcile_upload_staging(dict_dir).await {
        failures.push(("uploads", error));
    }
    for source in SourceId::ALL {
        if let Err(error) =
            reconcile_source_tree(db, &dict_dir.join(source.info().folder), source).await
        {
            failures.push((source.as_str(), error));
        }
    }
    if failures.is_empty() {
        return Ok(());
    }
    let count = failures.len();
    let summary = failures
        .iter()
        .map(|(source, error)| format!("{source}: {error}"))
        .collect::<Vec<_>>()
        .join("; ");
    Err(DictionaryError::ReconcileIncomplete { count, summary })
}

async fn reconcile_source_tree(
    db: &Db,
    root: &Path,
    source: SourceId,
) -> Result<(), DictionaryError> {
    if !tokio::fs::try_exists(root).await.unwrap_or(false) {
        return Ok(());
    }

    let mut registered: HashSet<String> = db.registered_keys(source).await?.into_iter().collect();
    let mut stagings = Vec::new();
    let mut replaced = Vec::new();
    let mut dests = Vec::new();
    let mut entries = tokio::fs::read_dir(root).await?;
    while let Some(entry) = cadmus_fs::next_dir_entry(&mut entries).await {
        let file_type = entry.file_type().await?;
        let path = entry.path();
        let Some(name) = path
            .file_name()
            .and_then(|name| name.to_str())
            .map(ToOwned::to_owned)
        else {
            continue;
        };
        if let Some(key) = staging_key(&name).map(str::to_owned) {
            stagings.push((path, key));
        } else if let Some(key) = replaced_key(&name).map(str::to_owned) {
            replaced.push((path, key));
        } else if !name.starts_with('.') && file_type.is_dir() {
            dests.push((path, name));
        }
    }

    let mut failures = Vec::new();
    for (path, key) in stagings {
        if let Err(error) =
            reconcile_staging_dir(db, root, &path, &key, source, &mut registered).await
        {
            failures.push(format!("{key}: {error}"));
        }
    }
    for (path, key) in replaced {
        if let Err(error) = reconcile_replaced_dir(root, &path, &key, &registered).await {
            failures.push(format!("{key}: {error}"));
        }
    }
    for (path, key) in dests {
        if has_dict_pair(&path).await
            && registered.insert(key.clone())
            && let Err(error) = register_complete_install(db, source, &key).await
        {
            registered.remove(&key);
            failures.push(format!("{key}: {error}"));
        }
    }

    if failures.is_empty() {
        return Ok(());
    }
    Err(DictionaryError::ReconcileIncomplete {
        count: failures.len(),
        summary: failures.join("; "),
    })
}

async fn reconcile_staging_dir(
    db: &Db,
    root: &Path,
    staging: &Path,
    key: &str,
    source: SourceId,
    registered: &mut HashSet<String>,
) -> Result<(), DictionaryError> {
    let dest = root.join(key);
    if has_dict_pair(staging).await && !has_dict_pair(&dest).await {
        if tokio::fs::try_exists(&dest).await? {
            tokio::fs::remove_dir_all(&dest).await?;
        }
        tokio::fs::rename(staging, &dest).await?;
        if !registered.contains(key) {
            register_complete_install(db, source, key).await?;
            registered.insert(key.to_owned());
        }
        return Ok(());
    }
    if let Err(error) = tokio::fs::remove_dir_all(staging).await
        && error.kind() != tokio::io::ErrorKind::NotFound
    {
        tracing::warn!(
            path = %staging.display(),
            error = %error,
            "failed to remove abandoned dictionary staging directory"
        );
    }
    Ok(())
}

async fn reconcile_replaced_dir(
    root: &Path,
    replaced: &Path,
    key: &str,
    registered: &HashSet<String>,
) -> Result<(), DictionaryError> {
    let dest = root.join(key);
    if has_dict_pair(&dest).await || !has_dict_pair(replaced).await || !registered.contains(key) {
        discard_replaced_tree(replaced).await;
        return Ok(());
    }
    if tokio::fs::try_exists(&dest).await? {
        tokio::fs::remove_dir_all(&dest).await?;
    }
    tokio::fs::rename(replaced, &dest).await?;
    Ok(())
}

async fn discard_replaced_tree(path: &Path) {
    if let Err(error) = tokio::fs::remove_dir_all(path).await
        && error.kind() != tokio::io::ErrorKind::NotFound
    {
        tracing::warn!(
            path = %path.display(),
            error = %error,
            "failed to remove leftover replaced dictionary directory"
        );
    }
}

async fn register_complete_install(
    db: &Db,
    source: SourceId,
    key: &str,
) -> Result<(), DictionaryError> {
    let version = match db.catalogue_entry(source, key).await? {
        Some(entry) => entry.version,
        None => EPOCH_VERSION.to_owned(),
    };
    db.record_install(source, key, &version, false, UnixTimestamp::now())
        .await?;
    Ok(())
}

fn staging_dir(root: &Path, key: &str) -> PathBuf {
    root.join(format!(".{key}{STAGING_SUFFIX}"))
}

fn replaced_dir(root: &Path, key: &str) -> PathBuf {
    root.join(format!(".{key}{REPLACED_SUFFIX}"))
}

fn staging_key(name: &str) -> Option<&str> {
    name.strip_prefix('.')?
        .strip_suffix(STAGING_SUFFIX)
        .filter(|key| !key.is_empty())
}

fn replaced_key(name: &str) -> Option<&str> {
    name.strip_prefix('.')?
        .strip_suffix(REPLACED_SUFFIX)
        .filter(|key| !key.is_empty())
}

async fn has_dict_pair(dir: &Path) -> bool {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return false;
    };
    while let Some(entry) = cadmus_fs::next_dir_entry(&mut entries).await {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(stem) = name.strip_suffix(".index") else {
            continue;
        };
        if tokio::fs::try_exists(&dir.join(format!("{stem}.dict")))
            .await
            .unwrap_or(false)
            || tokio::fs::try_exists(&dir.join(format!("{stem}.dict.dz")))
                .await
                .unwrap_or(false)
        {
            return true;
        }
    }
    false
}

async fn dir_size(dir: &Path) -> u64 {
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else {
        return 0;
    };
    let mut total = 0u64;
    while let Some(entry) = cadmus_fs::next_dir_entry(&mut entries).await {
        if let Ok(metadata) = entry.metadata().await
            && metadata.is_file()
        {
            total = total.saturating_add(metadata.len());
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;

    async fn test_service() -> (DictionaryService, tempfile::TempDir, Database) {
        crate::crypto::init_crypto_provider();
        let dir = tempfile::TempDir::new().expect("temp dir");
        let mut database = Database::new(":memory:").await.expect("database");
        database.init_for_test(0).await.expect("migrations");
        let service = DictionaryService::new(&database, dir.path()).expect("service");
        (service, dir, database)
    }

    fn id(source: SourceId, key: &str) -> DictionaryId {
        DictionaryId::Source {
            source,
            key: key.to_owned(),
        }
    }

    #[test]
    fn staging_and_replaced_keys_reject_empty_names() {
        assert_eq!(staging_key(".en.partial"), Some("en"));
        assert_eq!(replaced_key(".deu-eng.replaced"), Some("deu-eng"));
        assert_eq!(staging_key("..partial"), None);
        assert_eq!(replaced_key("..replaced"), None);
        assert_eq!(staging_key(".partial"), None);
        assert_eq!(replaced_key(".replaced"), None);
    }

    #[tokio::test]
    async fn list_installed_is_empty_without_dictionaries() {
        let (service, _dir, _db) = test_service().await;
        assert!(service.list_installed().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn check_failure_keeps_the_previous_catalogue_and_reports_it() {
        let base_url = spawn_server(|_, _| Reply {
            status: "500 Internal Server Error",
            headers: Vec::new(),
            body: Vec::new(),
        })
        .await;
        let (service, _dir, _db) = service_for_reader(base_url).await;
        let entry = CatalogueEntry {
            source: SourceId::ReaderDictMonolingual,
            key: "fr".to_owned(),
            from_lang: "fr".to_owned(),
            to_lang: "fr".to_owned(),
            name: None,
            native_name: None,
            words: 10,
            version: "2026-01-01".to_owned(),
            released: Some(0),
        };
        service
            .db
            .replace_source_catalogue(
                SourceId::ReaderDictMonolingual,
                Some("\"v1\""),
                UnixTimestamp::from(1_700_000_000),
                &[entry],
            )
            .await
            .expect("catalogue");

        let state = service.check_source(SourceId::ReaderDictMonolingual).await;
        assert!(state.failure.is_some());
        assert_eq!(state.checked_at, Some(1_700_000_000));
        assert_eq!(
            service
                .list_available()
                .await
                .unwrap()
                .iter()
                .filter(|entry| entry.source == SourceId::ReaderDictMonolingual)
                .count(),
            1
        );
        let states = service.source_states().await.unwrap();
        assert!(states.iter().any(
            |state| state.source == SourceId::ReaderDictMonolingual && state.failure.is_some()
        ));
    }

    const PAID_CATALOGUE: &str = r#"{
        "en": {
            "en": {"formats": "dictorg", "updated": "2026-04-01", "words": 10, "name": "English"},
            "fr": {"formats": "dictorg", "updated": "2026-04-01", "words": 20, "name": "English - French"}
        },
        "all": {
            "fr": {"formats": "dictorg", "updated": "2026-04-01", "words": 40, "name": "Universal"}
        }
    }"#;

    #[tokio::test]
    async fn paid_check_stores_known_prices_and_ignores_unknown_types() {
        let base_url = spawn_server(|_, request| {
            if request.starts_with("GET /api/v1/prices") {
                return Reply::ok(
                    br#"{"currency":"EUR","prices":{"single":499,"universal":1999,"bundle":799,"bundle-xxl":2499}}"#
                        .to_vec(),
                );
            }
            Reply::ok(PAID_CATALOGUE.as_bytes().to_vec())
        })
        .await;
        let (service, _dir, _db) = service_for_reader(base_url).await;

        let state = service.check_source(SourceId::ReaderDictPaid).await;
        assert!(state.failure.is_none(), "{:?}", state.failure);
        let prices = service.prices().await.expect("prices");
        assert_eq!(prices.len(), 2);
        assert_eq!(
            prices[&DictionaryKind::Bilingual],
            Price {
                cents: 499,
                currency: "EUR".to_owned(),
            }
        );
        assert_eq!(
            prices[&DictionaryKind::Universal],
            Price {
                cents: 1999,
                currency: "EUR".to_owned(),
            }
        );
        let available = service.list_available().await.expect("catalogue");
        assert_eq!(
            available
                .iter()
                .filter(|entry| entry.source == SourceId::ReaderDictPaid)
                .map(|entry| entry.key.as_str())
                .collect::<Vec<_>>(),
            ["all-fr", "en-fr"]
        );
    }

    #[tokio::test]
    async fn failed_prices_store_the_catalogue_and_keep_old_prices() {
        let base_url = spawn_server(|_, request| {
            if request.starts_with("GET /api/v1/prices") {
                return Reply {
                    status: "500 Internal Server Error",
                    headers: Vec::new(),
                    body: Vec::new(),
                };
            }
            Reply::ok(PAID_CATALOGUE.as_bytes().to_vec())
        })
        .await;
        let (service, _dir, _db) = service_for_reader(base_url).await;
        service
            .seed_prices_for_test(&[(
                DictionaryKind::Bilingual,
                Price {
                    cents: 400,
                    currency: "EUR".to_owned(),
                },
            )])
            .await
            .expect("seed prices");

        let state = service.check_source(SourceId::ReaderDictPaid).await;
        assert!(state.failure.is_some());
        assert_eq!(state.checked_at, None, "an incomplete check is due again");
        let prices = service.prices().await.expect("prices");
        assert_eq!(prices[&DictionaryKind::Bilingual].cents, 400);
        assert!(!prices.contains_key(&DictionaryKind::Universal));
        let available = service.list_available().await.expect("catalogue");
        assert_eq!(
            available
                .iter()
                .filter(|entry| entry.source == SourceId::ReaderDictPaid)
                .map(|entry| entry.key.as_str())
                .collect::<Vec<_>>(),
            ["all-fr", "en-fr"]
        );
    }

    #[tokio::test]
    async fn install_of_a_paid_dictionary_is_refused_without_a_request() {
        let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let requests_for_server = Arc::clone(&requests);
        let base_url = spawn_server(move |_, _| {
            requests_for_server.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Reply::ok(Vec::new())
        })
        .await;
        let (service, _dir, _db) = service_for_reader(base_url).await;
        seed(
            &service,
            CatalogueEntry {
                source: SourceId::ReaderDictPaid,
                key: "es-fr".to_owned(),
                from_lang: "es".to_owned(),
                to_lang: "fr".to_owned(),
                name: None,
                native_name: None,
                words: 10,
                version: "2026-04-01".to_owned(),
                released: Some(0),
            },
        )
        .await;

        let error = service
            .install(
                &id(SourceId::ReaderDictPaid, "es-fr"),
                false,
                &mut |_| {},
                None,
            )
            .await
            .expect_err("paid install must be refused");
        assert!(matches!(error, DictionaryError::NotIncluded(_)));
        let options = service
            .install_options(&id(SourceId::ReaderDictPaid, "es-fr"))
            .await
            .expect("options");
        assert_eq!(options.len(), 2);
        assert!(options.iter().all(|option| option.size.is_none()));
        assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn reconcile_promotes_staging_for_both_sources() {
        let (service, dir, _db) = test_service().await;
        for source in SourceId::ALL {
            let root = dir.path().join(source.info().folder);
            let staging = staging_dir(&root, "test-key");
            std::fs::create_dir_all(&staging).unwrap();
            std::fs::write(staging.join("dict.index"), b"new").unwrap();
            std::fs::write(staging.join("dict.dict"), b"new").unwrap();

            service.reconcile().await.expect("reconcile");
            let dest = root.join("test-key");
            assert!(!staging.exists());
            assert_eq!(std::fs::read(dest.join("dict.index")).unwrap(), b"new");
            assert!(
                service
                    .db
                    .installed_row(source, "test-key")
                    .await
                    .unwrap()
                    .is_some()
            );
        }
    }

    #[tokio::test]
    async fn reconcile_restores_replaced_aside_for_both_sources() {
        let (service, dir, _db) = test_service().await;
        for source in SourceId::ALL {
            let root = dir.path().join(source.info().folder);
            let aside = replaced_dir(&root, "test-key");
            std::fs::create_dir_all(&aside).unwrap();
            std::fs::write(aside.join("dict.index"), b"old").unwrap();
            std::fs::write(aside.join("dict.dict"), b"old").unwrap();
            service
                .db
                .record_install(
                    source,
                    "test-key",
                    EPOCH_VERSION,
                    false,
                    UnixTimestamp::now(),
                )
                .await
                .unwrap();

            service.reconcile().await.expect("reconcile");
            let dest = root.join("test-key");
            assert!(!aside.exists());
            assert_eq!(std::fs::read(dest.join("dict.index")).unwrap(), b"old");
            assert!(has_dict_pair(&dest).await);
        }
    }

    #[tokio::test]
    async fn delete_clears_dest_staging_and_aside() {
        let (service, dir, _db) = test_service().await;
        let root = dir
            .path()
            .join(SourceId::ReaderDictMonolingual.info().folder);
        let dest = root.join("fr");
        let staging = staging_dir(&root, "fr");
        let aside = replaced_dir(&root, "fr");
        for path in [&dest, &staging, &aside] {
            std::fs::create_dir_all(path).unwrap();
            std::fs::write(path.join("dict.index"), b"x").unwrap();
            std::fs::write(path.join("dict.dict"), b"x").unwrap();
        }
        service
            .db
            .record_install(
                SourceId::ReaderDictMonolingual,
                "fr",
                "2026-01-01",
                false,
                UnixTimestamp::now(),
            )
            .await
            .unwrap();

        service
            .delete(&id(SourceId::ReaderDictMonolingual, "fr"))
            .await
            .expect("delete");
        service.reconcile().await.expect("reconcile");
        assert!(!dest.exists());
        assert!(!staging.exists());
        assert!(!aside.exists());
        assert!(service.list_installed().await.unwrap().is_empty());
    }

    use crate::dictionary::test_support::{
        Reply, ranged_reply, spawn_delayed_server, spawn_server,
    };
    use std::io::Write as _;
    use std::time::Duration as TestDuration;

    fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(&mut bytes));
            let options = zip::write::SimpleFileOptions::default();
            for (name, content) in entries {
                zip.start_file(*name, options).expect("zip entry");
                zip.write_all(content).expect("zip content");
            }
            zip.finish().expect("finish zip");
        }
        bytes
    }

    fn reader_entry(key: &str, version: &str) -> CatalogueEntry {
        CatalogueEntry {
            source: SourceId::ReaderDictMonolingual,
            key: key.to_owned(),
            from_lang: key.to_owned(),
            to_lang: key.to_owned(),
            name: None,
            native_name: None,
            words: 100,
            version: version.to_owned(),
            released: Some(0),
        }
    }

    async fn service_for_reader(url: String) -> (DictionaryService, tempfile::TempDir, Database) {
        crate::crypto::init_crypto_provider();
        let dir = tempfile::TempDir::new().expect("temp dir");
        let mut database = Database::new(":memory:").await.expect("database");
        database.init_for_test(0).await.expect("migrations");
        let service =
            DictionaryService::with_base_urls(&database, dir.path(), Some(url)).expect("service");
        (service, dir, database)
    }

    async fn seed(service: &DictionaryService, entry: CatalogueEntry) {
        service
            .db
            .replace_source_catalogue(
                entry.source,
                None,
                UnixTimestamp::now(),
                std::slice::from_ref(&entry),
            )
            .await
            .expect("seed catalogue");
    }

    async fn seed_installed(
        service: &DictionaryService,
        dir: &std::path::Path,
        source: SourceId,
        key: &str,
        version: &str,
        etymologies: bool,
    ) {
        let dest = dir.join(source.info().folder).join(key);
        std::fs::create_dir_all(&dest).expect("installed dir");
        std::fs::write(dest.join("old.index"), b"old").expect("old index");
        std::fs::write(dest.join("old.dict"), b"old").expect("old dict");
        service
            .db
            .record_install(source, key, version, etymologies, UnixTimestamp::now())
            .await
            .expect("seed installed");
    }

    fn files_below(dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
        fn walk(dir: &std::path::Path, prefix: &str, out: &mut Vec<(String, Vec<u8>)>) {
            let Ok(entries) = std::fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let name = format!("{prefix}{}", path.file_name().unwrap().to_string_lossy());
                if path.is_dir() {
                    walk(&path, &format!("{name}/"), out);
                } else {
                    out.push((name, std::fs::read(&path).expect("file bytes")));
                }
            }
        }
        let mut out = Vec::new();
        walk(dir, "", &mut out);
        out.sort_by(|left, right| left.0.cmp(&right.0));
        out
    }

    #[tokio::test]
    async fn memory_and_disk_paths_install_identical_files_without_an_archive() {
        let archive = zip_bytes(&[
            ("dictorg-fr-fr.index", b"new-index"),
            ("dictorg-fr-fr.dict", b"new-dict"),
        ]);
        let base_url = spawn_server({
            let archive = archive.clone();
            move |method, request| ranged_reply(archive.clone(), method, request)
        })
        .await;

        let mut results = Vec::new();
        for buffer in [BufferPath::InMemory, BufferPath::Stream] {
            let (service, dir, _db) = service_for_reader(base_url.clone()).await;
            let service = service.with_buffer_override(buffer);
            seed(&service, reader_entry("fr", "2026-04-01")).await;
            service
                .install(
                    &id(SourceId::ReaderDictMonolingual, "fr"),
                    false,
                    &mut |_| {},
                    None,
                )
                .await
                .expect("install");

            let dest = dir.path().join("reader-dict").join("fr");
            assert_eq!(
                std::fs::read(dest.join("Reader-Dict-fr.index")).unwrap(),
                b"new-index"
            );
            assert_eq!(
                std::fs::read(dest.join("Reader-Dict-fr.dict")).unwrap(),
                b"new-dict"
            );
            let files = files_below(dir.path());
            assert!(
                files
                    .iter()
                    .all(|(name, _)| !name.ends_with(".zip") && !name.contains("download.tmp")),
                "archive files must not remain: {files:?}"
            );
            results.push(files);
        }

        assert_eq!(results[0], results[1]);
    }

    #[tokio::test]
    async fn update_keeps_etymologies() {
        let archive = zip_bytes(&[
            ("dictorg-fr-fr.index", b"new-index"),
            ("dictorg-fr-fr.dict", b"new-dict"),
        ]);
        let base_url =
            spawn_server(move |method, request| ranged_reply(archive.clone(), method, request))
                .await;
        let (service, dir, _db) = service_for_reader(base_url).await;
        seed(&service, reader_entry("fr", "2026-04-01")).await;
        seed_installed(
            &service,
            dir.path(),
            SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            true,
        )
        .await;

        service
            .install(
                &id(SourceId::ReaderDictMonolingual, "fr"),
                true,
                &mut |_| {},
                None,
            )
            .await
            .expect("update");

        let installed = service.list_installed().await.expect("list");
        assert_eq!(installed[0].version, "2026-04-01");
        assert!(installed[0].etymologies);
    }

    #[tokio::test]
    async fn cancel_during_download_keeps_the_old_version() {
        let archive = zip_bytes(&[
            ("dictorg-fr-fr.index", b"new-index"),
            ("dictorg-fr-fr.dict", b"new-dict"),
        ]);
        let base_url = spawn_delayed_server(
            {
                let archive = archive.clone();
                move |method, request| ranged_reply(archive.clone(), method, request)
            },
            TestDuration::from_millis(300),
        )
        .await;
        let (service, dir, _db) = service_for_reader(base_url).await;
        seed(&service, reader_entry("fr", "2026-04-01")).await;
        seed_installed(
            &service,
            dir.path(),
            SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            false,
        )
        .await;

        let flag = Arc::new(CancelFlag::new());
        let task_service = service.clone();
        let task_flag = Arc::clone(&flag);
        let task = tokio::spawn(async move {
            task_service
                .install(
                    &id(SourceId::ReaderDictMonolingual, "fr"),
                    false,
                    &mut |_| {},
                    Some(&task_flag),
                )
                .await
        });
        tokio::time::sleep(TestDuration::from_millis(50)).await;
        flag.request_cancel();
        let result = task.await.expect("task joined");
        assert!(matches!(result, Err(DictionaryError::Cancelled)));

        let installed = service.list_installed().await.expect("list");
        assert_eq!(installed[0].version, "2026-01-01");
        assert_eq!(
            std::fs::read(dir.path().join("reader-dict/fr/old.index")).unwrap(),
            b"old"
        );
        assert!(!dir.path().join("reader-dict/.fr.partial").exists());
    }

    #[tokio::test]
    async fn cancel_during_unpacking_keeps_the_old_version() {
        let archive = zip_bytes(&[
            ("dictorg-fr-fr.index", b"new-index"),
            ("dictorg-fr-fr.dict", b"new-dict"),
        ]);
        let base_url = spawn_server({
            let archive = archive.clone();
            move |method, request| ranged_reply(archive.clone(), method, request)
        })
        .await;
        let (service, dir, _db) = service_for_reader(base_url).await;
        seed(&service, reader_entry("fr", "2026-04-01")).await;
        seed_installed(
            &service,
            dir.path(),
            SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            false,
        )
        .await;

        let flag = Arc::new(CancelFlag::new());
        let progress_flag = Arc::clone(&flag);
        let mut progress = move |event| {
            if event == InstallProgress::Unpacking {
                progress_flag.request_cancel();
            }
        };
        let result = service
            .install(
                &id(SourceId::ReaderDictMonolingual, "fr"),
                false,
                &mut progress,
                Some(&flag),
            )
            .await;
        assert!(matches!(result, Err(DictionaryError::Cancelled)));

        let installed = service.list_installed().await.expect("list");
        assert_eq!(installed[0].version, "2026-01-01");
        assert_eq!(
            std::fs::read(dir.path().join("reader-dict/fr/old.index")).unwrap(),
            b"old"
        );
        assert!(!dir.path().join("reader-dict/.fr.partial").exists());
    }

    #[tokio::test]
    async fn insufficient_space_writes_no_dictionary_file() {
        let archive = zip_bytes(&[
            ("dictorg-fr-fr.index", b"index"),
            ("dictorg-fr-fr.dict", b"dict"),
        ]);
        let base_url = spawn_server({
            let huge = u64::MAX / 4;
            move |method, request| {
                if method == "HEAD" {
                    return Reply {
                        status: "206 Partial Content",
                        headers: vec![("Content-Range".to_owned(), format!("bytes 0-0/{huge}"))],
                        body: Vec::new(),
                    };
                }
                ranged_reply(archive.clone(), method, request)
            }
        })
        .await;
        let (service, dir, _db) = service_for_reader(base_url).await;
        seed(&service, reader_entry("fr", "2026-04-01")).await;

        let error = service
            .install(
                &id(SourceId::ReaderDictMonolingual, "fr"),
                false,
                &mut |_| {},
                None,
            )
            .await
            .expect_err("space check");
        assert!(matches!(error, DictionaryError::InsufficientSpace { .. }));
        assert!(files_below(dir.path()).is_empty());
    }

    #[tokio::test]
    async fn failed_catalogue_get_keeps_the_previous_validator() {
        let base_url = spawn_server(|method, _| {
            if method == "HEAD" {
                return Reply {
                    status: "200 OK",
                    headers: Vec::new(),
                    body: Vec::new(),
                };
            }
            Reply {
                status: "500 Internal Server Error",
                headers: Vec::new(),
                body: Vec::new(),
            }
        })
        .await;
        let (service, _dir, _db) = service_for_reader(base_url).await;
        let old_validator = "Mon, 01 Dec 2025 12:00:00 GMT";
        let old_time = UnixTimestamp::from(1_700_000_000);
        seed(&service, reader_entry("fr", "2026-01-01")).await;
        service
            .db
            .touch_source(
                SourceId::ReaderDictMonolingual,
                Some(old_validator),
                old_time,
            )
            .await
            .expect("source row");

        let state = service.check_source(SourceId::ReaderDictMonolingual).await;
        assert!(state.failure.is_some());
        assert_eq!(state.checked_at, Some(1_700_000_000));
        let row = service
            .db
            .source_row(SourceId::ReaderDictMonolingual)
            .await
            .expect("source row")
            .expect("still present");
        assert_eq!(row.validator.as_deref(), Some(old_validator));
        assert_eq!(row.checked_at, old_time);
        assert_eq!(
            service
                .list_available()
                .await
                .unwrap()
                .into_iter()
                .find(|entry| entry.source == SourceId::ReaderDictMonolingual)
                .expect("catalogue")
                .version,
            "2026-01-01"
        );
    }

    #[tokio::test]
    async fn reconcile_keeps_complete_dest_and_drops_incomplete_staging() {
        let (service, dir, _db) = test_service().await;
        for source in SourceId::ALL {
            let root = dir.path().join(source.info().folder);
            let dest = root.join("test-key");
            let staging = staging_dir(&root, "test-key");
            std::fs::create_dir_all(&dest).unwrap();
            std::fs::write(dest.join("dict.index"), b"old").unwrap();
            std::fs::write(dest.join("dict.dict"), b"old").unwrap();
            std::fs::create_dir_all(&staging).unwrap();
            std::fs::write(staging.join("dict.index"), b"partial").unwrap();
            seed_installed(&service, dir.path(), source, "test-key", "1.0", false).await;

            service.reconcile().await.expect("reconcile");
            assert!(!staging.exists());
            assert_eq!(std::fs::read(dest.join("dict.index")).unwrap(), b"old");
        }
    }

    #[tokio::test]
    async fn reconcile_promotes_complete_staging_over_incomplete_dest() {
        let (service, dir, _db) = test_service().await;
        for source in SourceId::ALL {
            let root = dir.path().join(source.info().folder);
            let dest = root.join("test-key");
            let staging = staging_dir(&root, "test-key");
            std::fs::create_dir_all(&dest).unwrap();
            std::fs::write(dest.join("dict.index"), b"partial").unwrap();
            std::fs::create_dir_all(&staging).unwrap();
            std::fs::write(staging.join("dict.index"), b"new").unwrap();
            std::fs::write(staging.join("dict.dict"), b"new").unwrap();

            service.reconcile().await.expect("reconcile");
            assert!(!staging.exists());
            assert_eq!(std::fs::read(dest.join("dict.index")).unwrap(), b"new");
            assert!(
                service
                    .db
                    .installed_row(source, "test-key")
                    .await
                    .unwrap()
                    .is_some()
            );
        }
    }

    #[tokio::test]
    async fn reconcile_registers_a_complete_unrecorded_install() {
        let (service, dir, _db) = test_service().await;
        for source in SourceId::ALL {
            let dest = dir.path().join(source.info().folder).join("test-key");
            std::fs::create_dir_all(&dest).unwrap();
            std::fs::write(dest.join("dict.index"), b"x").unwrap();
            std::fs::write(dest.join("dict.dict"), b"x").unwrap();

            service.reconcile().await.expect("reconcile");
            let row = service
                .db
                .installed_row(source, "test-key")
                .await
                .unwrap()
                .expect("registered");
            assert_eq!(row.version, EPOCH_VERSION);
        }
    }

    #[tokio::test]
    async fn reconcile_removes_abandoned_temp_trees() {
        let (service, dir, _db) = test_service().await;
        for source in SourceId::ALL {
            let root = dir.path().join(source.info().folder);
            let staging = staging_dir(&root, "test-key");
            std::fs::create_dir_all(&staging).unwrap();
            std::fs::write(staging.join(DOWNLOAD_TMP_NAME), b"partial").unwrap();

            service.reconcile().await.expect("reconcile");
            assert!(!staging.exists());
        }
    }

    #[tokio::test]
    async fn reconcile_prefers_complete_staging_over_replaced_aside() {
        let (service, dir, _db) = test_service().await;
        for source in SourceId::ALL {
            let root = dir.path().join(source.info().folder);
            let staging = staging_dir(&root, "test-key");
            let aside = replaced_dir(&root, "test-key");
            for (dir, content) in [(&staging, "new"), (&aside, "old")] {
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(dir.join("dict.index"), content).unwrap();
                std::fs::write(dir.join("dict.dict"), content).unwrap();
            }

            service.reconcile().await.expect("reconcile");
            let dest = root.join("test-key");
            assert_eq!(std::fs::read(dest.join("dict.index")).unwrap(), b"new");
            assert!(!staging.exists());
            assert!(!aside.exists());
        }
    }

    #[tokio::test]
    async fn reconcile_discards_aside_when_install_is_already_recorded() {
        let (service, dir, _db) = test_service().await;
        for source in SourceId::ALL {
            let root = dir.path().join(source.info().folder);
            let dest = root.join("test-key");
            let aside = replaced_dir(&root, "test-key");
            std::fs::create_dir_all(&dest).unwrap();
            std::fs::write(dest.join("dict.index"), b"new").unwrap();
            std::fs::write(dest.join("dict.dict"), b"new").unwrap();
            std::fs::create_dir_all(&aside).unwrap();
            std::fs::write(aside.join("dict.index"), b"old").unwrap();
            std::fs::write(aside.join("dict.dict"), b"old").unwrap();
            seed_installed(&service, dir.path(), source, "test-key", "1.0", true).await;

            service.reconcile().await.expect("reconcile");
            assert!(!aside.exists());
            assert_eq!(std::fs::read(dest.join("dict.index")).unwrap(), b"new");
            assert!(
                service
                    .db
                    .installed_row(source, "test-key")
                    .await
                    .unwrap()
                    .unwrap()
                    .etymologies
            );
        }
    }

    #[tokio::test]
    async fn publish_restores_previous_dictionary_after_registry_failure() {
        let (_service, dir, _db) = test_service().await;
        let root = dir
            .path()
            .join(SourceId::ReaderDictMonolingual.info().folder);
        let dest = root.join("fr");
        let staging = staging_dir(&root, "fr");
        let aside = replaced_dir(&root, "fr");
        for (dir, content) in [(&dest, "old"), (&staging, "new")] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("dict.index"), content).unwrap();
            std::fs::write(dir.join("dict.dict"), content).unwrap();
        }

        let mut guard = RemovePathOnDrop::dir(staging.clone());
        let previous = publish_extracted_dictionary(&dest, &staging, "fr", &mut guard)
            .await
            .expect("publish");
        assert_eq!(previous.as_deref(), Some(aside.as_path()));
        assert_eq!(std::fs::read(dest.join("dict.index")).unwrap(), b"new");

        restore_previous_dictionary_after_registry_failure(&dest, previous.as_ref())
            .await
            .expect("restore");
        assert_eq!(std::fs::read(dest.join("dict.index")).unwrap(), b"old");
        assert!(!aside.exists());
    }

    #[tokio::test]
    async fn reconcile_restores_aside_over_incomplete_dest() {
        let (service, dir, _db) = test_service().await;
        for source in SourceId::ALL {
            let root = dir.path().join(source.info().folder);
            let dest = root.join("test-key");
            let aside = replaced_dir(&root, "test-key");
            std::fs::create_dir_all(&dest).unwrap();
            std::fs::write(dest.join("dict.index"), b"partial").unwrap();
            std::fs::create_dir_all(&aside).unwrap();
            std::fs::write(aside.join("dict.index"), b"old").unwrap();
            std::fs::write(aside.join("dict.dict"), b"old").unwrap();
            service
                .db
                .record_install(source, "test-key", "1.0", false, UnixTimestamp::now())
                .await
                .unwrap();

            service.reconcile().await.expect("reconcile");
            assert!(!aside.exists());
            assert_eq!(std::fs::read(dest.join("dict.index")).unwrap(), b"old");
            assert!(has_dict_pair(&dest).await);
        }
    }

    #[tokio::test]
    async fn reconcile_ignores_malformed_keys_and_hidden_destinations() {
        let (service, dir, _db) = test_service().await;
        for source in SourceId::ALL {
            let root = dir.path().join(source.info().folder);
            let malformed = staging_dir(&root, "");
            let hidden = root.join(".hidden");
            for dir in [&malformed, &hidden] {
                std::fs::create_dir_all(dir).unwrap();
                std::fs::write(dir.join("dict.index"), b"x").unwrap();
                std::fs::write(dir.join("dict.dict"), b"x").unwrap();
            }

            service.reconcile().await.expect("reconcile");
            assert!(malformed.exists());
            assert!(hidden.exists());
            assert!(service.list_installed().await.unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn reconcile_continues_after_a_failed_staging_promotion() {
        let (service, dir, _db) = test_service().await;
        let root = dir
            .path()
            .join(SourceId::ReaderDictMonolingual.info().folder);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("blocked"), b"not a directory").unwrap();
        let blocked = staging_dir(&root, "blocked");
        std::fs::create_dir_all(&blocked).unwrap();
        std::fs::write(blocked.join("dict.index"), b"x").unwrap();
        std::fs::write(blocked.join("dict.dict"), b"x").unwrap();
        let good = staging_dir(&root, "good");
        std::fs::create_dir_all(&good).unwrap();
        std::fs::write(good.join("dict.index"), b"x").unwrap();
        std::fs::write(good.join("dict.dict"), b"x").unwrap();

        let error = service.reconcile().await.expect_err("one failure");
        assert!(matches!(
            error,
            DictionaryError::ReconcileIncomplete { count: 1, .. }
        ));
        assert!(!good.exists());
        assert!(has_dict_pair(&root.join("good")).await);
        assert!(blocked.exists());
    }

    #[tokio::test]
    async fn crafted_ids_are_rejected_by_install_and_delete() {
        let (service, _dir, _db) = test_service().await;
        let crafted = DictionaryId::Source {
            source: SourceId::ReaderDictMonolingual,
            key: "../..".to_owned(),
        };
        assert!(matches!(
            service.install(&crafted, false, &mut |_| {}, None).await,
            Err(DictionaryError::NotFound(_))
        ));
        assert!(matches!(
            service.delete(&crafted).await,
            Err(DictionaryError::NotFound(_))
        ));
        let manual = DictionaryId::Manual {
            path: "../etc/passwd".to_owned(),
        };
        assert!(matches!(
            service.delete(&manual).await,
            Err(DictionaryError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn unregistered_source_pair_is_listed_and_deleted_alone() {
        let (service, dir, _db) = test_service().await;
        let dest = dir.path().join("reader-dict/fr");
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("dict.index"), b"x").unwrap();
        std::fs::write(dest.join("dict.dict"), b"xy").unwrap();
        std::fs::write(dest.join("notes.txt"), b"keep").unwrap();

        let listed = service
            .list_installed()
            .await
            .expect("list")
            .into_iter()
            .find(|entry| entry.id == id(SourceId::ReaderDictMonolingual, "fr"))
            .expect("listed unregistered pair");
        assert_eq!(listed.source, None);
        assert_eq!(listed.size_on_disk, 3);

        service.delete(&listed.id).await.expect("delete listed");

        assert!(!dest.join("dict.index").exists());
        assert!(!dest.join("dict.dict").exists());
        assert_eq!(std::fs::read(dest.join("notes.txt")).unwrap(), b"keep");
        assert!(matches!(
            service.delete(&listed.id).await,
            Err(DictionaryError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn reserved_id_blocks_delete_and_install_until_released() {
        let (service, _dir, _db) = test_service().await;
        let target = id(SourceId::ReaderDictMonolingual, "fr");
        let reservation = service.reserve(&target).expect("reserve");

        assert!(matches!(
            service.delete(&target).await,
            Err(DictionaryError::AlreadyRunning(_))
        ));
        assert!(matches!(
            service.install(&target, false, &mut |_| {}, None).await,
            Err(DictionaryError::AlreadyRunning(_))
        ));

        drop(reservation);
        assert!(matches!(
            service.delete(&target).await,
            Err(DictionaryError::NotFound(_))
        ));
        assert!(!service.reserved_ids().contains(&target));
    }

    #[tokio::test]
    async fn nested_pairs_are_listed_and_deleted_separately() {
        let (service, dir, _db) = test_service().await;
        let a = dir.path().join("reader-dict/fr/custom/a");
        let b = dir.path().join("reader-dict/fr/other/b");
        for base in [&a, &b] {
            std::fs::create_dir_all(base.parent().unwrap()).unwrap();
            std::fs::write(base.with_extension("index"), b"x").unwrap();
            std::fs::write(base.with_extension("dict"), b"xy").unwrap();
        }
        let id_a = DictionaryId::Manual {
            path: "reader-dict/fr/custom/a".to_owned(),
        };
        let id_b = DictionaryId::Manual {
            path: "reader-dict/fr/other/b".to_owned(),
        };

        let listed = service.list_installed().await.expect("list");
        assert!(listed.iter().any(|entry| entry.id == id_a));
        assert!(listed.iter().any(|entry| entry.id == id_b));

        service.delete(&id_a).await.expect("delete a");
        assert!(!a.with_extension("index").exists());
        assert!(!a.with_extension("dict").exists());
        assert!(!a.parent().unwrap().exists());
        assert!(b.with_extension("index").exists());
        assert!(b.with_extension("dict").exists());
    }

    #[tokio::test]
    async fn manual_dictionary_is_listed_and_deleted_beside_its_neighbours() {
        let (service, dir, _db) = test_service().await;
        let folder = dir.path().join("mydicts");
        std::fs::create_dir_all(&folder).unwrap();
        for (name, content) in [("spanish", "es"), ("other", "ot")] {
            std::fs::write(folder.join(format!("{name}.index")), content).unwrap();
            std::fs::write(folder.join(format!("{name}.dict")), content).unwrap();
        }
        std::fs::write(folder.join("notes.txt"), b"keep").unwrap();

        let installed = service.list_installed().await.expect("list");
        let manual = installed
            .iter()
            .find(|entry| {
                entry.id
                    == DictionaryId::Manual {
                        path: "mydicts/spanish".to_owned(),
                    }
            })
            .expect("manual dictionary");
        assert_eq!(manual.source, None);
        assert_eq!(manual.from_lang, None);
        assert_eq!(manual.size_on_disk, 4);

        service
            .delete(&DictionaryId::Manual {
                path: "mydicts/spanish".to_owned(),
            })
            .await
            .expect("delete manual");

        assert!(!folder.join("spanish.index").exists());
        assert!(!folder.join("spanish.dict").exists());
        assert!(folder.join("other.index").exists());
        assert!(folder.join("other.dict").exists());
        assert!(folder.join("notes.txt").exists());
        assert!(folder.exists());
        assert!(dir.path().exists());

        assert!(matches!(
            service
                .delete(&DictionaryId::Manual {
                    path: "mydicts/spanish".to_owned(),
                })
                .await,
            Err(DictionaryError::NotFound(_))
        ));
    }

    #[tokio::test]
    async fn source_languages_are_known_without_a_catalogue() {
        let (service, dir, _db) = test_service().await;
        seed_installed(
            &service,
            dir.path(),
            SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            false,
        )
        .await;
        assert!(service.list_available().await.unwrap().is_empty());

        let installed = service.list_installed().await.expect("list");
        assert_eq!(installed.len(), 1);
        let fr = installed
            .iter()
            .find(|entry| entry.key == "fr")
            .expect("French");
        assert_eq!(fr.from_lang.as_deref(), Some("fr"));
        assert_eq!(fr.to_lang.as_deref(), Some("fr"));
        assert!(installed.iter().all(|entry| entry.update_version.is_none()));
    }

    #[tokio::test]
    async fn install_options_probe_both_reader_sizes() {
        let archive = zip_bytes(&[
            ("dictorg-fr-fr.index", b"index"),
            ("dictorg-fr-fr.dict", b"dict"),
        ]);
        let base_url = spawn_server({
            let archive = archive.clone();
            move |method, request| ranged_reply(archive.clone(), method, request)
        })
        .await;
        let (service, _dir, _db) = service_for_reader(base_url).await;
        seed(&service, reader_entry("fr", "2026-04-01")).await;

        let options = service
            .install_options(&id(SourceId::ReaderDictMonolingual, "fr"))
            .await
            .expect("options");
        assert_eq!(options.len(), 2);
        assert!(!options[0].etymologies);
        assert!(options[1].etymologies);
        assert_eq!(options[0].size, Some(archive.len() as u64));
        assert_eq!(options[1].size, Some(archive.len() as u64));
    }

    #[tokio::test]
    async fn dropped_future_during_download_clears_the_reservation() {
        let archive = zip_bytes(&[
            ("dictorg-fr-fr.index", b"new-index"),
            ("dictorg-fr-fr.dict", b"new-dict"),
        ]);
        let base_url = spawn_delayed_server(
            {
                let archive = archive.clone();
                move |method, request| ranged_reply(archive.clone(), method, request)
            },
            TestDuration::from_millis(300),
        )
        .await;
        let (service, dir, _db) = service_for_reader(base_url).await;
        seed(&service, reader_entry("fr", "2026-04-01")).await;
        seed_installed(
            &service,
            dir.path(),
            SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            false,
        )
        .await;

        let task_service = service.clone();
        let target = id(SourceId::ReaderDictMonolingual, "fr");
        let task = tokio::spawn(async move {
            task_service
                .install(&target, false, &mut |_| {}, None)
                .await
        });
        tokio::time::sleep(TestDuration::from_millis(50)).await;
        task.abort();
        let _ = task.await;
        tokio::time::sleep(TestDuration::from_millis(100)).await;

        assert!(
            !service
                .reserved_ids()
                .contains(&id(SourceId::ReaderDictMonolingual, "fr"))
        );
        assert_eq!(
            std::fs::read(dir.path().join("reader-dict/fr/old.index")).unwrap(),
            b"old"
        );
        assert!(!dir.path().join("reader-dict/.fr.partial").exists());
    }

    #[tokio::test]
    async fn dropped_future_during_unpacking_clears_the_reservation() {
        let archive = zip_bytes(&[
            ("dictorg-fr-fr.index", b"new-index"),
            ("dictorg-fr-fr.dict", b"new-dict"),
        ]);
        let base_url = spawn_server({
            let archive = archive.clone();
            move |method, request| ranged_reply(archive.clone(), method, request)
        })
        .await;
        let (service, dir, _db) = service_for_reader(base_url).await;
        seed(&service, reader_entry("fr", "2026-04-01")).await;
        seed_installed(
            &service,
            dir.path(),
            SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            false,
        )
        .await;

        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let task_service = service.clone();
        let target = id(SourceId::ReaderDictMonolingual, "fr");
        let task = tokio::spawn(async move {
            let mut progress = move |event| {
                let _ = sender.send(event);
            };
            task_service
                .install(&target, false, &mut progress, None)
                .await
        });
        while let Some(event) = receiver.recv().await {
            if event == InstallProgress::Unpacking {
                break;
            }
        }
        task.abort();
        let _ = task.await;
        tokio::time::timeout(TestDuration::from_secs(10), async {
            while service
                .reserved_ids()
                .contains(&id(SourceId::ReaderDictMonolingual, "fr"))
            {
                tokio::time::sleep(TestDuration::from_millis(5)).await;
            }
        })
        .await
        .expect("the dropped install did not release its reservation within 10 seconds");

        assert_eq!(
            std::fs::read(dir.path().join("reader-dict/fr/old.index")).unwrap(),
            b"old"
        );
        assert!(!dir.path().join("reader-dict/.fr.partial").exists());
    }

    #[test]
    fn staged_install_removes_its_folder_before_releasing_the_id() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join(".fr.partial");
        std::fs::create_dir(&staging).unwrap();
        let target = id(SourceId::ReaderDictMonolingual, "fr");
        let ids = Arc::new(Mutex::new(HashSet::from([target.clone()])));
        let staged = StagedInstall {
            folder: RemovePathOnDrop::dir(staging.clone()),
            _reservation: Reservation {
                ids: Arc::clone(&ids),
                id: target.clone(),
            },
        };

        let held = ids.lock().unwrap();
        let dropper = std::thread::spawn(move || drop(staged));
        let deadline = std::time::Instant::now() + TestDuration::from_secs(10);
        while staging.exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "the staging folder was not removed while the ID was still reserved"
            );
            std::thread::sleep(TestDuration::from_millis(1));
        }
        assert!(held.contains(&target));
        drop(held);
        dropper.join().unwrap();

        assert!(ids.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn dropped_future_during_replace_finishes_the_install() {
        let archive = zip_bytes(&[
            ("dictorg-fr-fr.index", b"new-index"),
            ("dictorg-fr-fr.dict", b"new-dict"),
        ]);
        let base_url = spawn_server({
            let archive = archive.clone();
            move |method, request| ranged_reply(archive.clone(), method, request)
        })
        .await;
        let (service, dir, _db) = service_for_reader(base_url).await;
        seed(&service, reader_entry("fr", "2026-04-01")).await;
        seed_installed(
            &service,
            dir.path(),
            SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            false,
        )
        .await;

        let notify = Arc::new(tokio::sync::Notify::new());
        let notified = notify.clone();
        let service = service.with_replace_notify(notify);
        let task_service = service.clone();
        let target = id(SourceId::ReaderDictMonolingual, "fr");
        let task_target = target.clone();
        let task = tokio::spawn(async move {
            task_service
                .install(&task_target, false, &mut |_| {}, None)
                .await
        });
        notified.notified().await;
        tokio::time::sleep(TestDuration::from_millis(50)).await;
        task.abort();
        let _ = task.await;
        tokio::time::sleep(TestDuration::from_millis(100)).await;

        assert!(!service.reserved_ids().contains(&target));
        let installed = service.list_installed().await.expect("list");
        assert_eq!(installed[0].version, "2026-04-01");
        assert_eq!(
            std::fs::read(dir.path().join("reader-dict/fr/Reader-Dict-fr.index")).unwrap(),
            b"new-index"
        );
    }
}
