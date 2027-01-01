//! Companion-only Dictionaries service.
//!
//! Handlers never touch [`AppContext`](crate::device::AppContext). They read
//! the database, the dictionary index database and the dictionaries folder
//! directly. Indexing is run by the task manager, so it continues after
//! Companion stops. The install queue belongs to the listener session: see
//! [`DictionariesSession`].

use crate::db::Database;
use crate::db::types::{FileSize, UnixTimestamp};
use crate::dictionary::source::reader_dict::license::ReaderDictLicense;
use crate::dictionary::{
    CatalogueEntry, DictionaryError, DictionaryId, DictionaryKind, DictionaryService,
    InstallProgress, Price, SourceId, language,
};
use crate::helpers::FingerprintStamp;

use crate::runtime::Job;
use crate::view::{Event, Hub};
use buffa_types::google::protobuf::Timestamp;
use cadmus_api_proto::cadmus::api::public::v1::{
    AvailableDictionaries, AvailableDictionary, CancelInstallRequest, DeleteDictionaryRequest,
    Dictionaries, DictionariesOverview, DictionaryInstall, DictionaryKind as ProtoKind,
    DictionarySource as ProtoSource, GetDictionariesOverviewRequest, GetInstallOptionsRequest,
    IndexProgress, InstallDictionaryRequest, InstallFailure as ProtoFailure, InstallOption,
    InstallOptions, InstallPhase as ProtoPhase, ListAvailableRequest, Price as ProtoPrice,
    RefreshRequest, SourceStatus,
};
use cadmus_http::CancelFlag;
use connectrpc::{ConnectError, Encodable, RequestContext, ServiceRequest, ServiceResult};
use sqlx::SqlitePool;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use tokio::sync::{Notify, watch};

const EPOCH_VERSION: &str = "1970-01-01";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QueuePhase {
    Queued,
    Downloading,
    Unpacking,
    Failed,
}

#[derive(Debug)]
struct QueueEntry {
    seq: u64,
    id: DictionaryId,
    id_text: String,
    etymologies: bool,
    phase: QueuePhase,
    downloaded: u64,
    total: u64,
    failure: ProtoFailure,
}

struct RunningInstall {
    seq: u64,
    id: DictionaryId,
    cancel: CancelFlag,
}

#[derive(Default)]
struct QueueState {
    entries: Vec<QueueEntry>,
    running: Option<RunningInstall>,
    next_seq: u64,
}

struct Queue {
    state: Mutex<QueueState>,
    wake: Notify,
}

impl Queue {
    fn new() -> Self {
        Self {
            state: Mutex::new(QueueState::default()),
            wake: Notify::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, QueueState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn add(&self, id: DictionaryId, etymologies: bool) {
        let mut state = self.lock();
        if state
            .entries
            .iter()
            .any(|entry| entry.id == id && !matches!(entry.phase, QueuePhase::Failed))
        {
            return;
        }
        state
            .entries
            .retain(|entry| !(entry.id == id && entry.phase == QueuePhase::Failed));
        let seq = state.next_seq;
        state.next_seq = seq.wrapping_add(1);
        state.entries.push(QueueEntry {
            seq,
            id_text: id.to_string(),
            id,
            etymologies,
            phase: QueuePhase::Queued,
            downloaded: 0,
            total: 0,
            failure: ProtoFailure::Unspecified,
        });
        drop(state);
        self.wake.notify_one();
    }

    fn is_active(&self, id: &DictionaryId) -> bool {
        let state = self.lock();
        state
            .running
            .as_ref()
            .is_some_and(|running| running.id == *id)
            || state
                .entries
                .iter()
                .any(|entry| entry.id == *id && !matches!(entry.phase, QueuePhase::Failed))
    }

    fn cancel(&self, id: &DictionaryId) {
        let mut state = self.lock();
        let cancel_won = state
            .running
            .as_ref()
            .filter(|running| running.id == *id)
            .map(|running| {
                running.cancel.request_cancel();
                running.cancel.is_cancelled()
            })
            .unwrap_or(false);
        state.entries.retain(|entry| {
            if entry.id != *id {
                return true;
            }
            match entry.phase {
                QueuePhase::Failed | QueuePhase::Queued => false,
                QueuePhase::Downloading | QueuePhase::Unpacking => !cancel_won,
            }
        });
    }

    fn take_next(&self) -> Option<(u64, DictionaryId, bool, CancelFlag)> {
        let mut state = self.lock();
        let index = state
            .entries
            .iter()
            .position(|entry| entry.phase == QueuePhase::Queued)?;
        let entry = &mut state.entries[index];
        entry.phase = QueuePhase::Downloading;
        entry.downloaded = 0;
        entry.total = 0;
        let seq = entry.seq;
        let id = entry.id.clone();
        let etymologies = entry.etymologies;
        let cancel = CancelFlag::new();
        state.running = Some(RunningInstall {
            seq,
            id: id.clone(),
            cancel: cancel.clone(),
        });
        Some((seq, id, etymologies, cancel))
    }

    fn progress(&self, seq: u64, phase: QueuePhase, downloaded: u64, total: u64) {
        let mut state = self.lock();
        if let Some(entry) = state.entries.iter_mut().find(|entry| entry.seq == seq) {
            entry.phase = phase;
            entry.downloaded = downloaded;
            entry.total = total;
        }
    }

    fn phase(&self, seq: u64, phase: QueuePhase) {
        let mut state = self.lock();
        if let Some(entry) = state.entries.iter_mut().find(|entry| entry.seq == seq) {
            entry.phase = phase;
        }
    }

    fn remove(&self, seq: u64) {
        let mut state = self.lock();
        state.entries.retain(|entry| entry.seq != seq);
        if state
            .running
            .as_ref()
            .is_some_and(|running| running.seq == seq)
        {
            state.running = None;
        }
    }

    fn complete(&self, seq: u64) {
        self.remove(seq);
    }

    fn fail(&self, seq: u64, failure: ProtoFailure) {
        let mut state = self.lock();
        if let Some(entry) = state.entries.iter_mut().find(|entry| entry.seq == seq) {
            entry.phase = QueuePhase::Failed;
            entry.failure = failure;
        }
        if state
            .running
            .as_ref()
            .is_some_and(|running| running.seq == seq)
        {
            state.running = None;
        }
    }

    fn shutdown(&self) {
        let mut state = self.lock();
        if let Some(running) = state.running.take() {
            running.cancel.request_cancel();
        }
        state.entries.clear();
    }

    fn snapshot(&self) -> Vec<DictionaryInstall> {
        self.lock()
            .entries
            .iter()
            .map(|entry| DictionaryInstall {
                id: entry.id_text.clone(),
                phase: proto_phase(entry.phase).into(),
                etymologies: entry.etymologies,
                downloaded_bytes: entry.downloaded,
                total_bytes: entry.total,
                failure: entry.failure.into(),
                ..Default::default()
            })
            .collect()
    }
}

fn proto_phase(phase: QueuePhase) -> ProtoPhase {
    match phase {
        QueuePhase::Queued => ProtoPhase::Queued,
        QueuePhase::Downloading => ProtoPhase::Downloading,
        QueuePhase::Unpacking => ProtoPhase::Unpacking,
        QueuePhase::Failed => ProtoPhase::Failed,
    }
}

fn install_failure(error: &DictionaryError) -> ProtoFailure {
    match error {
        DictionaryError::Network(_) => ProtoFailure::Download,
        DictionaryError::Damaged(_) => ProtoFailure::Damaged,
        DictionaryError::InsufficientSpace { .. } => ProtoFailure::InsufficientSpace,
        DictionaryError::NotIncluded(_) => ProtoFailure::NotIncluded,
        DictionaryError::LicenseRejected => ProtoFailure::LicenseRejected,
        DictionaryError::TooLarge { .. }
        | DictionaryError::Storage(_)
        | DictionaryError::Cancelled
        | DictionaryError::NotFound(_)
        | DictionaryError::AlreadyRunning(_)
        | DictionaryError::InstallRecordAndRestore { .. }
        | DictionaryError::ReconcileIncomplete { .. } => ProtoFailure::Storage,
    }
}

fn service_error(error: DictionaryError) -> ConnectError {
    match error {
        DictionaryError::NotFound(_) => ConnectError::not_found("dictionary not found"),
        DictionaryError::AlreadyRunning(_) => {
            ConnectError::failed_precondition("dictionary is being installed or deleted")
        }
        DictionaryError::NotIncluded(_) => {
            ConnectError::failed_precondition("dictionary cannot be installed with this license")
        }
        DictionaryError::LicenseRejected => {
            ConnectError::permission_denied("reader.dict rejected the license")
        }
        other => {
            tracing::warn!(error = %other, "dictionary service call failed");
            ConnectError::internal("dictionary operation failed")
        }
    }
}

fn notify_dictionaries(hub: &Hub) {
    hub.send(Event::ReindexDictionaries.into()).ok();
    hub.send(Event::ReloadDictionaries.into()).ok();
}

struct RefreshState {
    generation: u64,
    flight: Option<(u64, bool, watch::Receiver<bool>)>,
}

struct RefreshCoordinator {
    state: Mutex<RefreshState>,
}

struct RefreshGuard {
    coordinator: Arc<RefreshCoordinator>,
    generation: u64,
    tx: watch::Sender<bool>,
}

impl RefreshGuard {
    fn finish(self) {
        self.clear();
        let _ = self.tx.send(true);
    }

    fn clear(&self) {
        let mut state = self
            .coordinator
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if state
            .flight
            .as_ref()
            .is_some_and(|flight| flight.0 == self.generation)
        {
            state.flight = None;
        }
    }
}

impl Drop for RefreshGuard {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Owner of a session's install queue.
///
/// Dropping the session cancels the running install and the worker job.
/// Handlers hold a [`Weak`] reference to the queue, so an open request cannot
/// keep it alive. A replace that has already begun still finishes, files and
/// install record included.
pub(super) struct DictionariesSession {
    queue: Arc<Queue>,
    worker: Option<Job<()>>,
}

impl Drop for DictionariesSession {
    fn drop(&mut self) {
        self.queue.shutdown();
        self.worker.take();
    }
}

/// Companion-only Dictionaries handler. Request clones share this through
/// [`DictionariesExt::register`](cadmus_api_proto::cadmus::api::public::v1::DictionariesExt::register),
/// but only [`DictionariesSession`] owns the install queue. It shares the
/// listener's `ReaderDictLicense` with `ReaderDictRpc`. When dictionary files
/// change, handlers notify the hub with [`Event::ReindexDictionaries`] and
/// [`Event::ReloadDictionaries`].
pub(super) struct DictionariesRpc {
    service: DictionaryService,
    dictionary_pool: SqlitePool,
    dict_dir: PathBuf,
    hub: Hub,
    queue: Weak<Queue>,
    refresh: Arc<RefreshCoordinator>,
    languages: Option<super::DictionaryLanguages>,
}

impl DictionariesRpc {
    pub(super) fn new(
        database: &Database,
        dictionary_pool: SqlitePool,
        dict_dir: PathBuf,
        hub: Hub,
        languages: Option<super::DictionaryLanguages>,
        license: ReaderDictLicense,
    ) -> Result<(Self, DictionariesSession), DictionaryError> {
        let service = DictionaryService::new(database, &dict_dir)?.with_license(license);
        Ok(Self::from_service(
            service,
            dictionary_pool,
            dict_dir,
            hub,
            languages,
        ))
    }

    fn from_service(
        service: DictionaryService,
        dictionary_pool: SqlitePool,
        dict_dir: PathBuf,
        hub: Hub,
        languages: Option<super::DictionaryLanguages>,
    ) -> (Self, DictionariesSession) {
        let queue = Arc::new(Queue::new());
        let worker = Self::spawn_worker(service.clone(), hub.clone(), Arc::clone(&queue));
        let rpc = Self {
            service,
            dictionary_pool,
            dict_dir,
            hub,
            queue: Arc::downgrade(&queue),
            refresh: Arc::new(RefreshCoordinator {
                state: Mutex::new(RefreshState {
                    generation: 0,
                    flight: None,
                }),
            }),
            languages,
        };
        (
            rpc,
            DictionariesSession {
                queue,
                worker: Some(worker),
            },
        )
    }

    fn spawn_worker(service: DictionaryService, hub: Hub, queue: Arc<Queue>) -> Job<()> {
        Job::spawn(move |cancel| async move {
            loop {
                let notified = queue.wake.notified();
                let Some((seq, id, etymologies, flag)) = queue.take_next() else {
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => break,
                        _ = notified => {}
                    }
                    continue;
                };

                let progress_queue = Arc::clone(&queue);
                let mut progress = move |event| match event {
                    InstallProgress::Downloading { done, total } => {
                        progress_queue.progress(seq, QueuePhase::Downloading, done, total);
                    }
                    InstallProgress::Unpacking => {
                        progress_queue.phase(seq, QueuePhase::Unpacking);
                    }
                };
                let mut install =
                    Box::pin(service.install(&id, etymologies, &mut progress, Some(&flag)));
                let outcome = tokio::select! {
                    biased;
                    _ = cancel.cancelled() => {
                        if flag.is_running() {
                            flag.request_cancel();
                            None
                        } else if !flag.is_cancelled() {
                            Some(install.as_mut().await)
                        } else {
                            None
                        }
                    }
                    result = install.as_mut() => Some(result),
                };
                let Some(result) = outcome else {
                    queue.remove(seq);
                    break;
                };
                match result {
                    Ok(()) => {
                        queue.complete(seq);
                        notify_dictionaries(&hub);
                    }
                    Err(DictionaryError::Cancelled) => queue.remove(seq),
                    Err(error) => {
                        tracing::warn!(dictionary = %id, error = %error, "dictionary install failed");
                        queue.fail(seq, install_failure(&error));
                    }
                }
            }
        })
    }

    #[cfg(test)]
    pub(super) fn for_test(
        service: DictionaryService,
        dictionary_pool: SqlitePool,
        dict_dir: PathBuf,
        hub: Hub,
    ) -> (Self, DictionariesSession) {
        Self::from_service(service, dictionary_pool, dict_dir, hub, None)
    }

    fn installed_dir(&self, id: &DictionaryId) -> PathBuf {
        match id {
            DictionaryId::Source { source, key } => {
                self.dict_dir.join(source.info().folder).join(key)
            }
            DictionaryId::Manual { path } => self
                .dict_dir
                .join(path)
                .parent()
                .unwrap_or(&self.dict_dir)
                .to_path_buf(),
        }
    }

    async fn index_path(&self, id: &DictionaryId, dir: &Path) -> Option<PathBuf> {
        match id {
            DictionaryId::Manual { path } => {
                let path = self.dict_dir.join(format!("{path}.index"));
                tokio::fs::try_exists(&path)
                    .await
                    .unwrap_or(false)
                    .then_some(path)
            }
            DictionaryId::Source { .. } => {
                let mut entries = tokio::fs::read_dir(dir).await.ok()?;
                while let Some(entry) = cadmus_fs::next_dir_entry(&mut entries).await {
                    if entry.file_name().to_string_lossy().ends_with(".index") {
                        return Some(entry.path());
                    }
                }
                None
            }
        }
    }

    /// Progress of the word index, or `None` when every word is indexed and
    /// the recorded row still describes the index file on disk.
    async fn index_progress(
        &self,
        id: &DictionaryId,
        dir: &Path,
    ) -> Result<Option<IndexProgress>, ConnectError> {
        let Some(index_path) = self.index_path(id, dir).await else {
            return Ok(Some(IndexProgress::default()));
        };
        let row = sqlx::query!(
            r#"SELECT meta.total_lines, meta.indexed_lines, meta.completed,
                      file.mtime, file.size
                   FROM dictionary_index_file AS file
                   JOIN dictionary_index_meta AS meta ON meta.dict_id = file.dict_id
                   WHERE file.index_path = ?"#,
            index_path.display().to_string(),
        )
        .fetch_optional(&self.dictionary_pool)
        .await
        .map_err(|error| {
            tracing::warn!(error = %error, "failed to read dictionary index progress");
            ConnectError::internal("dictionary index read failed")
        })?;
        Ok(match row {
            Some(row) if row.completed != 0 => {
                let recorded = FingerprintStamp {
                    mtime: row.mtime.map(UnixTimestamp::from),
                    size: FileSize::from(row.size.unwrap_or_default()),
                };
                match tokio::fs::metadata(&index_path).await {
                    Ok(metadata)
                        if FingerprintStamp::from_metadata(&metadata)
                            .is_unchanged_from(&recorded) =>
                    {
                        None
                    }
                    _ => Some(IndexProgress::default()),
                }
            }
            Some(row) => Some(IndexProgress {
                indexed: row.indexed_lines as u64,
                total: row.total_lines as u64,
                ..Default::default()
            }),
            None => Some(IndexProgress::default()),
        })
    }

    /// Installed dictionaries, install queue and source states.
    ///
    /// The queue is snapshotted before the installed list is read, so an
    /// install that finishes between the two calls appears in both rather than
    /// neither.
    pub(super) async fn overview(&self) -> Result<DictionariesOverview, ConnectError> {
        let installs = self
            .queue
            .upgrade()
            .map(|queue| queue.snapshot())
            .unwrap_or_default();
        let installed = self.service.list_installed().await.map_err(service_error)?;
        let states = self.service.source_states().await.map_err(service_error)?;
        let mut installed_proto = Vec::with_capacity(installed.len());
        for entry in installed {
            let dir = self.installed_dir(&entry.id);
            let kind = entry.source.and_then(|source| source.kind(&entry.key));
            let universal = kind == Some(DictionaryKind::Universal);
            let from = if universal {
                String::new()
            } else {
                language_text(entry.from_lang.as_deref())
            };
            let to = language_text(entry.to_lang.as_deref());
            let label = match entry.source {
                Some(_) => source_label(
                    entry.name.as_deref(),
                    entry.native_name.as_deref(),
                    &entry.key,
                ),
                None => match &entry.id {
                    DictionaryId::Manual { path } => crate::dictionary::upload::read_manual_label(
                        &self.dict_dir.join(format!("{path}.index")),
                    )
                    .await
                    .unwrap_or_else(|| manual_label(&entry.id)),
                    DictionaryId::Source { .. } => manual_label(&entry.id),
                },
            };
            installed_proto.push(
                cadmus_api_proto::cadmus::api::public::v1::InstalledDictionary {
                    id: entry.id.to_string(),
                    source: proto_source(entry.source).into(),
                    label,
                    from_language: from,
                    to_language: to,
                    version: version_text(&entry.version),
                    available_version: if entry.update_available {
                        entry
                            .update_version
                            .as_deref()
                            .map(version_text)
                            .unwrap_or_default()
                    } else {
                        String::new()
                    },
                    size_bytes: entry.size_on_disk,
                    etymologies: entry.etymologies,
                    indexing: self.index_progress(&entry.id, &dir).await?.into(),
                    kind: proto_kind(kind).into(),
                    update_available: entry.update_available,
                    file_date: entry.file_date.and_then(timestamp).into(),
                    available_file_date: entry.available_file_date.and_then(timestamp).into(),
                    ..Default::default()
                },
            );
        }
        let sources = states
            .into_iter()
            .map(|state| SourceStatus {
                source: proto_source(Some(state.source)).into(),
                checked: state.checked_at.and_then(timestamp).into(),
                failed: state.failure.is_some(),
                ..Default::default()
            })
            .collect();
        Ok(DictionariesOverview {
            installed: installed_proto,
            installs,
            sources,
            ..Default::default()
        })
    }

    pub(super) async fn list_available(&self) -> Result<AvailableDictionaries, ConnectError> {
        let entries = self.service.list_available().await.map_err(service_error)?;
        let prices = if entries.iter().any(|entry| entry.source.info().paid) {
            self.service.prices().await.map_err(service_error)?
        } else {
            Default::default()
        };
        let dictionaries = entries
            .into_iter()
            .map(|entry| {
                let kind = entry.kind();
                let price = entry
                    .source
                    .info()
                    .paid
                    .then_some(kind)
                    .flatten()
                    .and_then(|kind| prices.get(&kind).cloned());
                available_proto(entry, price)
            })
            .collect();
        Ok(AvailableDictionaries {
            dictionaries,
            ..Default::default()
        })
    }

    /// Checks the sources and returns the new overview.
    ///
    /// The Dictionaries page sets `only_if_due` when the page opens and leaves
    /// it unset for **Refresh**.
    ///
    /// Calls that overlap share the check in flight. The exception is a call for
    /// every source while a check of only the due sources runs: it waits for
    /// that one and then runs its own. A waiting call whose check is interrupted
    /// runs or joins another check, because Refresh must always check.
    pub(super) async fn refresh(
        &self,
        only_if_due: bool,
    ) -> Result<DictionariesOverview, ConnectError> {
        loop {
            enum Action {
                Wait(watch::Receiver<bool>),
                WaitThenRetry(watch::Receiver<bool>),
                Run(RefreshGuard),
            }
            let action = {
                let mut state = self
                    .refresh
                    .state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if let Some((_, flight_only_if_due, receiver)) = state.flight.as_ref() {
                    let receiver = receiver.clone();
                    if only_if_due || !*flight_only_if_due {
                        Action::Wait(receiver)
                    } else {
                        Action::WaitThenRetry(receiver)
                    }
                } else {
                    let generation = state.generation;
                    state.generation = generation.wrapping_add(1);
                    let (tx, receiver) = watch::channel(false);
                    state.flight = Some((generation, only_if_due, receiver));
                    Action::Run(RefreshGuard {
                        coordinator: Arc::clone(&self.refresh),
                        generation,
                        tx,
                    })
                }
            };
            match action {
                Action::Wait(mut receiver) => {
                    if receiver.wait_for(|done| *done).await.is_ok() {
                        return self.overview().await;
                    }
                }
                Action::WaitThenRetry(mut receiver) => {
                    let _ = receiver.wait_for(|done| *done).await;
                }
                Action::Run(guard) => {
                    let _ = self.service.refresh_sources(only_if_due).await;
                    guard.finish();
                    return self.overview().await;
                }
            }
        }
    }

    pub(super) async fn install_options(&self, id: &str) -> Result<InstallOptions, ConnectError> {
        let id = parse_id(id)?;
        let options = self
            .service
            .install_options(&id)
            .await
            .map_err(service_error)?;
        Ok(InstallOptions {
            options: options
                .into_iter()
                .map(|option| InstallOption {
                    etymologies: option.etymologies,
                    download_bytes: option.size.unwrap_or(0),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        })
    }

    pub(super) async fn install(
        &self,
        id: &str,
        etymologies: bool,
    ) -> Result<DictionariesOverview, ConnectError> {
        let id = parse_id(id)?;
        let DictionaryId::Source { source, key } = &id else {
            return Err(ConnectError::not_found("dictionary not found"));
        };
        if self
            .service
            .catalogue_entry(*source, key)
            .await
            .map_err(service_error)?
            .is_none()
        {
            return Err(ConnectError::not_found("dictionary not found"));
        }
        if !self
            .service
            .can_install(*source, key)
            .await
            .map_err(service_error)?
        {
            return Err(service_error(DictionaryError::NotIncluded(key.clone())));
        }
        let etymologies = etymologies && source.info().offers_etymologies;
        let Some(queue) = self.queue.upgrade() else {
            return Err(ConnectError::unavailable("companion stopped"));
        };
        queue.add(id, etymologies);
        self.overview().await
    }

    pub(super) async fn cancel(&self, id: &str) -> Result<DictionariesOverview, ConnectError> {
        if let Ok(id) = parse_id(id)
            && let Some(queue) = self.queue.upgrade()
        {
            queue.cancel(&id);
        }
        self.overview().await
    }

    /// Deletes an installed or manually added dictionary. Deleting a Manually
    /// added dictionary also removes its stored language entry.
    ///
    /// A delete that has begun finishes even when the request is dropped.
    pub(super) async fn delete(&self, id: &str) -> Result<DictionariesOverview, ConnectError> {
        let id = parse_id(id)?;
        if self
            .queue
            .upgrade()
            .is_some_and(|queue| queue.is_active(&id))
        {
            return Err(ConnectError::failed_precondition(
                "dictionary is installing",
            ));
        }
        let service = self.service.clone();
        let languages = self.languages.clone();
        let hub = self.hub.clone();
        let task = crate::runtime::spawn(async move {
            service.delete(&id).await.map_err(service_error)?;
            if matches!(id, DictionaryId::Manual { .. })
                && let Some(languages) = &languages
                && let Err(error) = languages.set(id.to_string(), None).await
            {
                tracing::warn!(error = %error, "failed to remove dictionary languages");
            }
            notify_dictionaries(&hub);
            Ok::<(), ConnectError>(())
        });
        match task.await {
            Ok(result) => result?,
            Err(error) => {
                tracing::error!(error = %error, "dictionary delete task failed");
                return Err(ConnectError::internal("dictionary delete failed"));
            }
        }
        self.overview().await
    }
}

fn parse_id(id: &str) -> Result<DictionaryId, ConnectError> {
    id.parse()
        .map_err(|_| ConnectError::not_found("dictionary not found"))
}

fn language_text(value: Option<&str>) -> String {
    value.and_then(language::normalize).unwrap_or_default()
}

fn version_text(version: &str) -> String {
    if version.is_empty() || version == EPOCH_VERSION {
        String::new()
    } else {
        version.to_owned()
    }
}

fn timestamp(seconds: i64) -> Option<Timestamp> {
    Some(Timestamp {
        seconds,
        nanos: 0,
        ..Default::default()
    })
}

fn proto_source(source: Option<SourceId>) -> ProtoSource {
    match source {
        Some(SourceId::ReaderDictMonolingual) => ProtoSource::ReaderDictMonolingual,
        Some(SourceId::ReaderDictPaid) => ProtoSource::ReaderDictPaid,
        None => ProtoSource::Manual,
    }
}

fn proto_kind(kind: Option<DictionaryKind>) -> ProtoKind {
    match kind {
        Some(DictionaryKind::Monolingual) => ProtoKind::Monolingual,
        Some(DictionaryKind::Bilingual) => ProtoKind::Bilingual,
        Some(DictionaryKind::Universal) => ProtoKind::Universal,
        None => ProtoKind::Unspecified,
    }
}

fn proto_price(price: Price) -> ProtoPrice {
    ProtoPrice {
        cents: price.cents,
        currency: price.currency,
        ..Default::default()
    }
}

/// Name of a source dictionary for pages that do not know its languages.
fn source_label(name: Option<&str>, native_name: Option<&str>, key: &str) -> String {
    [name, native_name]
        .into_iter()
        .flatten()
        .find(|name| !name.is_empty())
        .unwrap_or(key)
        .to_owned()
}

fn manual_label(id: &DictionaryId) -> String {
    match id {
        DictionaryId::Manual { path } => path.rsplit('/').next().unwrap_or(path).to_owned(),
        DictionaryId::Source { key, .. } => key.clone(),
    }
}

fn available_proto(entry: CatalogueEntry, price: Option<Price>) -> AvailableDictionary {
    let source = entry.source.info();
    let kind = entry.kind();
    let from = if kind == Some(DictionaryKind::Universal) {
        String::new()
    } else {
        language_text(Some(&entry.from_lang))
    };
    let to = language_text(Some(&entry.to_lang));
    AvailableDictionary {
        website: (source.page)(&entry.key).unwrap_or_default(),
        id: DictionaryId::Source {
            source: entry.source,
            key: entry.key,
        }
        .to_string(),
        source: proto_source(Some(entry.source)).into(),
        from_language: from,
        to_language: to,
        headwords: entry.words,
        version: version_text(&entry.version),
        released: entry.released.and_then(timestamp).into(),
        offers_etymologies: source.offers_etymologies,
        licence: source.licence.unwrap_or_default().to_owned(),
        kind: proto_kind(kind).into(),
        price: price.map(proto_price).into(),
        ..Default::default()
    }
}

impl Dictionaries for DictionariesRpc {
    #[cfg_attr(
        not(feature = "tracing"),
        expect(
            clippy::manual_async_fn,
            reason = "an async fn cannot satisfy the generated trait's capture set"
        )
    )]
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn get_overview<'a>(
        &'a self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, GetDictionariesOverviewRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<DictionariesOverview> + Send + use<'a>>> + Send
    {
        async move { self.overview().await.and_then(connectrpc::Response::ok) }
    }

    #[cfg_attr(
        not(feature = "tracing"),
        expect(
            clippy::manual_async_fn,
            reason = "an async fn cannot satisfy the generated trait's capture set"
        )
    )]
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn list_available<'a>(
        &'a self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, ListAvailableRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<AvailableDictionaries> + Send + use<'a>>> + Send
    {
        async move {
            self.list_available()
                .await
                .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn refresh<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, RefreshRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<DictionariesOverview> + Send + use<'a>>> + Send
    {
        let only_if_due = request.only_if_due;
        async move {
            self.refresh(only_if_due)
                .await
                .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn get_install_options<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, GetInstallOptionsRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<InstallOptions> + Send + use<'a>>> + Send
    {
        let id = request.id.to_owned();
        async move {
            self.install_options(&id)
                .await
                .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn install<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, InstallDictionaryRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<DictionariesOverview> + Send + use<'a>>> + Send
    {
        let id = request.id.to_owned();
        let etymologies = request.etymologies;
        async move {
            self.install(&id, etymologies)
                .await
                .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn cancel<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, CancelInstallRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<DictionariesOverview> + Send + use<'a>>> + Send
    {
        let id = request.id.to_owned();
        async move { self.cancel(&id).await.and_then(connectrpc::Response::ok) }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn delete<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, DeleteDictionaryRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<DictionariesOverview> + Send + use<'a>>> + Send
    {
        let id = request.id.to_owned();
        async move { self.delete(&id).await.and_then(connectrpc::Response::ok) }
    }
}
