//! Companion-only DictionaryUploads service.
//!
//! Registered on the Companion listener only and needs the PIN. One upload
//! runs at a time, owned by the Companion listener session. Files are written
//! into a hidden staging folder below the dictionaries folder, validated there,
//! and published with one rename. An upload without a part for 60 seconds, a
//! cancelled upload, a refused upload, and an upload whose session ends are
//! discarded.

use super::DictionaryLanguages;
use crate::dictionary::upload::{self, MAX_PART_BYTES, PublishOutcome, StagedFile, UploadRefusal};
use crate::runtime::Job;
use crate::view::{Event, Hub};
use cadmus_api_proto::cadmus::api::public::v1::{
    CancelUploadRequest, CancelUploadResponse, DictionaryUploads, FinishUploadRequest,
    FinishUploadResponse, SendPartRequest, SendPartResponse, StartUploadRequest,
    StartUploadResponse, UploadRefusal as ProtoRefusal,
};
use cadmus_fs::RemovePathOnDrop;
use connectrpc::{ConnectError, Encodable, RequestContext, ServiceRequest, ServiceResult};
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Duration;
use tokio::io::{AsyncSeekExt as _, AsyncWriteExt as _};
use tokio::sync::Notify;

/// An upload without a part for 60 seconds is discarded.
const UPLOAD_TIMEOUT: Duration = Duration::from_secs(60);

struct ActiveUpload {
    id: String,
    name: String,
    language: String,
    slug: String,
    staging: PathBuf,
    files: Vec<StagedFile>,
    guard: RemovePathOnDrop,
    deadline: tokio::time::Instant,
}

#[derive(Default)]
struct Inner {
    active: Option<ActiveUpload>,
    finishing: bool,
}

struct UploadState {
    ops: tokio::sync::Mutex<()>,
    inner: Mutex<Inner>,
    wake: Notify,
    timeout: Duration,
    stopped: AtomicBool,
    #[cfg(test)]
    available_space: Mutex<Option<u64>>,
}

struct FinishingGuard {
    state: Arc<UploadState>,
}

impl Drop for FinishingGuard {
    fn drop(&mut self) {
        self.state.lock_inner().finishing = false;
        self.state.wake.notify_one();
    }
}

impl UploadState {
    fn lock_inner(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn available_override(&self) -> Option<u64> {
        #[cfg(test)]
        {
            *self
                .available_space
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
        }
        #[cfg(not(test))]
        {
            None
        }
    }
}

/// Owner of a session's upload state. The upload id and its hidden staging
/// folder belong to the Companion session. `stop` discards any running upload
/// and waits for its staging folder to be removed; dropping the session without
/// calling `stop` falls back to synchronous removal.
pub(super) struct UploadSession {
    state: Arc<UploadState>,
    worker: Option<Job<()>>,
}

impl UploadSession {
    /// Stops the session, discards any running upload, and waits for the
    /// staging folder to be removed.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    pub(super) async fn stop(mut self) {
        self.state.stopped.store(true, Ordering::Release);
        let active = self.state.lock_inner().active.take();
        if let Some(active) = active {
            active.guard.remove_if_armed().await;
        }
        self.worker.take();
    }
}

impl Drop for UploadSession {
    fn drop(&mut self) {
        self.state.stopped.store(true, Ordering::Release);
        let active = self.state.lock_inner().active.take();
        drop(active);
        self.worker.take();
    }
}

/// Companion-only DictionaryUploads handler. Registered on the Companion
/// listener only and needs the PIN.
pub(super) struct UploadRpc {
    dict_dir: PathBuf,
    hub: Hub,
    languages: Option<DictionaryLanguages>,
    state: Weak<UploadState>,
}

impl UploadRpc {
    pub(super) fn new(
        dict_dir: PathBuf,
        hub: Hub,
        languages: Option<DictionaryLanguages>,
    ) -> (Self, UploadSession) {
        Self::with_options(dict_dir, hub, languages, UPLOAD_TIMEOUT)
    }

    fn with_options(
        dict_dir: PathBuf,
        hub: Hub,
        languages: Option<DictionaryLanguages>,
        timeout: Duration,
    ) -> (Self, UploadSession) {
        let state = Arc::new(UploadState {
            ops: tokio::sync::Mutex::new(()),
            inner: Mutex::new(Inner::default()),
            wake: Notify::new(),
            timeout,
            stopped: AtomicBool::new(false),
            #[cfg(test)]
            available_space: Mutex::new(None),
        });
        let worker = spawn_timeout(Arc::clone(&state));
        let rpc = Self {
            dict_dir,
            hub,
            languages,
            state: Arc::downgrade(&state),
        };
        (
            rpc,
            UploadSession {
                state,
                worker: Some(worker),
            },
        )
    }

    #[cfg(test)]
    pub(super) fn for_test(dict_dir: PathBuf, hub: Hub) -> (Self, UploadSession) {
        Self::with_options(dict_dir, hub, None, UPLOAD_TIMEOUT)
    }

    #[cfg(test)]
    pub(super) fn for_test_with_timeout(
        dict_dir: PathBuf,
        hub: Hub,
        timeout: Duration,
    ) -> (Self, UploadSession) {
        Self::with_options(dict_dir, hub, None, timeout)
    }

    #[cfg(test)]
    pub(super) fn set_available_space(&self, bytes: u64) {
        if let Some(state) = self.state.upgrade() {
            *state
                .available_space
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(bytes);
        }
    }

    fn state(&self) -> Result<Arc<UploadState>, ConnectError> {
        self.state
            .upgrade()
            .ok_or_else(|| ConnectError::unavailable("companion stopped"))
    }

    /// Starts an upload. A second `Start` while one runs or finishes fails
    /// with `failed_precondition`. File types and sets, the name, duplicate
    /// names, the 512 MiB total and free space are checked before data is sent.
    pub(super) async fn start(
        &self,
        name: &str,
        language: &str,
        files: Vec<(String, u64)>,
    ) -> Result<StartUploadResponse, ConnectError> {
        let state = self.state()?;
        let _ops = state.ops.lock().await;
        {
            let inner = state.lock_inner();
            if inner.active.is_some() || inner.finishing {
                return Err(ConnectError::failed_precondition(
                    "another upload is running",
                ));
            }
        }
        let language = validate_language(language)?;
        let name = match upload::validate_name(name) {
            Ok(name) => name,
            Err(refusal) => return Ok(start_refused(refusal)),
        };
        let announced = match upload::validate_file_set(&files) {
            Ok(files) => files,
            Err(refusal) => return Ok(start_refused(refusal)),
        };
        let total = match upload::total_announced(&announced) {
            Ok(total) => total,
            Err(refusal) => return Ok(start_refused(refusal)),
        };
        let slug = upload::upload_slug(&name);
        match upload::manual_name_taken(&self.dict_dir, &name, &slug).await {
            Ok(true) => return Ok(start_refused(UploadRefusal::NameTaken)),
            Ok(false) => {}
            Err(_) => return Ok(start_refused(UploadRefusal::Storage)),
        }
        if let Err(refusal) =
            upload::ensure_space(&self.dict_dir, total, state.available_override()).await
        {
            return Ok(start_refused(refusal));
        }
        let upload_id = uuid::Uuid::now_v7().to_string();
        let staging = match upload::create_staging(&self.dict_dir, &upload_id).await {
            Ok(staging) => staging,
            Err(_) => return Ok(start_refused(UploadRefusal::Storage)),
        };
        let guard = RemovePathOnDrop::dir(staging.clone());
        let files = announced
            .into_iter()
            .enumerate()
            .map(|(index, file)| StagedFile {
                kind: file.kind,
                announced: file.size,
                written: 0,
                path: staging.join(format!("file-{index}")),
            })
            .collect();
        let deadline = tokio::time::Instant::now() + state.timeout;
        state.lock_inner().active = Some(ActiveUpload {
            id: upload_id.clone(),
            name,
            language,
            slug,
            staging,
            files,
            guard,
            deadline,
        });
        state.wake.notify_one();
        Ok(StartUploadResponse {
            upload: upload_id,
            max_part_bytes: MAX_PART_BYTES,
            ..Default::default()
        })
    }

    pub(super) async fn send_part(
        &self,
        upload: &str,
        file: u32,
        offset: u64,
        data: &[u8],
    ) -> Result<SendPartResponse, ConnectError> {
        let state = self.state()?;
        let _ops = state.ops.lock().await;
        if data.len() > MAX_PART_BYTES as usize {
            return Err(ConnectError::invalid_argument(
                "part exceeds max_part_bytes",
            ));
        }
        let path = {
            let mut inner = state.lock_inner();
            let Some(active) = inner.active.as_mut() else {
                return Err(ConnectError::not_found("upload not found"));
            };
            if active.id != upload {
                return Err(ConnectError::not_found("upload not found"));
            }
            let Some(staged) = active.files.get_mut(file as usize) else {
                return Err(ConnectError::invalid_argument("unknown file"));
            };
            if offset != staged.written {
                return Err(ConnectError::invalid_argument(
                    "offset is not the end of the file",
                ));
            }
            let len = u64::try_from(data.len())
                .map_err(|_| ConnectError::invalid_argument("part too large"))?;
            if len > staged.announced.saturating_sub(staged.written) {
                return Err(ConnectError::invalid_argument(
                    "data exceeds announced size",
                ));
            }
            staged.path.clone()
        };
        let written = async {
            let mut opened = tokio::fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .write(true)
                .open(&path)
                .await
                .map_err(|_| ConnectError::internal("upload write failed"))?;
            opened
                .set_len(offset)
                .await
                .map_err(|_| ConnectError::internal("upload write failed"))?;
            opened
                .seek(std::io::SeekFrom::Start(offset))
                .await
                .map_err(|_| ConnectError::internal("upload write failed"))?;
            if !data.is_empty() {
                opened
                    .write_all(data)
                    .await
                    .map_err(|_| ConnectError::internal("upload write failed"))?;
            }
            opened
                .flush()
                .await
                .map_err(|_| ConnectError::internal("upload write failed"))?;
            Ok::<(), ConnectError>(())
        }
        .await;
        if let Err(error) = written {
            discard_active(&state, upload).await;
            return Err(error);
        }
        {
            let mut inner = state.lock_inner();
            let Some(active) = inner.active.as_mut() else {
                return Err(ConnectError::not_found("upload not found"));
            };
            if active.id != upload {
                return Err(ConnectError::not_found("upload not found"));
            }
            let Some(staged) = active.files.get_mut(file as usize) else {
                return Err(ConnectError::not_found("upload not found"));
            };
            staged.written += data.len() as u64;
            active.deadline = tokio::time::Instant::now() + state.timeout;
        }
        state.wake.notify_one();
        Ok(SendPartResponse::default())
    }

    /// Validates the staged files and publishes the dictionary with one
    /// rename. The chosen language is stored through the main loop as if it
    /// were set by hand, then reindexing and reloading are requested.
    pub(super) async fn finish(&self, upload: &str) -> Result<FinishUploadResponse, ConnectError> {
        let state = self.state()?;
        let active = {
            let _ops = state.ops.lock().await;
            let mut inner = state.lock_inner();
            match inner.active.as_ref() {
                Some(active) if active.id == upload => {
                    let active = inner.active.take();
                    inner.finishing = true;
                    active
                }
                _ => return Err(ConnectError::not_found("upload not found")),
            }
        };
        let Some(active) = active else {
            return Err(ConnectError::not_found("upload not found"));
        };
        state.wake.notify_one();
        let dict_dir = self.dict_dir.clone();
        let hub = self.hub.clone();
        let languages = self.languages.clone();
        let available = state.available_override();
        let task_state = Arc::clone(&state);
        let task = crate::runtime::spawn(async move {
            let _finishing = FinishingGuard {
                state: Arc::clone(&task_state),
            };
            let ActiveUpload {
                id: _,
                name,
                language,
                slug,
                staging,
                files,
                guard,
                deadline: _,
            } = active;
            let alive_state = Arc::clone(&task_state);
            let outcome = upload::publish_upload(
                &dict_dir,
                &staging,
                &slug,
                &name,
                &files,
                available,
                move || !alive_state.stopped.load(Ordering::Acquire),
            )
            .await;
            match outcome {
                Ok(PublishOutcome::Published(dictionary)) => {
                    guard.remove_if_armed().await;
                    if !language.is_empty()
                        && let Some(languages) = &languages
                        && let Err(error) =
                            languages.set(dictionary.to_string(), Some(language)).await
                    {
                        tracing::warn!(error = %error, "failed to store dictionary language");
                    }
                    hub.send(Event::ReindexDictionaries.into()).ok();
                    hub.send(Event::ReloadDictionaries.into()).ok();
                    Ok(FinishUploadResponse {
                        dictionary: dictionary.to_string(),
                        ..Default::default()
                    })
                }
                Ok(PublishOutcome::Discarded) => {
                    guard.remove_if_armed().await;
                    Err(ConnectError::unavailable("companion stopped"))
                }
                Err(refusal) => {
                    guard.remove_if_armed().await;
                    Ok(FinishUploadResponse {
                        refusal: proto_refusal(refusal).into(),
                        ..Default::default()
                    })
                }
            }
        });
        task.await
            .map_err(|_| ConnectError::internal("dictionary upload finish failed"))?
    }

    pub(super) async fn cancel(&self, upload: &str) -> Result<CancelUploadResponse, ConnectError> {
        let state = self.state()?;
        let _ops = state.ops.lock().await;
        let removed = {
            let mut inner = state.lock_inner();
            if inner
                .active
                .as_ref()
                .is_some_and(|active| active.id == upload)
            {
                inner.active.take()
            } else {
                None
            }
        };
        if let Some(active) = removed {
            active.guard.remove_if_armed().await;
        }
        state.wake.notify_one();
        Ok(CancelUploadResponse::default())
    }
}

async fn discard_active(state: &UploadState, upload: &str) {
    let removed = {
        let mut inner = state.lock_inner();
        if inner
            .active
            .as_ref()
            .is_some_and(|active| active.id == upload)
        {
            inner.active.take()
        } else {
            None
        }
    };
    if let Some(active) = removed {
        active.guard.remove_if_armed().await;
    }
    state.wake.notify_one();
}

fn spawn_timeout(state: Arc<UploadState>) -> Job<()> {
    Job::spawn(move |cancel| async move {
        loop {
            let deadline = state
                .lock_inner()
                .active
                .as_ref()
                .map(|active| active.deadline);
            let Some(deadline) = deadline else {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => break,
                    _ = state.wake.notified() => {}
                }
                continue;
            };
            tokio::select! {
                biased;
                _ = cancel.cancelled() => break,
                _ = state.wake.notified() => continue,
                _ = tokio::time::sleep_until(deadline) => {
                    let _ops = state.ops.lock().await;
                    let expired = {
                        let mut inner = state.lock_inner();
                        let timed_out = inner
                            .active
                            .as_ref()
                            .is_some_and(|active| active.deadline <= tokio::time::Instant::now());
                        if timed_out {
                            inner.active.take()
                        } else {
                            None
                        }
                    };
                    if let Some(active) = expired {
                        active.guard.remove_if_armed().await;
                    }
                }
            }
        }
    })
}

fn validate_language(language: &str) -> Result<String, ConnectError> {
    let trimmed = language.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    crate::dictionary::language::normalize(trimmed)
        .ok_or_else(|| ConnectError::invalid_argument("invalid language"))
}

fn start_refused(refusal: UploadRefusal) -> StartUploadResponse {
    StartUploadResponse {
        refusal: proto_refusal(refusal).into(),
        ..Default::default()
    }
}

fn proto_refusal(refusal: UploadRefusal) -> ProtoRefusal {
    match refusal {
        UploadRefusal::FileType => ProtoRefusal::FileType,
        UploadRefusal::FileSet => ProtoRefusal::FileSet,
        UploadRefusal::Name => ProtoRefusal::Name,
        UploadRefusal::NameTaken => ProtoRefusal::NameTaken,
        UploadRefusal::TooLarge => ProtoRefusal::TooLarge,
        UploadRefusal::InsufficientSpace => ProtoRefusal::InsufficientSpace,
        UploadRefusal::Unreadable => ProtoRefusal::Unreadable,
        UploadRefusal::Storage => ProtoRefusal::Storage,
    }
}

impl DictionaryUploads for UploadRpc {
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn start<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, StartUploadRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<StartUploadResponse> + Send + use<'a>>> + Send
    {
        let request = request.to_owned_message();
        let files = request
            .files
            .into_iter()
            .map(|file| (file.name, file.size_bytes))
            .collect();
        let name = request.name;
        let language = request.language;
        async move {
            self.start(&name, &language, files)
                .await
                .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn send_part<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, SendPartRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<SendPartResponse> + Send + use<'a>>> + Send
    {
        let request = request.to_owned_message();
        async move {
            self.send_part(&request.upload, request.file, request.offset, &request.data)
                .await
                .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn finish<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, FinishUploadRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<FinishUploadResponse> + Send + use<'a>>> + Send
    {
        let request = request.to_owned_message();
        async move {
            self.finish(&request.upload)
                .await
                .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn cancel<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, CancelUploadRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<CancelUploadResponse> + Send + use<'a>>> + Send
    {
        let request = request.to_owned_message();
        async move {
            self.cancel(&request.upload)
                .await
                .and_then(connectrpc::Response::ok)
        }
    }
}

#[cfg(test)]
mod tests;
