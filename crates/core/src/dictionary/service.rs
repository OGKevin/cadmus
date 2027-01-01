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
use super::source::reader_dict::license::{LicenseError, ReaderDictLicense};
use super::source::{
    CatalogueEntry, CheckOutcome, DictionaryKind, DictionarySource, DownloadSpec, InstalledFile,
    Price, Probe, ProbeError, Source, SourceId, SourceLanguages, UpdateCheck, authenticate, probe,
    valid_source_key,
};
use crate::db::Database;
use crate::db::types::UnixTimestamp;
use crate::fs::ensure_free_space;
use crate::helpers::IsHidden;
use crate::memory::BufferPath;
use cadmus_fs::{RemovePathOnDrop, RestorePathOnDrop};
use cadmus_http::{CancelFlag, ChunkedDownloadError};
use http::StatusCode;
use secrecy::SecretString;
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
    /// Catalogue version, set only while an update is available.
    pub update_version: Option<String>,
    /// Whether the source offers another file than the installed one.
    pub update_available: bool,
    /// Unix time of the installed file as its source reported it.
    pub file_date: Option<i64>,
    /// Unix time of the offered file, known only while an update is available.
    pub available_file_date: Option<i64>,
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
    license: Option<ReaderDictLicense>,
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
            license: None,
            reserved: Arc::new(Mutex::new(HashSet::new())),
            source_failures: Arc::new(Mutex::new(HashMap::new())),
            #[cfg(test)]
            buffer_override: None,
            #[cfg(test)]
            replace_notify: None,
        })
    }

    /// Attaches the reader.dict license used for paid dictionaries.
    pub fn with_license(mut self, license: ReaderDictLicense) -> Self {
        self.license = Some(license);
        self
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

    /// Whether `source` and `key` can be installed with the current license.
    /// A dictionary of a free source can always be installed; one of a paid
    /// source only while the stored reader.dict license lists it as active.
    /// It reads the database and sends no request.
    pub async fn can_install(&self, source: SourceId, key: &str) -> Result<bool, DictionaryError> {
        if !source.info().paid {
            return Ok(true);
        }
        let Some(license) = &self.license else {
            return Ok(false);
        };
        license
            .is_active(key)
            .await
            .map_err(|error| DictionaryError::Storage(error.to_string()))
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
        if source.info().paid && !self.can_install(*source, key).await? {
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
        let token = if source.info().paid {
            self.usable_token().await?
        } else {
            None
        };
        let probe_size = async |spec: DownloadSpec| {
            probe(client.http(), &spec.url, token.as_ref())
                .await
                .ok()
                .map(|value| value.size)
        };
        if !source.info().offers_etymologies {
            let size = probe_size(client.download(&entry, false)).await;
            return Ok(vec![InstallOption {
                etymologies: false,
                size,
            }]);
        }
        let (short_size, full_size) = tokio::join!(
            probe_size(client.download(&entry, false)),
            probe_size(client.download(&entry, true))
        );
        Ok(vec![
            InstallOption {
                etymologies: false,
                size: short_size,
            },
            InstallOption {
                etymologies: true,
                size: full_size,
            },
        ])
    }

    async fn usable_token(&self) -> Result<Option<SecretString>, DictionaryError> {
        let Some(license) = &self.license else {
            return Ok(None);
        };
        license
            .token()
            .await
            .map_err(|error| DictionaryError::Storage(error.to_string()))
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
    ///
    /// A paid dictionary without a price cannot be bought, while one the
    /// license already lists as active can still be installed.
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
            let update_available = self.has_update(&row).await?;
            installed.push(installed_dictionary(
                row,
                dir_size(&dir).await,
                update_available,
            ));
        }
        installed.extend(self.manual_dictionaries(&source_dirs).await?);
        Ok(installed)
    }

    /// A paid dictionary has an update when the license includes it and a
    /// changed file was recorded in `available_validator` different from its
    /// `validator`. A free one has it when the catalogue lists another version,
    /// or when the dates of the installed and the offered file are both known
    /// and differ. A paid row without a stored validator is asked without
    /// `If-Modified-Since` and shows an update once. A free row without a
    /// stored date follows the catalogue version until its next install stores
    /// one.
    async fn has_update(&self, row: &InstalledRow) -> Result<bool, DictionaryError> {
        let file_changed = row
            .available_validator
            .as_deref()
            .is_some_and(|available| row.validator.as_deref() != Some(available));
        if row.source.info().paid {
            return Ok(file_changed && self.can_install(row.source, &row.key).await?);
        }
        Ok(row.catalogue_version.as_deref().is_some_and(|version| {
            version != row.version.as_str() || (file_changed && row.validator.is_some())
        }))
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

    /// Checks all sources, or only those whose daily check is due.
    ///
    /// With `only_if_due`, a source is checked when its last complete check is
    /// missing, at least 24 hours old or in the future, and when the latest
    /// check in this Companion session failed. The time is stored in
    /// `dictionary_source.checked_at`; no extra column or setting is used.
    pub async fn refresh_sources(&self, only_if_due: bool) -> Vec<SourceState> {
        let mut states = Vec::new();
        let now = UnixTimestamp::now();
        for source in SourceId::ALL {
            if only_if_due {
                let row = self.db.source_row(source).await.ok().flatten();
                let checked_at = row.as_ref().map(|row| row.checked_at);
                let failed = self.source_failures().contains_key(&source);
                if !check_due(checked_at, failed, now) {
                    states.push(self.source_state(source, row, None));
                    continue;
                }
            }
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
    /// A check covers the catalogue and the installed files; a paid source
    /// also covers the prices and the license.
    ///
    /// The check time moves only when every part succeeded, so a source whose
    /// prices, license or update check failed is asked again the next time
    /// instead of a day later. A source that never had a complete check is
    /// stored with time zero.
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
        let mut failure: Option<DictionaryError> = None;

        let mut license_rate_limited = false;
        if source.info().paid
            && let Some(license) = &self.license
            && let Err(error) = license.check().await
        {
            license_rate_limited = matches!(error, LicenseError::RateLimited(_));
            if !matches!(error, LicenseError::Rejected) {
                keep_failure(&mut failure, DictionaryError::Storage(error.to_string()));
            }
        }

        let (files, token) = if license_rate_limited {
            Default::default()
        } else {
            self.files_to_check(source, &mut failure).await
        };
        let updates = client.check_installed(&files, token.as_ref()).await;

        match prices {
            Ok(Some(prices)) => {
                if let Err(error) = self.db.replace_prices(&prices).await {
                    keep_failure(&mut failure, error.into());
                }
            }
            Ok(None) => {}
            Err(error) => keep_failure(&mut failure, error),
        }

        for (file, (_, result)) in files.iter().zip(updates) {
            match result {
                Ok(UpdateCheck::Unchanged) => {
                    if let Err(error) = self.db.set_available_validator(source, file, None).await {
                        keep_failure(&mut failure, error.into());
                    }
                }
                Ok(UpdateCheck::Changed { validator }) => {
                    if let Err(error) = self
                        .db
                        .set_available_validator(source, file, Some(&validator))
                        .await
                    {
                        keep_failure(&mut failure, error.into());
                    }
                }
                Ok(UpdateCheck::Unknown) => {}
                Err(error) => keep_failure(&mut failure, error),
            }
        }

        let checked_at = if failure.is_none() {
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
        match failure {
            Some(error) => Err(error),
            None => Ok(now),
        }
    }

    /// The installed files of `source` to check for changes and the token the
    /// check needs. A paid source checks only what the license lists as
    /// active, and nothing without a usable token. A free source checks only
    /// what its catalogue still lists.
    async fn files_to_check(
        &self,
        source: SourceId,
        failure: &mut Option<DictionaryError>,
    ) -> (Vec<InstalledFile>, Option<SecretString>) {
        let (license, token) = if source.info().paid {
            let Some(license) = &self.license else {
                return Default::default();
            };
            match license.token().await {
                Ok(Some(token)) => (Some(license), Some(token)),
                Ok(None) => return Default::default(),
                Err(error) => {
                    keep_failure(failure, DictionaryError::Storage(error.to_string()));
                    return Default::default();
                }
            }
        } else {
            (None, None)
        };
        let rows = match self.db.list_installed(Some(source)).await {
            Ok(rows) => rows,
            Err(error) => {
                keep_failure(failure, error.into());
                Vec::new()
            }
        };
        let mut files = Vec::with_capacity(rows.len());
        for row in rows {
            if let Some(license) = license {
                match license.is_active(&row.key).await {
                    Ok(true) => {}
                    Ok(false) => continue,
                    Err(error) => {
                        keep_failure(failure, DictionaryError::Storage(error.to_string()));
                        continue;
                    }
                }
            } else if row.catalogue_version.is_none() {
                continue;
            }
            files.push(InstalledFile {
                key: row.key,
                etymologies: row.etymologies,
                validator: row.validator,
            });
        }
        (files, token)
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
    ///
    /// A probe gives the file size and `Last-Modified` date. Range requests
    /// send that date as `If-Range`, so an interrupted download resumes only
    /// while the file is unchanged. A `200` answer means the file changed:
    /// Cadmus drops what it has, probes again and starts over once. A second
    /// change fails the install and keeps the installed copy. The HTTP client
    /// handles range requests, resuming and retries, and returns a client
    /// error status at once without another request.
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
        let token = self.install_token(source, key, id).await?;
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
        let http = client.http();
        let mut probed = self
            .probe_file(http, source, key, &spec.url, token.as_ref())
            .await?;
        tokio::fs::create_dir_all(&self.dict_dir).await?;
        ensure_free_space(&self.dict_dir, probed.size).await?;

        let root = self.source_dir(source);
        tokio::fs::create_dir_all(&root).await?;
        let staging = staging_dir(&root, key);
        if tokio::fs::try_exists(&staging).await? {
            tokio::fs::remove_dir_all(&staging).await?;
        }
        tokio::fs::create_dir_all(&staging).await?;
        let staging_guard = RemovePathOnDrop::dir(staging.clone());
        let file_stem = spec.file_stem.clone();

        let mut restarted = false;
        let (archive, validator) = loop {
            let validator = probed.last_modified.take();
            let request_builder = |url: &str| {
                let request = authenticate(http.get(url), token.as_ref());
                match &validator {
                    Some(date) => request.header("If-Range", date),
                    None => request,
                }
            };
            let mut on_bytes = |done, total| progress(InstallProgress::Downloading { done, total });
            let downloaded = match self.buffer_path(probed.size) {
                BufferPath::InMemory => http
                    .download_to_vec(
                        &spec.url,
                        Some(probed.size),
                        request_builder,
                        &mut on_bytes,
                        cancel,
                    )
                    .await
                    .map(DownloadedArchive::Memory),
                BufferPath::Stream => {
                    let path = staging.join(DOWNLOAD_TMP_NAME);
                    http.download(
                        &spec.url,
                        Some(probed.size),
                        &path,
                        request_builder,
                        &mut on_bytes,
                        cancel,
                    )
                    .await
                    .map(|()| DownloadedArchive::File(path))
                }
            };
            match downloaded {
                Ok(archive) => break (archive, validator),
                Err(ChunkedDownloadError::WholeFile) if validator.is_some() && !restarted => {
                    tracing::info!(%source, key, "file changed during the download, starting again");
                    restarted = true;
                    probed = self
                        .probe_file(http, source, key, &spec.url, token.as_ref())
                        .await?;
                    ensure_free_space(&self.dict_dir, probed.size).await?;
                }
                Err(error) => return Err(self.download_error(source, key, error).await),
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
            validator,
            dest: self.entry_dir(source, key),
            staging,
        };
        self.notify_replace();
        crate::runtime::spawn(commit_install(db, commit, staged))
            .await
            .map_err(|error| DictionaryError::Storage(error.to_string()))?
    }

    /// Reads the size and date of the file to install. A refusal is explained
    /// by asking for the license.
    async fn probe_file(
        &self,
        http: &cadmus_http::Client,
        source: SourceId,
        key: &str,
        url: &str,
        token: Option<&SecretString>,
    ) -> Result<Probe, DictionaryError> {
        match probe(http, url, token).await {
            Ok(probed) => Ok(probed),
            Err(ProbeError::Denied(status)) => Err(self
                .denied_error(source, key, format!("HEAD {url} returned {status}"))
                .await),
            Err(ProbeError::Network(error)) => Err(error),
        }
    }

    async fn install_token(
        &self,
        source: SourceId,
        key: &str,
        id: &DictionaryId,
    ) -> Result<Option<SecretString>, DictionaryError> {
        if !source.info().paid {
            return Ok(None);
        }
        let Some(license) = &self.license else {
            return Err(DictionaryError::NotIncluded(id.to_string()));
        };
        let snapshot = license
            .snapshot()
            .await
            .map_err(|error| DictionaryError::Storage(error.to_string()))?;
        if snapshot.rejected {
            return Err(DictionaryError::LicenseRejected);
        }
        if !self.can_install(source, key).await? {
            return Err(DictionaryError::NotIncluded(id.to_string()));
        }
        match self.usable_token().await? {
            Some(token) => Ok(Some(token)),
            None => Err(DictionaryError::LicenseRejected),
        }
    }

    /// A `401` or `403` on a paid file is not a rejection by itself: one
    /// license check decides whether the token was rejected or the dictionary
    /// is not included. A web page answer never rejects the license.
    async fn denied_error(&self, source: SourceId, key: &str, message: String) -> DictionaryError {
        if !source.info().paid {
            return DictionaryError::Network(message);
        }
        let Some(license) = &self.license else {
            return DictionaryError::Network(message);
        };
        if matches!(license.check().await, Err(LicenseError::Rejected)) {
            return DictionaryError::LicenseRejected;
        }
        if license
            .snapshot()
            .await
            .is_ok_and(|snapshot| snapshot.rejected)
        {
            return DictionaryError::LicenseRejected;
        }
        match license.is_active(key).await {
            Ok(true) => DictionaryError::Network(message),
            Ok(false) => DictionaryError::NotIncluded(key.to_owned()),
            Err(_) => DictionaryError::Network(message),
        }
    }

    async fn download_error(
        &self,
        source: SourceId,
        key: &str,
        error: ChunkedDownloadError,
    ) -> DictionaryError {
        if source.info().paid
            && let ChunkedDownloadError::Request(request) = &error
            && matches!(
                request.status(),
                Some(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
            )
        {
            return self.denied_error(source, key, error.to_string()).await;
        }
        error.into()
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
                update_available: false,
                file_date: None,
                available_file_date: None,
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
            .record_install(
                source,
                key,
                version,
                etymologies,
                None,
                UnixTimestamp::now(),
            )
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
    validator: Option<String>,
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

fn keep_failure(slot: &mut Option<DictionaryError>, error: DictionaryError) {
    if slot.is_none() {
        *slot = Some(error);
    }
}

const CHECK_INTERVAL_SECS: i64 = 24 * 60 * 60;

fn check_due(checked_at: Option<UnixTimestamp>, failed: bool, now: UnixTimestamp) -> bool {
    if failed {
        return true;
    }
    let Some(checked_at) = checked_at else {
        return true;
    };
    let checked_at = i64::from(checked_at);
    if checked_at == 0 {
        return true;
    }
    let now = i64::from(now);
    checked_at <= now.saturating_sub(CHECK_INTERVAL_SECS) || checked_at > now
}

fn source_key(id: &DictionaryId) -> Result<(SourceId, &str), DictionaryError> {
    match id {
        DictionaryId::Source { source, key } if valid_source_key(key) => Ok((*source, key)),
        _ => Err(DictionaryError::NotFound(id.to_string())),
    }
}

fn installed_dictionary(
    row: InstalledRow,
    size_on_disk: u64,
    update_available: bool,
) -> InstalledDictionary {
    let update_version = update_available.then_some(row.catalogue_version).flatten();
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
        update_available,
        file_date: row.validator.as_deref().and_then(http_date),
        available_file_date: row
            .available_validator
            .as_deref()
            .filter(|_| update_available)
            .and_then(http_date),
    }
}

/// Unix time of a `Last-Modified` header value, when it can be read.
fn http_date(value: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc2822(value)
        .ok()
        .map(|date| date.timestamp())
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
        validator,
        dest,
        staging,
    } = commit;
    let previous = publish_extracted_dictionary(&dest, &staging, &key, &mut staged.folder).await?;
    if let Err(registry) = db
        .record_install(
            source,
            &key,
            &version,
            etymologies,
            validator.as_deref(),
            UnixTimestamp::now(),
        )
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
    db.record_install(source, key, &version, false, None, UnixTimestamp::now())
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
                Some(V1),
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
                    None,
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
                None,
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
            .record_install(
                source,
                key,
                version,
                etymologies,
                None,
                UnixTimestamp::now(),
            )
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
                .record_install(source, "test-key", "1.0", false, None, UnixTimestamp::now())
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

    fn paid_entry(key: &str, version: &str) -> CatalogueEntry {
        let (from, to) = key.split_once('-').expect("paid key");
        CatalogueEntry {
            source: SourceId::ReaderDictPaid,
            key: key.to_owned(),
            from_lang: from.to_owned(),
            to_lang: to.to_owned(),
            name: None,
            native_name: None,
            words: 100,
            version: version.to_owned(),
            released: Some(0),
        }
    }

    fn license_reply(items: &[(&str, &str)]) -> Reply {
        let entries = items
            .iter()
            .map(|(dictionary, status)| {
                format!(r#"{{"id":"{dictionary}","status":"{status}","purchase":"01KDCX"}}"#)
            })
            .collect::<Vec<_>>()
            .join(",");
        Reply {
            status: "200 OK",
            headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
            body: format!(r#"{{"dictionaries":[{entries}]}}"#).into_bytes(),
        }
    }

    async fn attach_license(
        service: DictionaryService,
        database: &Database,
        base_url: &str,
        token: Option<&str>,
        items: &[(&str, &str)],
        rejected: bool,
    ) -> DictionaryService {
        let encryption = crate::encryption::Encryption::development();
        let license = ReaderDictLicense::at(database, &encryption, base_url).expect("license");
        let origin = base_url.trim_end_matches('/');
        if let Some(token) = token {
            let blob = encryption
                .encrypt(
                    crate::encryption::Purpose::ReaderDictLicense,
                    &SecretString::from(token.to_owned()),
                )
                .expect("encrypt token");
            sqlx::query!(
                "INSERT INTO reader_dict_license (origin, token, rejected) VALUES (?, ?, ?)",
                origin,
                blob.as_slice(),
                i64::from(rejected),
            )
            .execute(database.pool())
            .await
            .expect("license row");
        }
        for (dictionary, status) in items {
            sqlx::query!(
                "INSERT INTO reader_dict_license_item (origin, dictionary, status, purchase) VALUES (?, ?, ?, NULL)",
                origin,
                *dictionary,
                *status,
            )
            .execute(database.pool())
            .await
            .expect("license item");
        }
        service.with_license(license)
    }

    async fn seed_paid_installed(
        service: &DictionaryService,
        dir: &std::path::Path,
        key: &str,
        version: &str,
        etymologies: bool,
        validator: Option<&str>,
        available_validator: Option<&str>,
    ) -> PathBuf {
        let dest = dir.join(SourceId::ReaderDictPaid.info().folder).join(key);
        std::fs::create_dir_all(&dest).expect("installed dir");
        std::fs::write(dest.join("old.index"), b"old").expect("old index");
        std::fs::write(dest.join("old.dict"), b"old").expect("old dict");
        service
            .db
            .record_install(
                SourceId::ReaderDictPaid,
                key,
                version,
                etymologies,
                validator,
                UnixTimestamp::now(),
            )
            .await
            .expect("seed paid installed");
        if let Some(available) = available_validator {
            let checked = InstalledFile {
                key: key.to_owned(),
                etymologies,
                validator: validator.map(str::to_owned),
            };
            service
                .db
                .set_available_validator(SourceId::ReaderDictPaid, &checked, Some(available))
                .await
                .expect("seed available validator");
        }
        dest
    }

    /// `Last-Modified` dates of three versions of a paid file.
    const V1: &str = "Thu, 01 Oct 2026 00:00:00 GMT";
    const V2: &str = "Sun, 01 Nov 2026 00:00:00 GMT";
    const V3: &str = "Tue, 01 Dec 2026 00:00:00 GMT";

    /// Answers like reader.dict's web server for a file last changed at `date`:
    /// `304` for a matching `If-Modified-Since`, and the whole file with `200`
    /// for a range request whose `If-Range` names another date.
    fn paid_file_reply(archive: &[u8], method: &str, request: &str, date: &str) -> Reply {
        let lower = request.to_ascii_lowercase();
        if method == "HEAD" {
            if lower.contains("range:") {
                return Reply {
                    status: "206 Partial Content",
                    headers: vec![
                        (
                            "Content-Range".to_owned(),
                            format!("bytes 0-0/{}", archive.len()),
                        ),
                        ("Last-Modified".to_owned(), date.to_owned()),
                    ],
                    body: Vec::new(),
                };
            }
            if lower.contains(&format!("if-modified-since: {}", date.to_lowercase())) {
                return Reply {
                    status: "304 Not Modified",
                    headers: Vec::new(),
                    body: Vec::new(),
                };
            }
            return Reply {
                status: "200 OK",
                headers: vec![("Last-Modified".to_owned(), date.to_owned())],
                body: Vec::new(),
            };
        }
        if lower.contains("if-range: ")
            && !lower.contains(&format!("if-range: {}", date.to_lowercase()))
        {
            let mut reply = Reply::ok(archive.to_vec());
            reply
                .headers
                .push(("Last-Modified".to_owned(), date.to_owned()));
            return reply;
        }
        let mut reply = ranged_reply(archive.to_vec(), method, request);
        reply
            .headers
            .push(("Last-Modified".to_owned(), date.to_owned()));
        reply
    }

    #[tokio::test]
    async fn paid_install_with_both_etymology_choices_sends_token_on_probe_and_download() {
        let archive = zip_bytes(&[
            ("dictorg-es-fr.index", b"new-index"),
            ("dictorg-es-fr.dict", b"new-dict"),
        ]);
        for etymologies in [false, true] {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let recorded = Arc::clone(&seen);
            let base_url = spawn_server({
                let archive = archive.clone();
                move |method, request| {
                    if request.starts_with("HEAD /api/v1/license/files/es-fr/dictorg")
                        || request.starts_with("GET /api/v1/license/files/es-fr/dictorg")
                    {
                        recorded.lock().unwrap().push(request.to_owned());
                        return paid_file_reply(&archive, method, request, V1);
                    }
                    Reply {
                        status: "404 Not Found",
                        headers: Vec::new(),
                        body: Vec::new(),
                    }
                }
            })
            .await;
            let (service, _dir, database) = service_for_reader(base_url.clone()).await;
            seed(&service, paid_entry("es-fr", "2026-04-01")).await;
            let service = attach_license(
                service,
                &database,
                &base_url,
                Some("rd_token"),
                &[("es-fr", "active")],
                false,
            )
            .await;

            service
                .install(
                    &id(SourceId::ReaderDictPaid, "es-fr"),
                    etymologies,
                    &mut |_| {},
                    None,
                )
                .await
                .expect("paid install");

            let requests = seen.lock().unwrap().clone();
            let heads: Vec<_> = requests
                .iter()
                .filter(|request| request.starts_with("HEAD "))
                .collect();
            let gets: Vec<_> = requests
                .iter()
                .filter(|request| request.starts_with("GET "))
                .collect();
            assert_eq!(heads.len(), 1);
            assert!(!gets.is_empty());
            for request in requests.iter() {
                let request = request.to_ascii_lowercase();
                assert!(request.contains("authorization: bearer rd_token"));
                assert!(!request.contains("accept: application/json"));
            }
            if etymologies {
                assert!(heads[0].starts_with("HEAD /api/v1/license/files/es-fr/dictorg "));
            } else {
                assert!(
                    heads[0].starts_with("HEAD /api/v1/license/files/es-fr/dictorg?etymologies=0 ")
                );
            }
            let row = service
                .db
                .installed_row(SourceId::ReaderDictPaid, "es-fr")
                .await
                .expect("row")
                .expect("installed");
            assert_eq!(row.validator.as_deref(), Some(V1));
            assert_eq!(row.available_validator, None);
        }
    }

    /// Installs `es-fr` over an older copy from a server that sends only half
    /// of a file requested from its first byte, and moves on to the next of
    /// `versions` after each such half. Returns the result, the installed row,
    /// the index on disk and the `If-Range` of every GET with its first byte.
    async fn install_while_file_changes(
        versions: &'static [&'static str],
    ) -> (
        Result<(), DictionaryError>,
        InstalledRow,
        Vec<u8>,
        Vec<(bool, String)>,
    ) {
        let halves = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let gets = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&gets);
        let base_url = spawn_server(move |method, request| {
            if !request.contains("/api/v1/license/files/es-fr/dictorg") {
                return Reply {
                    status: "404 Not Found",
                    headers: Vec::new(),
                    body: Vec::new(),
                };
            }
            let sent = halves.load(std::sync::atomic::Ordering::SeqCst);
            let date = versions[sent.min(versions.len() - 1)];
            let archive = zip_bytes(&[
                ("dictorg-es-fr.index", date.as_bytes()),
                ("dictorg-es-fr.dict", b"new-dict"),
            ]);
            let mut reply = paid_file_reply(&archive, method, request, date);
            if method == "GET" {
                let lower = request.to_ascii_lowercase();
                let from_start = lower.contains("range: bytes=0-");
                let if_range = lower
                    .lines()
                    .find_map(|line| line.strip_prefix("if-range: "))
                    .unwrap_or_default()
                    .to_owned();
                recorded.lock().unwrap().push((from_start, if_range));
                if from_start && reply.status.starts_with("206") {
                    reply.body.truncate(archive.len() / 2);
                    halves.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                }
            }
            reply
        })
        .await;
        let (service, dir, database) = service_for_reader(base_url.clone()).await;
        seed(&service, paid_entry("es-fr", "2026-04-01")).await;
        let dest = seed_paid_installed(
            &service,
            dir.path(),
            "es-fr",
            "2026-01-01",
            true,
            Some("old"),
            None,
        )
        .await;
        let service = attach_license(
            service,
            &database,
            &base_url,
            Some("rd_token"),
            &[("es-fr", "active")],
            false,
        )
        .await;
        let result = service
            .install(
                &id(SourceId::ReaderDictPaid, "es-fr"),
                true,
                &mut |_| {},
                None,
            )
            .await;
        let row = service
            .db
            .installed_row(SourceId::ReaderDictPaid, "es-fr")
            .await
            .expect("row")
            .expect("installed");
        let index = std::fs::read(dest.join("Reader-Dict-es-fr.index"))
            .or_else(|_| std::fs::read(dest.join("old.index")))
            .expect("index");
        let gets = gets.lock().unwrap().clone();
        (result, row, index, gets)
    }

    #[tokio::test]
    async fn interrupted_paid_download_resumes_an_unchanged_file() {
        let (result, row, index, gets) = install_while_file_changes(&[V1]).await;
        result.expect("install");
        assert_eq!(index, V1.as_bytes());
        assert_eq!(row.validator.as_deref(), Some(V1));
        assert_eq!(gets[0], (true, V1.to_lowercase()));
        assert!(gets.len() > 1);
        assert!(
            gets[1..]
                .iter()
                .all(|(from_start, date)| !from_start && *date == V1.to_lowercase())
        );
    }

    #[tokio::test]
    async fn paid_file_changed_during_download_starts_again_with_the_new_file() {
        let (result, row, index, gets) = install_while_file_changes(&[V1, V2, V2]).await;
        result.expect("install");
        assert_eq!(index, V2.as_bytes());
        assert_eq!(row.validator.as_deref(), Some(V2));
        assert_eq!(gets[0], (true, V1.to_lowercase()));
        assert_eq!(gets[1], (false, V1.to_lowercase()));
        assert_eq!(gets[2], (true, V2.to_lowercase()));
    }

    #[tokio::test]
    async fn paid_file_changing_twice_fails_and_keeps_the_installed_copy() {
        let (result, row, index, gets) = install_while_file_changes(&[V1, V2, V3]).await;
        assert!(matches!(result, Err(DictionaryError::Network(_))));
        assert_eq!(index, b"old");
        assert_eq!(row.version, "2026-01-01");
        assert_eq!(row.validator.as_deref(), Some("old"));
        assert_eq!(gets.len(), 4);
    }

    #[tokio::test]
    async fn paid_install_not_included_sends_no_request() {
        let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = Arc::clone(&requests);
        let base_url = spawn_server(move |_, _| {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Reply::ok(Vec::new())
        })
        .await;
        let (service, _dir, database) = service_for_reader(base_url.clone()).await;
        seed(&service, paid_entry("es-fr", "2026-04-01")).await;
        let service = attach_license(
            service,
            &database,
            &base_url,
            Some("rd_token"),
            &[("de-fr", "active")],
            false,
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
            .expect_err("not included");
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
    async fn probe_403_after_refund_gives_not_included_and_keeps_files() {
        let license_gets = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let license_counter = Arc::clone(&license_gets);
        let file_gets = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let file_counter = Arc::clone(&file_gets);
        let base_url = spawn_server(move |method, request| {
            if request.starts_with("GET /api/v1/license ") {
                license_counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                return license_reply(&[]);
            }
            if request.starts_with("HEAD /api/v1/license/files/es-fr/dictorg") {
                return Reply {
                    status: "403 Forbidden",
                    headers: Vec::new(),
                    body: Vec::new(),
                };
            }
            if method == "GET" && request.starts_with("GET /api/v1/license/files/") {
                file_counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            Reply {
                status: "500 Internal Server Error",
                headers: Vec::new(),
                body: Vec::new(),
            }
        })
        .await;
        let (service, dir, database) = service_for_reader(base_url.clone()).await;
        seed(&service, paid_entry("es-fr", "2026-04-01")).await;
        let dest = seed_paid_installed(
            &service,
            dir.path(),
            "es-fr",
            "2026-01-01",
            false,
            Some(V1),
            None,
        )
        .await;
        let service = attach_license(
            service,
            &database,
            &base_url,
            Some("rd_token"),
            &[("es-fr", "active")],
            false,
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
            .expect_err("refunded");
        assert!(matches!(error, DictionaryError::NotIncluded(_)));
        assert_eq!(license_gets.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(file_gets.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert_eq!(std::fs::read(dest.join("old.index")).unwrap(), b"old");
        let row = service
            .db
            .installed_row(SourceId::ReaderDictPaid, "es-fr")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.version, "2026-01-01");
        assert_eq!(row.validator.as_deref(), Some(V1));
    }

    #[tokio::test]
    async fn probe_401_gives_license_rejected_and_keeps_files() {
        let license_gets = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let license_counter = Arc::clone(&license_gets);
        let base_url = spawn_server(move |_, request| {
            if request.starts_with("GET /api/v1/license ") {
                license_counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                return Reply {
                    status: "401 Unauthorized",
                    headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
                    body: br#"{"error":"invalid_token"}"#.to_vec(),
                };
            }
            if request.starts_with("HEAD /api/v1/license/files/es-fr/dictorg") {
                return Reply {
                    status: "401 Unauthorized",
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
        let (service, dir, database) = service_for_reader(base_url.clone()).await;
        seed(&service, paid_entry("es-fr", "2026-04-01")).await;
        let dest = seed_paid_installed(
            &service,
            dir.path(),
            "es-fr",
            "2026-01-01",
            false,
            Some(V1),
            None,
        )
        .await;
        let service = attach_license(
            service,
            &database,
            &base_url,
            Some("rd_token"),
            &[("es-fr", "active")],
            false,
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
            .expect_err("rejected");
        assert!(matches!(error, DictionaryError::LicenseRejected));
        assert_eq!(license_gets.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(std::fs::read(dest.join("old.index")).unwrap(), b"old");
        let row = service
            .db
            .installed_row(SourceId::ReaderDictPaid, "es-fr")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.validator.as_deref(), Some(V1));
        assert!(
            !service
                .can_install(SourceId::ReaderDictPaid, "es-fr")
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn free_source_without_a_file_date_follows_the_catalogue_version() {
        let (service, dir, _db) = service_for_reader("http://127.0.0.1:1".to_owned()).await;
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
        let installed = service.list_installed().await.expect("list");
        let fr = installed.iter().find(|entry| entry.key == "fr").unwrap();
        assert!(fr.update_available);
        assert_eq!(fr.update_version.as_deref(), Some("2026-04-01"));

        let (same, same_dir, _db) = service_for_reader("http://127.0.0.1:1".to_owned()).await;
        seed(&same, reader_entry("fr", "2026-04-01")).await;
        seed_installed(
            &same,
            same_dir.path(),
            SourceId::ReaderDictMonolingual,
            "fr",
            "2026-04-01",
            false,
        )
        .await;
        let installed = same.list_installed().await.expect("list");
        assert!(!installed[0].update_available);
        assert_eq!(installed[0].update_version, None);

        let (removed, removed_dir, _db) = service_for_reader("http://127.0.0.1:1".to_owned()).await;
        seed_installed(
            &removed,
            removed_dir.path(),
            SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            false,
        )
        .await;
        let installed = removed.list_installed().await.expect("list");
        assert!(!installed[0].update_available);
        assert_eq!(installed[0].update_version, None);
    }

    #[tokio::test]
    async fn free_check_offers_a_newer_file_only_to_a_dictionary_with_a_date() {
        const CATALOGUE: &str = r#"{
            "fr": {"fr": {"formats": "dictorg", "updated": "2026-04-01", "words": 20, "name": "French"}}
        }"#;
        for stored in [Some(V1), None] {
            let heads = Arc::new(Mutex::new(Vec::new()));
            let recorded = Arc::clone(&heads);
            let base_url = spawn_server(move |method, request| {
                if request.starts_with("GET /api/v1/dictionaries ") {
                    return Reply::ok(CATALOGUE.as_bytes().to_vec());
                }
                recorded.lock().unwrap().push(request.to_ascii_lowercase());
                paid_file_reply(&[], method, request, V2)
            })
            .await;
            let (service, dir, _db) = service_for_reader(base_url).await;
            seed(&service, reader_entry("fr", "2026-04-01")).await;
            seed_installed(
                &service,
                dir.path(),
                SourceId::ReaderDictMonolingual,
                "fr",
                "2026-04-01",
                false,
            )
            .await;
            service
                .db
                .record_install(
                    SourceId::ReaderDictMonolingual,
                    "fr",
                    "2026-04-01",
                    false,
                    stored,
                    UnixTimestamp::now(),
                )
                .await
                .expect("stored date");

            let state = service.check_source(SourceId::ReaderDictMonolingual).await;
            assert!(state.failure.is_none(), "{:?}", state.failure);

            let requests = heads.lock().unwrap().clone();
            assert_eq!(requests.len(), 1);
            assert!(requests[0].starts_with("head /file/fr/dictorg-fr-fr-noetym.zip "));
            assert!(!requests[0].contains("authorization:"));
            assert_eq!(
                requests[0].contains("if-modified-since: thu, 01 oct 2026"),
                stored.is_some()
            );
            let installed = service.list_installed().await.expect("list");
            assert_eq!(installed[0].update_available, stored.is_some());
            assert_eq!(installed[0].file_date, stored.and_then(http_date));
            assert_eq!(
                installed[0].available_file_date,
                stored.and_then(|_| http_date(V2))
            );
        }
    }

    #[tokio::test]
    async fn free_install_stores_the_file_date_and_sends_no_token() {
        let archive = zip_bytes(&[
            ("dictorg-fr-fr.index", b"new-index"),
            ("dictorg-fr-fr.dict", b"new-dict"),
        ]);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        let base_url = spawn_server(move |method, request| {
            recorded.lock().unwrap().push(request.to_ascii_lowercase());
            paid_file_reply(&archive, method, request, V1)
        })
        .await;
        let (service, _dir, _db) = service_for_reader(base_url).await;
        seed(&service, reader_entry("fr", "2026-04-01")).await;

        service
            .install(
                &id(SourceId::ReaderDictMonolingual, "fr"),
                false,
                &mut |_| {},
                None,
            )
            .await
            .expect("free install");

        let row = service
            .db
            .installed_row(SourceId::ReaderDictMonolingual, "fr")
            .await
            .expect("row")
            .expect("installed");
        assert_eq!(row.validator.as_deref(), Some(V1));
        let requests = seen.lock().unwrap().clone();
        assert!(
            requests
                .iter()
                .all(|request| !request.contains("authorization:"))
        );
        assert!(
            requests
                .iter()
                .filter(|request| request.starts_with("get "))
                .all(|request| request.contains(&format!("if-range: {}", V1.to_lowercase())))
        );
    }

    #[tokio::test]
    async fn paid_check_stores_changed_update_and_keeps_failed_one() {
        const CATALOGUE: &str = r#"{
            "es": {"fr": {"formats": "dictorg", "updated": "2026-04-01", "words": 20, "name": "Spanish - French"}},
            "de": {"fr": {"formats": "dictorg", "updated": "2026-04-01", "words": 30, "name": "German - French"}}
        }"#;
        let heads = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&heads);
        let base_url = spawn_server(move |method, request| {
            if request.starts_with("GET /api/v1/dictionaries ") {
                return Reply::ok(CATALOGUE.as_bytes().to_vec());
            }
            if request.starts_with("GET /api/v1/prices ") {
                return Reply::ok(br#"{"currency":"EUR","prices":{}}"#.to_vec());
            }
            if request.starts_with("GET /api/v1/license ") {
                return license_reply(&[("es-fr", "active"), ("de-fr", "active")]);
            }
            if method == "HEAD" && request.starts_with("HEAD /api/v1/license/files/") {
                recorded
                    .lock()
                    .unwrap()
                    .push(request.lines().next().unwrap_or("").to_owned());
                if request.starts_with("HEAD /api/v1/license/files/es-fr/dictorg") {
                    return Reply {
                        status: "200 OK",
                        headers: vec![("Last-Modified".to_owned(), V2.to_owned())],
                        body: Vec::new(),
                    };
                }
                return Reply {
                    status: "404 Not Found",
                    headers: Vec::new(),
                    body: Vec::new(),
                };
            }
            Reply {
                status: "404 Not Found",
                headers: Vec::new(),
                body: Vec::new(),
            }
        })
        .await;
        let (service, dir, database) = service_for_reader(base_url.clone()).await;
        seed(&service, paid_entry("es-fr", "2026-04-01")).await;
        seed(&service, paid_entry("de-fr", "2026-04-01")).await;
        seed_paid_installed(
            &service,
            dir.path(),
            "es-fr",
            "2026-04-01",
            true,
            Some(V1),
            None,
        )
        .await;
        seed_paid_installed(
            &service,
            dir.path(),
            "de-fr",
            "2026-04-01",
            false,
            Some(V1),
            None,
        )
        .await;
        let old_time = UnixTimestamp::from(1_700_000_000);
        service
            .db
            .touch_source(SourceId::ReaderDictPaid, None, old_time)
            .await
            .unwrap();
        let service = attach_license(
            service,
            &database,
            &base_url,
            Some("rd_token"),
            &[("es-fr", "active"), ("de-fr", "active")],
            false,
        )
        .await;

        let state = service.check_source(SourceId::ReaderDictPaid).await;
        assert!(state.failure.is_some());
        assert_eq!(state.checked_at, Some(i64::from(old_time)));
        let requests = heads.lock().unwrap().clone();
        assert_eq!(requests.len(), 2);
        assert!(
            requests
                .iter()
                .any(|line| { line.starts_with("HEAD /api/v1/license/files/es-fr/dictorg ") })
        );
        assert!(requests.iter().any(|line| {
            line.starts_with("HEAD /api/v1/license/files/de-fr/dictorg?etymologies=0 ")
        }));
        let es = service
            .db
            .installed_row(SourceId::ReaderDictPaid, "es-fr")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(es.available_validator.as_deref(), Some(V2));
        let de = service
            .db
            .installed_row(SourceId::ReaderDictPaid, "de-fr")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(de.available_validator, None);
        let installed = service.list_installed().await.unwrap();
        let es = installed.iter().find(|entry| entry.key == "es-fr").unwrap();
        assert!(es.update_available);
        assert_eq!(es.update_version.as_deref(), Some("2026-04-01"));
        let de = installed.iter().find(|entry| entry.key == "de-fr").unwrap();
        assert!(!de.update_available);
        assert_eq!(de.update_version, None);
    }

    #[tokio::test]
    async fn rate_limited_license_check_sends_no_update_heads() {
        const CATALOGUE: &str = r#"{
            "es": {"fr": {"formats": "dictorg", "updated": "2026-04-01", "words": 20, "name": "Spanish - French"}}
        }"#;
        let heads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = Arc::clone(&heads);
        let base_url = spawn_server(move |method, request| {
            if request.starts_with("GET /api/v1/dictionaries ") {
                return Reply::ok(CATALOGUE.as_bytes().to_vec());
            }
            if request.starts_with("GET /api/v1/prices ") {
                return Reply::ok(br#"{"currency":"EUR","prices":{}}"#.to_vec());
            }
            if request.starts_with("GET /api/v1/license ") {
                return Reply {
                    status: "429 Too Many Requests",
                    headers: vec![("Retry-After".to_owned(), "90".to_owned())],
                    body: Vec::new(),
                };
            }
            if method == "HEAD" && request.starts_with("HEAD /api/v1/license/files/") {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                return Reply {
                    status: "200 OK",
                    headers: vec![("Last-Modified".to_owned(), V2.to_owned())],
                    body: Vec::new(),
                };
            }
            Reply {
                status: "404 Not Found",
                headers: Vec::new(),
                body: Vec::new(),
            }
        })
        .await;
        let (service, dir, database) = service_for_reader(base_url.clone()).await;
        seed(&service, paid_entry("es-fr", "2026-04-01")).await;
        seed_paid_installed(
            &service,
            dir.path(),
            "es-fr",
            "2026-01-01",
            false,
            Some(V1),
            None,
        )
        .await;
        let service = attach_license(
            service,
            &database,
            &base_url,
            Some("rd_token"),
            &[("es-fr", "active")],
            false,
        )
        .await;

        let state = service.check_source(SourceId::ReaderDictPaid).await;
        assert!(state.failure.is_some());
        assert_eq!(heads.load(std::sync::atomic::Ordering::SeqCst), 0);
        let row = service
            .db
            .installed_row(SourceId::ReaderDictPaid, "es-fr")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.available_validator, None);
        let installed = service.list_installed().await.unwrap();
        assert!(!installed[0].update_available);
    }

    #[tokio::test]
    async fn html_update_answer_is_an_error_and_stores_no_update() {
        const CATALOGUE: &str = r#"{
            "es": {"fr": {"formats": "dictorg", "updated": "2026-04-01", "words": 20, "name": "Spanish - French"}}
        }"#;
        let base_url = spawn_server(move |method, request| {
            if request.starts_with("GET /api/v1/dictionaries ") {
                return Reply::ok(CATALOGUE.as_bytes().to_vec());
            }
            if request.starts_with("GET /api/v1/prices ") {
                return Reply::ok(br#"{"currency":"EUR","prices":{}}"#.to_vec());
            }
            if request.starts_with("GET /api/v1/license ") {
                return license_reply(&[("es-fr", "active")]);
            }
            if method == "HEAD" && request.starts_with("HEAD /api/v1/license/files/es-fr/dictorg") {
                return Reply {
                    status: "200 OK",
                    headers: vec![
                        (
                            "Content-Type".to_owned(),
                            "text/html; charset=UTF-8".to_owned(),
                        ),
                        ("Last-Modified".to_owned(), V2.to_owned()),
                    ],
                    body: Vec::new(),
                };
            }
            Reply {
                status: "404 Not Found",
                headers: Vec::new(),
                body: Vec::new(),
            }
        })
        .await;
        let (service, dir, database) = service_for_reader(base_url.clone()).await;
        seed(&service, paid_entry("es-fr", "2026-04-01")).await;
        seed_paid_installed(
            &service,
            dir.path(),
            "es-fr",
            "2026-01-01",
            false,
            Some(V1),
            None,
        )
        .await;
        let service = attach_license(
            service,
            &database,
            &base_url,
            Some("rd_token"),
            &[("es-fr", "active")],
            false,
        )
        .await;

        let state = service.check_source(SourceId::ReaderDictPaid).await;
        assert!(state.failure.is_some());
        let row = service
            .db
            .installed_row(SourceId::ReaderDictPaid, "es-fr")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.available_validator, None);
        let installed = service.list_installed().await.unwrap();
        assert!(!installed[0].update_available);
    }

    #[tokio::test]
    async fn paid_unchanged_file_clears_available_validator_despite_catalogue_date() {
        const CATALOGUE: &str = r#"{
            "es": {"fr": {"formats": "dictorg", "updated": "2026-05-01", "words": 20, "name": "Spanish - French"}}
        }"#;
        let base_url = spawn_server(move |method, request| {
            if request.starts_with("GET /api/v1/dictionaries ") {
                return Reply::ok(CATALOGUE.as_bytes().to_vec());
            }
            if request.starts_with("GET /api/v1/prices ") {
                return Reply::ok(br#"{"currency":"EUR","prices":{}}"#.to_vec());
            }
            if request.starts_with("GET /api/v1/license ") {
                return license_reply(&[("es-fr", "active")]);
            }
            if method == "HEAD" && request.starts_with("HEAD /api/v1/license/files/es-fr/dictorg") {
                assert!(
                    request
                        .to_ascii_lowercase()
                        .contains(&format!("if-modified-since: {}", V2.to_lowercase()))
                );
                return Reply {
                    status: "304 Not Modified",
                    headers: Vec::new(),
                    body: Vec::new(),
                };
            }
            Reply {
                status: "404 Not Found",
                headers: Vec::new(),
                body: Vec::new(),
            }
        })
        .await;
        let (service, dir, database) = service_for_reader(base_url.clone()).await;
        seed(&service, paid_entry("es-fr", "2026-04-01")).await;
        seed_paid_installed(
            &service,
            dir.path(),
            "es-fr",
            "2026-01-01",
            false,
            Some(V2),
            Some(V3),
        )
        .await;
        let service = attach_license(
            service,
            &database,
            &base_url,
            Some("rd_token"),
            &[("es-fr", "active")],
            false,
        )
        .await;

        let state = service.check_source(SourceId::ReaderDictPaid).await;
        assert!(state.failure.is_none(), "{:?}", state.failure);
        let row = service
            .db
            .installed_row(SourceId::ReaderDictPaid, "es-fr")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.available_validator, None);
        let installed = service.list_installed().await.unwrap();
        assert!(!installed[0].update_available);
        assert_eq!(installed[0].update_version, None);
    }

    #[tokio::test]
    async fn row_without_date_shows_update_once_and_clears_after_install() {
        const CATALOGUE: &str = r#"{
            "es": {"fr": {"formats": "dictorg", "updated": "2026-04-01", "words": 20, "name": "Spanish - French"}}
        }"#;
        let archive = zip_bytes(&[
            ("dictorg-es-fr.index", b"new-index"),
            ("dictorg-es-fr.dict", b"new-dict"),
        ]);
        let heads = Arc::new(Mutex::new(Vec::new()));
        let recorded = Arc::clone(&heads);
        let base_url = spawn_server({
            let archive = archive.clone();
            move |method, request| {
                if request.starts_with("GET /api/v1/dictionaries ") {
                    return Reply::ok(CATALOGUE.as_bytes().to_vec());
                }
                if request.starts_with("GET /api/v1/prices ") {
                    return Reply::ok(br#"{"currency":"EUR","prices":{}}"#.to_vec());
                }
                if request.starts_with("GET /api/v1/license ") {
                    return license_reply(&[("es-fr", "active")]);
                }
                if request.starts_with("HEAD /api/v1/license/files/es-fr/dictorg") {
                    recorded.lock().unwrap().push(request.to_ascii_lowercase());
                    return paid_file_reply(&archive, method, request, V2);
                }
                if request.starts_with("GET /api/v1/license/files/es-fr/dictorg") {
                    return paid_file_reply(&archive, method, request, V2);
                }
                Reply {
                    status: "404 Not Found",
                    headers: Vec::new(),
                    body: Vec::new(),
                }
            }
        })
        .await;
        let (service, dir, database) = service_for_reader(base_url.clone()).await;
        seed(&service, paid_entry("es-fr", "2026-04-01")).await;
        seed_paid_installed(
            &service,
            dir.path(),
            "es-fr",
            "2026-01-01",
            false,
            None,
            None,
        )
        .await;
        let service = attach_license(
            service,
            &database,
            &base_url,
            Some("rd_token"),
            &[("es-fr", "active")],
            false,
        )
        .await;

        let state = service.check_source(SourceId::ReaderDictPaid).await;
        assert!(state.failure.is_none(), "{:?}", state.failure);
        let update_head = heads.lock().unwrap()[0].clone();
        assert!(!update_head.contains("if-modified-since:"));
        let installed = service.list_installed().await.unwrap();
        assert!(installed[0].update_available);
        assert_eq!(installed[0].update_version.as_deref(), Some("2026-04-01"));

        service
            .install(
                &id(SourceId::ReaderDictPaid, "es-fr"),
                false,
                &mut |_| {},
                None,
            )
            .await
            .expect("install update");
        let row = service
            .db
            .installed_row(SourceId::ReaderDictPaid, "es-fr")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.validator.as_deref(), Some(V2));
        assert_eq!(row.available_validator, None);
        let installed = service.list_installed().await.unwrap();
        assert!(!installed[0].update_available);
        assert_eq!(installed[0].update_version, None);
        assert_eq!(
            std::fs::read(
                dir.path()
                    .join("reader-dict-paid/es-fr/Reader-Dict-es-fr.index")
            )
            .unwrap(),
            b"new-index"
        );
    }

    #[tokio::test]
    async fn update_answer_without_date_never_shows_an_update() {
        const CATALOGUE: &str = r#"{
            "es": {"fr": {"formats": "dictorg", "updated": "2026-04-01", "words": 20, "name": "Spanish - French"}}
        }"#;
        let base_url = spawn_server(move |_, request| {
            if request.starts_with("GET /api/v1/dictionaries ") {
                return Reply::ok(CATALOGUE.as_bytes().to_vec());
            }
            if request.starts_with("GET /api/v1/prices ") {
                return Reply::ok(br#"{"currency":"EUR","prices":{}}"#.to_vec());
            }
            if request.starts_with("GET /api/v1/license ") {
                return license_reply(&[("es-fr", "active")]);
            }
            if request.starts_with("HEAD /api/v1/license/files/es-fr/dictorg") {
                return Reply {
                    status: "200 OK",
                    headers: Vec::new(),
                    body: Vec::new(),
                };
            }
            Reply {
                status: "404 Not Found",
                headers: Vec::new(),
                body: Vec::new(),
            }
        })
        .await;
        let (service, dir, database) = service_for_reader(base_url.clone()).await;
        seed(&service, paid_entry("es-fr", "2026-04-01")).await;
        seed_paid_installed(
            &service,
            dir.path(),
            "es-fr",
            "2026-01-01",
            false,
            Some(V1),
            None,
        )
        .await;
        let service = attach_license(
            service,
            &database,
            &base_url,
            Some("rd_token"),
            &[("es-fr", "active")],
            false,
        )
        .await;

        let state = service.check_source(SourceId::ReaderDictPaid).await;
        assert!(state.failure.is_none(), "{:?}", state.failure);
        let installed = service.list_installed().await.unwrap();
        assert!(!installed[0].update_available);
        assert_eq!(installed[0].update_version, None);
    }

    #[tokio::test]
    async fn revoked_dictionary_gets_no_update_and_no_request() {
        const CATALOGUE: &str = r#"{
            "es": {"fr": {"formats": "dictorg", "updated": "2026-04-01", "words": 20, "name": "Spanish - French"}}
        }"#;
        let heads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = Arc::clone(&heads);
        let base_url = spawn_server(move |_, request| {
            if request.starts_with("GET /api/v1/dictionaries ") {
                return Reply::ok(CATALOGUE.as_bytes().to_vec());
            }
            if request.starts_with("GET /api/v1/prices ") {
                return Reply::ok(br#"{"currency":"EUR","prices":{}}"#.to_vec());
            }
            if request.starts_with("GET /api/v1/license ") {
                return license_reply(&[("es-fr", "revoked")]);
            }
            if request.starts_with("HEAD /api/v1/license/files/") {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                return Reply {
                    status: "200 OK",
                    headers: vec![("Last-Modified".to_owned(), V3.to_owned())],
                    body: Vec::new(),
                };
            }
            Reply {
                status: "404 Not Found",
                headers: Vec::new(),
                body: Vec::new(),
            }
        })
        .await;
        let (service, dir, database) = service_for_reader(base_url.clone()).await;
        seed(&service, paid_entry("es-fr", "2026-04-01")).await;
        seed_paid_installed(
            &service,
            dir.path(),
            "es-fr",
            "2026-01-01",
            false,
            Some(V1),
            Some(V2),
        )
        .await;
        let service = attach_license(
            service,
            &database,
            &base_url,
            Some("rd_token"),
            &[("es-fr", "active")],
            false,
        )
        .await;

        let state = service.check_source(SourceId::ReaderDictPaid).await;
        assert!(state.failure.is_none(), "{:?}", state.failure);
        assert_eq!(heads.load(std::sync::atomic::Ordering::SeqCst), 0);
        let installed = service.list_installed().await.unwrap();
        assert!(!installed[0].update_available);
        assert_eq!(installed[0].update_version, None);
    }

    #[test]
    fn daily_check_due_rule_handles_every_time_case() {
        let now = UnixTimestamp::from(1_700_000_000);
        let now_secs = i64::from(now);
        assert!(check_due(None, false, now));
        assert!(check_due(Some(UnixTimestamp::from(0)), false, now));
        assert!(!check_due(
            Some(UnixTimestamp::from(now_secs - 3600)),
            false,
            now
        ));
        assert!(check_due(
            Some(UnixTimestamp::from(now_secs - 24 * 60 * 60)),
            false,
            now
        ));
        assert!(check_due(
            Some(UnixTimestamp::from(now_secs + 60)),
            false,
            now
        ));
        assert!(check_due(
            Some(UnixTimestamp::from(now_secs - 60)),
            true,
            now
        ));
    }

    #[tokio::test]
    async fn refresh_sources_forced_always_checks_and_due_skips_recent() {
        let gets = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = Arc::clone(&gets);
        let base_url = spawn_server(move |_, request| {
            if request.starts_with("GET /api/v1/dictionaries ") {
                counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                return Reply::ok(br#"{"en":{"en":{"formats":"dictorg","updated":"2026-04-01","words":10,"name":"English"}}}"#.to_vec());
            }
            if request.starts_with("GET /api/v1/prices ") {
                return Reply::ok(br#"{"currency":"EUR","prices":{}}"#.to_vec());
            }
            Reply {
                status: "404 Not Found",
                headers: Vec::new(),
                body: Vec::new(),
            }
        })
        .await;
        let (service, _dir, _db) = service_for_reader(base_url).await;

        service.refresh_sources(false).await;
        assert_eq!(gets.load(std::sync::atomic::Ordering::SeqCst), 2);
        service.refresh_sources(true).await;
        assert_eq!(gets.load(std::sync::atomic::Ordering::SeqCst), 2);
    }
}
