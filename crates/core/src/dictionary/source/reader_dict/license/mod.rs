//! Purchases, restores and license checks of reader.dict.
//!
//! Buying is specific to reader.dict, so all of it belongs to that source and
//! lives here. The RPC handler only maps results to messages. The license calls
//! use the same `ReaderDict` client as the catalogue, prices and files.

mod api;
mod follow;
mod store;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use secrecy::SecretString;
use tokio::sync::{Mutex, Notify};

use super::ReaderDict;
use crate::db::Database;
use crate::db::types::UnixTimestamp;
use crate::dictionary::registry::Db;
use crate::dictionary::source::reader_dict_address;
use crate::dictionary::{DictionaryError, DictionaryId, DictionaryKind, SourceId};
use crate::encryption::Encryption;
use crate::runtime::Job;

use store::{LicenseStore, TokenState};

/// How often reader.dict asks apps to check a pending payment.
const DEFAULT_CHECK_INTERVAL: Duration = Duration::from_secs(10);
/// How long a reader.dict code can be used. The answer does not say it, so
/// Cadmus sets the end to one hour after it asked for the code. The device
/// clock decides when that hour is over.
const CODE_LIFETIME: Duration = Duration::from_secs(60 * 60);

/// Status of one dictionary in the reader.dict license.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LicenseStatus {
    /// Requested, but not paid yet.
    Pending,
    /// Bought and usable.
    Active,
    /// Refunded.
    Revoked,
    /// A status this version does not know.
    Unknown,
    /// Flagged after reader.dict rejected the license; can be restored or
    /// removed.
    NeedsRestore,
}

/// One dictionary of the license, as reader.dict names it, such as `es-fr`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LicenseItem {
    pub(crate) dictionary: String,
    pub(crate) status: LicenseStatus,
    pub(crate) purchase: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RequestKind {
    Purchase { dictionary: String },
    Restore,
}

/// A Purchase or Restore whose code is waiting to be used.
///
/// `code` and `url` are stored in plain text because they open nothing and are
/// meant to be shown to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingRequest {
    pub(crate) kind: RequestKind,
    pub(crate) code: String,
    pub(crate) url: Option<String>,
    pub(crate) deadline: UnixTimestamp,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum LicenseError {
    #[error("dictionary is not sold")]
    NotSold,
    #[error("dictionary not found")]
    NotFound,
    #[error("catalogue error: {0}")]
    Catalogue(String),
    #[error("license rejected")]
    Rejected,
    #[error("dictionary already active")]
    AlreadyActive,
    #[error("rate limited")]
    RateLimited(Duration),
    #[error("unsafe payment address")]
    UnsafeAddress,
    #[error("encryption unavailable")]
    EncryptionUnavailable,
    #[error("network error: {0}")]
    Network(String),
    #[error("service error: {0}")]
    Service(String),
    #[error("storage error: {0}")]
    Storage(String),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct LicenseSnapshot {
    pub(crate) items: Vec<LicenseItem>,
    pub(crate) requests: Vec<PendingRequest>,
    pub(crate) rejected: bool,
}

struct Inner {
    lock: Mutex<Option<tokio::time::Instant>>,
    store: LicenseStore,
    catalogue: Db,
    source: ReaderDict,
    wake: Notify,
    check_interval_nanos: AtomicU64,
}

/// The reader.dict license of one base address.
///
/// Shared by `ReaderDictRpc` and `DictionariesRpc`. One object owns the
/// license store, a `ReaderDict` client and one mutex. Creating a Purchase,
/// creating a Restore and checking the license all take that mutex, so two
/// browser requests cannot create two Purchases. The license, its items and
/// pending requests are stored per origin, which is the base address.
#[derive(Clone)]
pub(crate) struct ReaderDictLicense {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for ReaderDictLicense {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReaderDictLicense").finish_non_exhaustive()
    }
}

impl ReaderDictLicense {
    /// Creates the license for the configured reader.dict address.
    pub(crate) fn new(
        database: &Database,
        encryption: &Encryption,
    ) -> Result<Self, DictionaryError> {
        Self::at(database, encryption, &reader_dict_address())
    }

    /// Creates the license for `base_url`, which is its origin.
    ///
    /// Release builds use `https://www.reader-dict.com`. Emulator and test
    /// builds take `CADMUS_READER_DICT_URL` at run time, then the value saved
    /// at build time, and both reader.dict sources use the result.
    pub(crate) fn at(
        database: &Database,
        encryption: &Encryption,
        base_url: &str,
    ) -> Result<Self, DictionaryError> {
        let source = ReaderDict::new(base_url, SourceId::ReaderDictPaid)?;
        let store = LicenseStore::new(database, encryption, base_url);
        Ok(Self {
            inner: Arc::new(Inner {
                lock: Mutex::new(None),
                store,
                catalogue: Db::new(database),
                source,
                wake: Notify::new(),
                check_interval_nanos: AtomicU64::new(DEFAULT_CHECK_INTERVAL.as_nanos() as u64),
            }),
        })
    }

    /// Returns the stored license items, pending requests and rejected flag
    /// without using the network. An unreadable token is treated as rejected.
    pub(crate) async fn snapshot(&self) -> Result<LicenseSnapshot, LicenseError> {
        if self.unreadable_unrejected().await? {
            let _guard = self.inner.lock.lock().await;
            self.reject_unreadable_locked().await?;
        }
        self.inner.store.snapshot().await
    }

    async fn unreadable_unrejected(&self) -> Result<bool, LicenseError> {
        Ok(!self.inner.store.is_rejected().await?
            && matches!(self.inner.store.token().await?, TokenState::Unreadable))
    }

    async fn reject_unreadable_locked(&self) -> Result<(), LicenseError> {
        if self.unreadable_unrejected().await? {
            self.inner.store.reject().await?;
        }
        Ok(())
    }

    /// Whether the license lists `dictionary` as active. A flagged item never
    /// counts as active, so no download, install or update is offered and it
    /// does not count as already owned.
    pub(crate) async fn is_active(&self, dictionary: &str) -> Result<bool, LicenseError> {
        if self.inner.store.is_rejected().await? {
            return Ok(false);
        }
        let items = self.inner.store.items().await?;
        Ok(items
            .iter()
            .any(|item| item.dictionary == dictionary && item.status == LicenseStatus::Active))
    }

    /// Returns the saved token, or `None` after the license was rejected so a
    /// rejected token is not sent until another token replaces it.
    pub(crate) async fn token(&self) -> Result<Option<SecretString>, LicenseError> {
        if self.inner.store.is_rejected().await? {
            return Ok(None);
        }
        match self.inner.store.token().await? {
            TokenState::Saved(token) => Ok(Some(token)),
            TokenState::Missing | TokenState::Unreadable | TokenState::Unavailable => Ok(None),
        }
    }

    /// Buys the dictionary `id`, which has to be in the stored catalogue of
    /// the paid source. `locale` is sent only when it is a valid one.
    ///
    /// Takes the license mutex and returns a stored pending Purchase for the
    /// same dictionary without sending a request. Otherwise it tests
    /// encryption with a probe value, failing with `EncryptionUnavailable`
    /// before a Purchase exists, sends the stored token as a bearer token when
    /// there is one, and saves the returned token and pending request in one
    /// transaction. The page sees the code only after that transaction commits.
    pub(crate) async fn start_purchase(
        &self,
        id: &DictionaryId,
        locale: &str,
    ) -> Result<(), LicenseError> {
        let DictionaryId::Source {
            source: source @ SourceId::ReaderDictPaid,
            key,
        } = id
        else {
            return Err(LicenseError::NotSold);
        };
        let kind = self
            .inner
            .catalogue
            .catalogue_entry(*source, key)
            .await
            .map_err(|error| LicenseError::Catalogue(error.to_string()))?
            .and_then(|entry| entry.kind())
            .ok_or(LicenseError::NotFound)?;
        self.request_purchase(key, kind, valid_locale(locale)).await
    }

    async fn request_purchase(
        &self,
        dictionary: &str,
        kind: DictionaryKind,
        locale: Option<&str>,
    ) -> Result<(), LicenseError> {
        let mut guard = self.inner.lock.lock().await;
        let stored = self.inner.store.requests().await?;
        if stored.iter().any(|request| {
            matches!(
                &request.kind,
                RequestKind::Purchase { dictionary: pending } if pending.as_str() == dictionary
            )
        }) {
            return Ok(());
        }
        creation_wait(&mut guard)?;
        if !self.inner.store.can_encrypt() {
            return Err(LicenseError::EncryptionUnavailable);
        }
        let token = self.request_token().await?;
        match self
            .inner
            .source
            .create_purchase(token.as_ref(), dictionary, kind, locale)
            .await
        {
            Ok(created) => {
                let request = PendingRequest {
                    kind: RequestKind::Purchase {
                        dictionary: dictionary.to_owned(),
                    },
                    code: created.code,
                    url: created.url,
                    deadline: deadline_after(CODE_LIFETIME),
                };
                self.inner
                    .store
                    .save_created(created.token.as_ref(), &request)
                    .await?;
                self.inner.wake.notify_one();
                Ok(())
            }
            Err(LicenseError::AlreadyActive) => {
                self.check_locked().await?;
                Ok(())
            }
            Err(LicenseError::Rejected) => {
                self.inner.store.reject().await?;
                Err(LicenseError::Rejected)
            }
            Err(LicenseError::RateLimited(wait)) => {
                *guard = Some(tokio::time::Instant::now() + wait);
                Err(LicenseError::RateLimited(wait))
            }
            Err(error) => Err(error),
        }
    }

    /// Creates a Restore, with or without a saved license.
    ///
    /// Always creates a new Restore. If one is pending, it checks the license
    /// once first, so the result of the old code is not taken for the new one.
    /// A successful check or a rejected license continues with the new code.
    /// Any other failed check sends no POST, keeps the old code and returns its
    /// error. Uses the same encryption test and one-transaction save as
    /// [`Self::start_purchase`].
    pub(crate) async fn start_restore(&self) -> Result<(), LicenseError> {
        let mut guard = self.inner.lock.lock().await;
        creation_wait(&mut guard)?;
        let stored = self.inner.store.requests().await?;
        let has_restore = stored
            .iter()
            .any(|request| matches!(&request.kind, RequestKind::Restore));
        if has_restore {
            match self.check_locked().await {
                Ok(()) | Err(LicenseError::Rejected) => {}
                Err(LicenseError::RateLimited(wait)) => {
                    *guard = Some(tokio::time::Instant::now() + wait);
                    return Err(LicenseError::RateLimited(wait));
                }
                Err(error) => return Err(error),
            }
        }
        if !self.inner.store.can_encrypt() {
            return Err(LicenseError::EncryptionUnavailable);
        }
        let token = self.request_token().await?;
        match self.inner.source.create_restore(token.as_ref()).await {
            Ok(created) => {
                let request = PendingRequest {
                    kind: RequestKind::Restore,
                    code: created.code,
                    url: created.url,
                    deadline: deadline_after(CODE_LIFETIME),
                };
                self.inner
                    .store
                    .save_created(created.token.as_ref(), &request)
                    .await?;
                self.inner.wake.notify_one();
                Ok(())
            }
            Err(LicenseError::AlreadyActive) => {
                self.check_locked().await?;
                Ok(())
            }
            Err(LicenseError::Rejected) => {
                self.inner.store.reject().await?;
                Err(LicenseError::Rejected)
            }
            Err(LicenseError::RateLimited(wait)) => {
                *guard = Some(tokio::time::Instant::now() + wait);
                Err(LicenseError::RateLimited(wait))
            }
            Err(error) => Err(error),
        }
    }

    /// Checks the license now, taking the license mutex.
    pub(crate) async fn check(&self) -> Result<(), LicenseError> {
        let _guard = self.inner.lock.lock().await;
        self.check_locked().await
    }

    /// Deletes one flagged item without using the network, keeps installed
    /// files, and fails with `NotFound` when no flagged item has that ID.
    pub(crate) async fn remove_purchase(&self, id: &DictionaryId) -> Result<(), LicenseError> {
        let dictionary = license_dictionary_key(id).ok_or(LicenseError::NotFound)?;
        let _guard = self.inner.lock.lock().await;
        if self.inner.store.remove_flagged(&dictionary).await? {
            Ok(())
        } else {
            Err(LicenseError::NotFound)
        }
    }

    /// Returns the background job that checks the license while a Purchase or
    /// Restore is pending, whether or not a browser is open.
    ///
    /// It checks at once when a stored request exists, then every 10 seconds.
    /// A failed check does not end the wait. A `429` moves the next check by
    /// `Retry-After` seconds, 60 without the header and never under 5. The
    /// shared HTTP client waits out only a `Retry-After` of up to 20 seconds
    /// itself, so a longer wait reaches the job at once; it never repeats a
    /// `POST`. Dropping the job stops it; a later Companion session starts it
    /// again and finds the stored request.
    pub(crate) fn follow(&self) -> Job<()> {
        follow::spawn(self)
    }

    async fn request_token(&self) -> Result<Option<SecretString>, LicenseError> {
        let rejected = self.inner.store.is_rejected().await?;
        match self.inner.store.token().await? {
            TokenState::Saved(token) if !rejected => Ok(Some(token)),
            TokenState::Saved(_) | TokenState::Missing => Ok(None),
            TokenState::Unreadable => {
                if !rejected {
                    self.inner.store.reject().await?;
                }
                Ok(None)
            }
            TokenState::Unavailable => Err(LicenseError::EncryptionUnavailable),
        }
    }

    /// An unreadable token is treated as rejected, so its requests are dropped
    /// and its dictionaries can be restored or removed.
    ///
    /// A successful answer updates the stored items and requests. A rejection
    /// goes through `store::LicenseStore::reject`. Every other failed answer
    /// changes nothing.
    async fn check_locked(&self) -> Result<(), LicenseError> {
        if self.inner.store.is_rejected().await? {
            return Ok(());
        }
        let before = self.inner.store.items().await?;
        let pending = self.inner.store.requests().await?;
        let token = match self.inner.store.token().await? {
            TokenState::Saved(token) => token,
            TokenState::Unreadable => {
                self.inner.store.reject().await?;
                return Ok(());
            }
            TokenState::Missing | TokenState::Unavailable => return Ok(()),
        };
        let items = match self.inner.source.license(&token).await {
            Ok(items) => items,
            Err(LicenseError::Rejected) => {
                self.inner.store.reject().await?;
                return Err(LicenseError::Rejected);
            }
            Err(error) => return Err(error),
        };
        let now = UnixTimestamp::now();
        let ended: Vec<RequestKind> = pending
            .iter()
            .filter(|request| request_ended(request, &items, &before, &pending, now))
            .map(|request| request.kind.clone())
            .collect();
        self.inner.store.save_check(&items, &ended).await?;
        Ok(())
    }

    pub(super) fn check_interval(&self) -> Duration {
        Duration::from_nanos(self.inner.check_interval_nanos.load(Ordering::Relaxed))
    }

    #[cfg(test)]
    fn set_check_interval(&self, interval: Duration) {
        self.inner
            .check_interval_nanos
            .store(interval.as_nanos() as u64, Ordering::Relaxed);
    }
}

fn deadline_after(lifetime: Duration) -> UnixTimestamp {
    let now = i64::from(UnixTimestamp::now());
    let seconds = i64::try_from(lifetime.as_secs()).unwrap_or(i64::MAX);
    UnixTimestamp::from(now.saturating_add(seconds))
}

/// After a `429` on a creation, further creations are refused until the wait
/// in `Retry-After` has passed.
fn creation_wait(guard: &mut Option<tokio::time::Instant>) -> Result<(), LicenseError> {
    let Some(until) = *guard else {
        return Ok(());
    };
    let now = tokio::time::Instant::now();
    if now < until {
        return Err(LicenseError::RateLimited(until - now));
    }
    *guard = None;
    Ok(())
}

/// A Purchase ends when the license answer lists its dictionary as `active` or
/// `revoked`, or does not list it at all. An unknown status ends it only when
/// its code expires.
///
/// A Restore has no entry of its own. It ends when a dictionary is `active`
/// that was not `active` before and is not the dictionary of a pending
/// Purchase, or when its code expires.
fn request_ended(
    request: &PendingRequest,
    items: &[LicenseItem],
    before: &[LicenseItem],
    pending: &[PendingRequest],
    now: UnixTimestamp,
) -> bool {
    match &request.kind {
        RequestKind::Purchase { dictionary } => {
            match items.iter().find(|item| &item.dictionary == dictionary) {
                None => true,
                Some(item) => match item.status {
                    LicenseStatus::Active | LicenseStatus::Revoked => true,
                    LicenseStatus::Pending | LicenseStatus::NeedsRestore => false,
                    LicenseStatus::Unknown => now >= request.deadline,
                },
            }
        }
        RequestKind::Restore => {
            if now >= request.deadline {
                return true;
            }
            items.iter().any(|item| {
                item.status == LicenseStatus::Active
                    && !before.iter().any(|old| {
                        old.dictionary == item.dictionary && old.status == LicenseStatus::Active
                    })
                    && !pending.iter().any(|other| {
                        matches!(
                            &other.kind,
                            RequestKind::Purchase { dictionary } if dictionary == &item.dictionary
                        )
                    })
            })
        }
    }
}

fn valid_locale(locale: &str) -> Option<&str> {
    let parts_valid = locale
        .split('-')
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_alphabetic()));
    ((2..=8).contains(&locale.len()) && parts_valid).then_some(locale)
}

/// Maps an ID back to the dictionary name of the license.
fn license_dictionary_key(id: &DictionaryId) -> Option<String> {
    let DictionaryId::Source { source, key } = id else {
        return None;
    };
    Some(match source {
        SourceId::ReaderDictPaid => key.clone(),
        SourceId::ReaderDictMonolingual => format!("{key}-{key}"),
    })
}

/// Maps a dictionary of the license to its ID: `es-fr` to the paid source,
/// `fr-fr` to the free source's `fr`. A bundled free dictionary therefore maps
/// to the same ID as the free source's dictionary and is never installed twice.
pub(crate) fn license_dictionary_id(dictionary: &str) -> Option<DictionaryId> {
    let (from, to) = dictionary.split_once('-')?;
    if from == to {
        let source = SourceId::ReaderDictMonolingual;
        (source.info().languages)(from)?;
        return Some(DictionaryId::Source {
            source,
            key: from.to_owned(),
        });
    }
    let source = SourceId::ReaderDictPaid;
    (source.info().languages)(dictionary)?;
    Some(DictionaryId::Source {
        source,
        key: dictionary.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary::test_support::{Reply, spawn_delayed_server, spawn_server};
    use std::sync::Mutex as StdMutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::time::Instant;

    fn json(status: &'static str, body: String) -> Reply {
        Reply {
            status,
            headers: vec![("Content-Type".to_owned(), "application/json".to_owned())],
            body: body.into_bytes(),
        }
    }

    fn html() -> Reply {
        Reply {
            status: "200 OK",
            headers: vec![("Content-Type".to_owned(), "text/html".to_owned())],
            body: b"<html><body>Sign in to Wi-Fi</body></html>".to_vec(),
        }
    }

    fn purchase_body(token: Option<&str>) -> String {
        purchase_body_with_code(token, "WDJB-MJHT")
    }

    fn purchase_body_with_code(token: Option<&str>, code: &str) -> String {
        let token = token
            .map(|token| format!(r#""token":"{token}","#))
            .unwrap_or_default();
        format!(
            r#"{{"purchase":"01KDCX",{token}"code":"{code}","url":"https://www.reader-dict.com/device/{code}"}}"#
        )
    }

    fn restore_body(token: Option<&str>) -> String {
        let token = token
            .map(|token| format!(r#""token":"{token}","#))
            .unwrap_or_default();
        format!(r#"{{{token}"code":"WDJB-MJHT"}}"#)
    }

    fn license_body(items: &[(&str, &str)]) -> String {
        let entries = items
            .iter()
            .map(|(dictionary, status)| {
                format!(r#"{{"id":"{dictionary}","status":"{status}","purchase":"01KDCX"}}"#)
            })
            .collect::<Vec<_>>()
            .join(",");
        format!(r#"{{"dictionaries":[{entries}]}}"#)
    }

    fn request_line(request: &str) -> &str {
        request.lines().next().unwrap_or("")
    }

    fn has_authorization(request: &str) -> bool {
        request
            .lines()
            .any(|line| line.to_ascii_lowercase().starts_with("authorization:"))
    }

    async fn test_service(base_url: &str, encryption: Encryption) -> (Database, ReaderDictLicense) {
        let mut database = Database::new(":memory:").await.expect("database");
        database.init_for_test(0).await.expect("migrations");
        let service = ReaderDictLicense::at(&database, &encryption, base_url).expect("service");
        (database, service)
    }

    fn future_deadline() -> UnixTimestamp {
        UnixTimestamp::from(i64::from(UnixTimestamp::now()) + 3600)
    }

    fn purchase_request(dictionary: &str, deadline: UnixTimestamp) -> PendingRequest {
        PendingRequest {
            kind: RequestKind::Purchase {
                dictionary: dictionary.to_owned(),
            },
            code: format!("P-{dictionary}"),
            url: Some("https://www.reader-dict.com/device/WDJB-MJHT".to_owned()),
            deadline,
        }
    }

    fn restore_request(deadline: UnixTimestamp) -> PendingRequest {
        PendingRequest {
            kind: RequestKind::Restore,
            code: "R-CODE".to_owned(),
            url: None,
            deadline,
        }
    }

    fn secret(value: &str) -> SecretString {
        SecretString::from(value.to_owned())
    }

    async fn wait_until(mut condition: impl FnMut() -> bool, timeout: Duration) {
        let started = Instant::now();
        while !condition() {
            assert!(started.elapsed() < timeout, "condition not met in time");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// Waits until the job stored an answer that ends every request. A read
    /// during its transaction fails in the shared in-memory database, so an
    /// error counts as not yet.
    async fn wait_until_no_requests(service: &ReaderDictLicense) {
        let started = Instant::now();
        while !service
            .snapshot()
            .await
            .is_ok_and(|snapshot| snapshot.requests.is_empty())
        {
            assert!(
                started.elapsed() < Duration::from_secs(2),
                "requests still pending"
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn snapshot_is_consistent_with_a_payment_check() {
        let dir = tempfile::TempDir::new().expect("database dir");
        let mut database = Database::new(dir.path().join("cadmus.sqlite"))
            .await
            .expect("database");
        database.init_for_test(0).await.expect("migrations");
        let service = ReaderDictLicense::at(
            &database,
            &Encryption::development(),
            "https://example.test",
        )
        .expect("service");
        let deadline = future_deadline();
        let pending_item = LicenseItem {
            dictionary: "es-fr".to_owned(),
            status: LicenseStatus::Pending,
            purchase: None,
        };
        let active_item = LicenseItem {
            dictionary: "es-fr".to_owned(),
            status: LicenseStatus::Active,
            purchase: Some("01KDCX".to_owned()),
        };
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("es-fr", deadline),
            )
            .await
            .expect("seed request");
        service
            .inner
            .store
            .save_check(std::slice::from_ref(&pending_item), &[])
            .await
            .expect("seed item");

        let stop = Arc::new(AtomicBool::new(false));
        let reader = {
            let service = service.clone();
            let stop = stop.clone();
            tokio::spawn(async move {
                while !stop.load(Ordering::Relaxed) {
                    let snapshot = service.snapshot().await.expect("snapshot");
                    let active = snapshot.items.iter().any(|item| {
                        item.dictionary == "es-fr" && item.status == LicenseStatus::Active
                    });
                    let pending = snapshot.requests.iter().any(|request| {
                        matches!(
                            &request.kind,
                            RequestKind::Purchase { dictionary } if dictionary == "es-fr"
                        )
                    });
                    assert!(
                        active || pending,
                        "snapshot missed both the active item and the pending purchase"
                    );
                }
            })
        };

        for _ in 0..300 {
            service
                .inner
                .store
                .save_check(
                    std::slice::from_ref(&active_item),
                    &[RequestKind::Purchase {
                        dictionary: "es-fr".to_owned(),
                    }],
                )
                .await
                .expect("payment");
            service
                .inner
                .store
                .save_created(
                    Some(&secret("rd_saved")),
                    &purchase_request("es-fr", deadline),
                )
                .await
                .expect("reset request");
            service
                .inner
                .store
                .save_check(std::slice::from_ref(&pending_item), &[])
                .await
                .expect("reset item");
        }
        stop.store(true, Ordering::Relaxed);
        reader.await.expect("snapshot reader");
    }

    #[tokio::test]
    async fn simultaneous_purchases_send_one_post() {
        let raw = Arc::new(StdMutex::new(Vec::new()));
        let recorded = raw.clone();
        let url = spawn_delayed_server(
            move |method, request| {
                recorded
                    .lock()
                    .unwrap()
                    .push(format!("{method} {}", request_line(request)));
                if method == "POST" {
                    json("200 OK", purchase_body(Some("rd_one")))
                } else {
                    json("200 OK", license_body(&[]))
                }
            },
            Duration::from_millis(100),
        )
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        let (first, second) = tokio::join!(
            service.request_purchase("es-fr", DictionaryKind::Bilingual, Some("en")),
            service.request_purchase("es-fr", DictionaryKind::Bilingual, Some("en")),
        );
        first.expect("first purchase");
        second.expect("second purchase");
        let posts = raw
            .lock()
            .unwrap()
            .iter()
            .filter(|line| line.starts_with("POST "))
            .count();
        assert_eq!(posts, 1);
        assert_eq!(
            service.snapshot().await.expect("snapshot").requests.len(),
            1
        );
    }

    #[tokio::test]
    async fn pending_purchase_is_reused_without_a_request() {
        let posts = Arc::new(AtomicUsize::new(0));
        let counter = posts.clone();
        let url = spawn_server(move |method, _| {
            if method == "POST" {
                counter.fetch_add(1, Ordering::Relaxed);
                json("200 OK", purchase_body(Some("rd_one")))
            } else {
                json("200 OK", license_body(&[]))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .request_purchase("es-fr", DictionaryKind::Bilingual, None)
            .await
            .expect("first purchase");
        service
            .request_purchase("es-fr", DictionaryKind::Bilingual, None)
            .await
            .expect("pending purchase");
        assert_eq!(posts.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn unavailable_encryption_sends_no_request() {
        let posts = Arc::new(AtomicUsize::new(0));
        let counter = posts.clone();
        let url = spawn_server(move |method, _| {
            if method == "POST" {
                counter.fetch_add(1, Ordering::Relaxed);
            }
            json("200 OK", purchase_body(Some("rd_one")))
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::unavailable()).await;
        let error = service
            .request_purchase("es-fr", DictionaryKind::Bilingual, None)
            .await
            .expect_err("encryption must fail");
        assert!(matches!(error, LicenseError::EncryptionUnavailable));
        assert_eq!(posts.load(Ordering::Relaxed), 0);
    }

    #[tokio::test]
    async fn failed_save_returns_an_error_and_keeps_no_request() {
        let url = spawn_server(|method, _| {
            if method == "POST" {
                json("200 OK", purchase_body(Some("rd_one")))
            } else {
                json("200 OK", license_body(&[]))
            }
        })
        .await;
        let (database, service) = test_service(&url, Encryption::development()).await;
        sqlx::query(
            "CREATE TRIGGER fail_request BEFORE INSERT ON reader_dict_request BEGIN SELECT RAISE(ABORT, 'fail'); END",
        )
        .execute(database.pool())
        .await
        .expect("trigger");
        let error = service
            .request_purchase("es-fr", DictionaryKind::Bilingual, None)
            .await
            .expect_err("save must fail");
        assert!(matches!(error, LicenseError::Storage(_)));
        sqlx::query("DROP TRIGGER fail_request")
            .execute(database.pool())
            .await
            .expect("drop trigger");
        assert!(
            service
                .inner
                .store
                .requests()
                .await
                .expect("requests")
                .is_empty()
        );
        assert!(matches!(
            service.inner.store.token().await.expect("token"),
            TokenState::Missing
        ));
    }

    #[tokio::test]
    async fn second_purchase_sends_the_saved_token() {
        let raw = Arc::new(StdMutex::new(Vec::new()));
        let recorded = raw.clone();
        let url = spawn_server(move |method, request| {
            if method == "POST" {
                let first = !has_authorization(request);
                recorded.lock().unwrap().push(request.to_owned());
                let code = if first { "WDJB-MJHT" } else { "SECOND-CODE" };
                json(
                    "200 OK",
                    purchase_body_with_code(first.then_some("rd_saved"), code),
                )
            } else {
                json("200 OK", license_body(&[]))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .request_purchase("es-fr", DictionaryKind::Bilingual, None)
            .await
            .expect("first purchase");
        service
            .request_purchase("de-fr", DictionaryKind::Bilingual, None)
            .await
            .expect("second purchase");
        let requests = raw.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(!has_authorization(&requests[0]));
        assert!(requests[1].to_ascii_lowercase().contains("bearer rd_saved"));
    }

    #[tokio::test]
    async fn already_active_reads_the_license() {
        let gets = Arc::new(AtomicUsize::new(0));
        let counter = gets.clone();
        let url = spawn_server(move |method, _| {
            if method == "POST" {
                json("409 Conflict", r#"{"error":"already_active"}"#.to_owned())
            } else {
                counter.fetch_add(1, Ordering::Relaxed);
                json("200 OK", license_body(&[("es-fr", "active")]))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("de-fr", future_deadline()),
            )
            .await
            .expect("seed");
        service
            .request_purchase("es-fr", DictionaryKind::Bilingual, None)
            .await
            .expect("already active");
        assert_eq!(gets.load(Ordering::Relaxed), 1);
        let snapshot = service.snapshot().await.expect("snapshot");
        assert_eq!(snapshot.items.len(), 1);
        assert_eq!(snapshot.items[0].dictionary, "es-fr");
        assert_eq!(snapshot.items[0].status, LicenseStatus::Active);
        assert!(snapshot.requests.is_empty());
    }

    #[tokio::test]
    async fn check_finds_the_payment() {
        let url = spawn_server(|method, _| {
            if method == "GET" {
                json("200 OK", license_body(&[("es-fr", "active")]))
            } else {
                json("200 OK", purchase_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("es-fr", future_deadline()),
            )
            .await
            .expect("seed");
        service.check().await.expect("check");
        let snapshot = service.snapshot().await.expect("snapshot");
        assert!(snapshot.requests.is_empty());
        assert_eq!(snapshot.items.len(), 1);
        assert_eq!(snapshot.items[0].status, LicenseStatus::Active);
    }

    #[tokio::test]
    async fn check_ends_a_purchase_missing_from_the_answer() {
        let url = spawn_server(|method, _| {
            if method == "GET" {
                json("200 OK", license_body(&[]))
            } else {
                json("200 OK", purchase_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("es-fr", future_deadline()),
            )
            .await
            .expect("seed");
        service.check().await.expect("check");
        let snapshot = service.snapshot().await.expect("snapshot");
        assert!(snapshot.requests.is_empty());
        assert!(snapshot.items.is_empty());
    }

    #[tokio::test]
    async fn check_failing_with_html_keeps_everything() {
        let url = spawn_server(|method, _| {
            if method == "GET" {
                html()
            } else {
                json("200 OK", purchase_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        let request = purchase_request("es-fr", future_deadline());
        service
            .inner
            .store
            .save_created(Some(&secret("rd_saved")), &request)
            .await
            .expect("seed");
        let item = LicenseItem {
            dictionary: "fr-fr".to_owned(),
            status: LicenseStatus::Active,
            purchase: Some("01KDCX".to_owned()),
        };
        service
            .inner
            .store
            .save_check(std::slice::from_ref(&item), &[])
            .await
            .expect("item");
        let error = service.check().await.expect_err("check must fail");
        assert!(matches!(error, LicenseError::Service(_)));
        let snapshot = service.snapshot().await.expect("snapshot");
        assert_eq!(snapshot.items, vec![item]);
        assert_eq!(snapshot.requests, vec![request]);
        assert!(!snapshot.rejected);
    }

    #[tokio::test]
    async fn rejected_flags_items_and_next_purchase_sends_no_token() {
        let posts = Arc::new(StdMutex::new(Vec::new()));
        let recorded = posts.clone();
        let url = spawn_server(move |method, request| {
            if method == "GET" {
                json(
                    "401 Unauthorized",
                    r#"{"error":"invalid_token"}"#.to_owned(),
                )
            } else {
                recorded.lock().unwrap().push(request.to_owned());
                json("200 OK", purchase_body(Some("rd_new")))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        let request = purchase_request("es-fr", future_deadline());
        service
            .inner
            .store
            .save_created(Some(&secret("rd_saved")), &request)
            .await
            .expect("seed");
        let item = LicenseItem {
            dictionary: "fr-fr".to_owned(),
            status: LicenseStatus::Active,
            purchase: Some("01KDCX".to_owned()),
        };
        service
            .inner
            .store
            .save_check(&[item], &[])
            .await
            .expect("item");
        let error = service.check().await.expect_err("check must reject");
        assert!(matches!(error, LicenseError::Rejected));
        let snapshot = service.snapshot().await.expect("snapshot");
        assert!(snapshot.rejected);
        assert_eq!(
            snapshot.items,
            vec![LicenseItem {
                dictionary: "fr-fr".to_owned(),
                status: LicenseStatus::NeedsRestore,
                purchase: Some("01KDCX".to_owned()),
            }]
        );
        assert!(snapshot.requests.is_empty());
        service
            .request_purchase("es-fr", DictionaryKind::Bilingual, None)
            .await
            .expect("new purchase");
        let requests = posts.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(!has_authorization(&requests[0]));
    }

    #[tokio::test]
    async fn restore_ends_when_a_flagged_dictionary_becomes_active() {
        let url = spawn_server(|method, _| {
            if method == "GET" {
                json("200 OK", license_body(&[("es-fr", "active")]))
            } else {
                json("200 OK", restore_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("es-fr", future_deadline()),
            )
            .await
            .expect("seed");
        service
            .inner
            .store
            .save_check(
                &[LicenseItem {
                    dictionary: "es-fr".to_owned(),
                    status: LicenseStatus::Active,
                    purchase: Some("01KDCX".to_owned()),
                }],
                &[],
            )
            .await
            .expect("item");
        service.inner.store.reject().await.expect("reject");
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &restore_request(future_deadline()),
            )
            .await
            .expect("restore");
        assert!(service.is_active("es-fr").await.is_ok_and(|active| !active));
        service.check().await.expect("check");
        let snapshot = service.snapshot().await.expect("snapshot");
        assert!(snapshot.requests.is_empty());
        assert_eq!(
            snapshot.items,
            vec![LicenseItem {
                dictionary: "es-fr".to_owned(),
                status: LicenseStatus::Active,
                purchase: Some("01KDCX".to_owned()),
            }]
        );
    }

    #[tokio::test]
    async fn check_restores_one_flagged_item_and_keeps_the_other() {
        let url = spawn_server(|method, _| {
            if method == "GET" {
                json("200 OK", license_body(&[("es-fr", "active")]))
            } else {
                json("200 OK", purchase_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("fr-fr", future_deadline()),
            )
            .await
            .expect("seed");
        service
            .inner
            .store
            .save_check(
                &[
                    LicenseItem {
                        dictionary: "de-fr".to_owned(),
                        status: LicenseStatus::Active,
                        purchase: Some("01KDCY".to_owned()),
                    },
                    LicenseItem {
                        dictionary: "es-fr".to_owned(),
                        status: LicenseStatus::Active,
                        purchase: Some("01KDCX".to_owned()),
                    },
                ],
                &[],
            )
            .await
            .expect("items");
        service.inner.store.reject().await.expect("reject");
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("fr-fr", future_deadline()),
            )
            .await
            .expect("new token");
        service.check().await.expect("check");
        let snapshot = service.snapshot().await.expect("snapshot");
        assert_eq!(
            snapshot.items,
            vec![
                LicenseItem {
                    dictionary: "de-fr".to_owned(),
                    status: LicenseStatus::NeedsRestore,
                    purchase: Some("01KDCY".to_owned()),
                },
                LicenseItem {
                    dictionary: "es-fr".to_owned(),
                    status: LicenseStatus::Active,
                    purchase: Some("01KDCX".to_owned()),
                },
            ]
        );
    }

    #[tokio::test]
    async fn pending_answer_leaves_a_flagged_row_unchanged() {
        let url = spawn_server(|method, _| {
            if method == "GET" {
                json("200 OK", license_body(&[("es-fr", "pending")]))
            } else {
                json("200 OK", purchase_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("es-fr", future_deadline()),
            )
            .await
            .expect("seed");
        service
            .inner
            .store
            .save_check(
                &[LicenseItem {
                    dictionary: "es-fr".to_owned(),
                    status: LicenseStatus::Active,
                    purchase: Some("01KDCX".to_owned()),
                }],
                &[],
            )
            .await
            .expect("item");
        service.inner.store.reject().await.expect("reject");
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &restore_request(future_deadline()),
            )
            .await
            .expect("new token");
        service.check().await.expect("check");
        let snapshot = service.snapshot().await.expect("snapshot");
        assert_eq!(
            snapshot.items,
            vec![LicenseItem {
                dictionary: "es-fr".to_owned(),
                status: LicenseStatus::NeedsRestore,
                purchase: Some("01KDCX".to_owned()),
            }]
        );
    }

    #[tokio::test]
    async fn flagged_item_is_not_active() {
        let (_db, service) = test_service("http://127.0.0.1:1", Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("es-fr", future_deadline()),
            )
            .await
            .expect("seed");
        service
            .inner
            .store
            .save_check(
                &[LicenseItem {
                    dictionary: "es-fr".to_owned(),
                    status: LicenseStatus::Active,
                    purchase: Some("01KDCX".to_owned()),
                }],
                &[],
            )
            .await
            .expect("item");
        assert!(service.is_active("es-fr").await.expect("active"));
        service.inner.store.reject().await.expect("reject");
        assert!(!service.is_active("es-fr").await.expect("active"));
    }

    #[tokio::test]
    async fn unreadable_token_snapshot_flags_active_item() {
        let url = spawn_server(|method, _| {
            if method == "GET" {
                json("200 OK", license_body(&[]))
            } else {
                json("200 OK", restore_body(Some("rd_new")))
            }
        })
        .await;
        let mut database = Database::new(":memory:").await.expect("database");
        database.init_for_test(0).await.expect("migrations");
        let first = ReaderDictLicense::at(&database, &Encryption::from_key_bytes([1u8; 32]), &url)
            .expect("first service");
        first
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("es-fr", future_deadline()),
            )
            .await
            .expect("seed");
        first
            .inner
            .store
            .save_check(
                &[LicenseItem {
                    dictionary: "es-fr".to_owned(),
                    status: LicenseStatus::Active,
                    purchase: Some("01KDCX".to_owned()),
                }],
                &[],
            )
            .await
            .expect("item");
        let second = ReaderDictLicense::at(&database, &Encryption::from_key_bytes([2u8; 32]), &url)
            .expect("second service");
        let snapshot = second.snapshot().await.expect("snapshot");
        assert!(snapshot.rejected);
        assert_eq!(
            snapshot.items,
            vec![LicenseItem {
                dictionary: "es-fr".to_owned(),
                status: LicenseStatus::NeedsRestore,
                purchase: Some("01KDCX".to_owned()),
            }]
        );
    }

    #[tokio::test]
    async fn start_restore_with_unreadable_token_keeps_flagged_item() {
        let url = spawn_server(|method, _| {
            if method == "GET" {
                json("200 OK", license_body(&[]))
            } else {
                json("200 OK", restore_body(Some("rd_new")))
            }
        })
        .await;
        let mut database = Database::new(":memory:").await.expect("database");
        database.init_for_test(0).await.expect("migrations");
        let first = ReaderDictLicense::at(&database, &Encryption::from_key_bytes([1u8; 32]), &url)
            .expect("first service");
        first
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("es-fr", future_deadline()),
            )
            .await
            .expect("seed");
        first
            .inner
            .store
            .save_check(
                &[LicenseItem {
                    dictionary: "es-fr".to_owned(),
                    status: LicenseStatus::Active,
                    purchase: Some("01KDCX".to_owned()),
                }],
                &[],
            )
            .await
            .expect("item");
        let second = ReaderDictLicense::at(&database, &Encryption::from_key_bytes([2u8; 32]), &url)
            .expect("second service");
        second.start_restore().await.expect("restore");
        let snapshot = second.snapshot().await.expect("snapshot");
        assert!(!snapshot.rejected);
        assert_eq!(
            snapshot.items,
            vec![LicenseItem {
                dictionary: "es-fr".to_owned(),
                status: LicenseStatus::NeedsRestore,
                purchase: Some("01KDCX".to_owned()),
            }]
        );
    }

    #[tokio::test]
    async fn restore_ends_on_a_new_active_dictionary_but_not_a_pending_purchase() {
        let gets = Arc::new(AtomicUsize::new(0));
        let counter = gets.clone();
        let url = spawn_server(move |method, _| {
            if method == "GET" {
                let call = counter.fetch_add(1, Ordering::Relaxed);
                if call == 0 {
                    json("200 OK", license_body(&[("es-fr", "active")]))
                } else {
                    json(
                        "200 OK",
                        license_body(&[("es-fr", "active"), ("fr-fr", "active")]),
                    )
                }
            } else {
                json("200 OK", restore_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &restore_request(future_deadline()),
            )
            .await
            .expect("restore");
        service
            .inner
            .store
            .save_created(None, &purchase_request("es-fr", future_deadline()))
            .await
            .expect("purchase");

        service.check().await.expect("first check");
        let snapshot = service.snapshot().await.expect("snapshot");
        assert_eq!(snapshot.requests.len(), 1);
        assert!(matches!(snapshot.requests[0].kind, RequestKind::Restore));

        service.check().await.expect("second check");
        let snapshot = service.snapshot().await.expect("snapshot");
        assert!(snapshot.requests.is_empty());
        assert_eq!(snapshot.items.len(), 2);
    }

    #[tokio::test]
    async fn restore_ends_at_its_deadline() {
        let url = spawn_server(|method, _| {
            if method == "GET" {
                json("200 OK", license_body(&[]))
            } else {
                json("200 OK", restore_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        let deadline = UnixTimestamp::from(i64::from(UnixTimestamp::now()) - 10);
        service
            .inner
            .store
            .save_created(Some(&secret("rd_saved")), &restore_request(deadline))
            .await
            .expect("seed");
        service.check().await.expect("check");
        assert!(
            service
                .snapshot()
                .await
                .expect("snapshot")
                .requests
                .is_empty()
        );
    }

    #[tokio::test]
    async fn restore_replaces_a_pending_restore() {
        let posts = Arc::new(AtomicUsize::new(0));
        let counter = posts.clone();
        let url = spawn_server(move |method, _| {
            if method == "POST" {
                let call = counter.fetch_add(1, Ordering::Relaxed);
                let code = if call == 0 { "OLD-CODE" } else { "NEW-CODE" };
                json(
                    "200 OK",
                    format!(r#"{{"token":"rd_saved","code":"{code}"}}"#),
                )
            } else {
                json("200 OK", license_body(&[]))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service.start_restore().await.expect("first restore");
        assert_eq!(posts.load(Ordering::Relaxed), 1);
        let snapshot = service.snapshot().await.expect("snapshot");
        assert_eq!(snapshot.requests.len(), 1);
        assert_eq!(snapshot.requests[0].code, "OLD-CODE");

        service.start_restore().await.expect("second restore");
        assert_eq!(posts.load(Ordering::Relaxed), 2);
        let snapshot = service.snapshot().await.expect("snapshot");
        assert_eq!(snapshot.requests.len(), 1);
        assert_eq!(snapshot.requests[0].kind, RequestKind::Restore);
        assert_eq!(snapshot.requests[0].code, "NEW-CODE");
    }

    #[tokio::test]
    async fn restore_checks_the_pending_restore_first() {
        let url = spawn_server(|method, _| {
            if method == "GET" {
                json("200 OK", license_body(&[("es-fr", "active")]))
            } else {
                json("200 OK", restore_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &restore_request(future_deadline()),
            )
            .await
            .expect("seed restore");

        service.start_restore().await.expect("new restore");
        service.check().await.expect("check");
        let snapshot = service.snapshot().await.expect("snapshot");
        assert_eq!(snapshot.requests.len(), 1);
        assert_eq!(snapshot.requests[0].kind, RequestKind::Restore);
        assert_eq!(snapshot.requests[0].code, "WDJB-MJHT");
        assert_eq!(snapshot.items.len(), 1);
        assert_eq!(snapshot.items[0].dictionary, "es-fr");
    }

    #[tokio::test]
    async fn restore_keeps_the_old_code_after_a_failed_check() {
        let posts = Arc::new(AtomicUsize::new(0));
        let counter = posts.clone();
        let url = spawn_server(move |method, _| {
            if method == "GET" {
                json("403 Forbidden", r#"{"error":"forbidden"}"#.to_owned())
            } else {
                counter.fetch_add(1, Ordering::Relaxed);
                json("200 OK", restore_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        let deadline = future_deadline();
        let request = restore_request(deadline);
        service
            .inner
            .store
            .save_created(Some(&secret("rd_saved")), &request)
            .await
            .expect("seed restore");

        let error = service.start_restore().await.expect_err("check must fail");
        assert!(matches!(error, LicenseError::Service(_)));
        assert_eq!(posts.load(Ordering::Relaxed), 0);
        let snapshot = service.snapshot().await.expect("snapshot");
        assert_eq!(snapshot.requests, vec![request]);
    }

    #[tokio::test]
    async fn restore_stores_the_new_code_after_a_rejected_check() {
        let url = spawn_server(|method, _| {
            if method == "GET" {
                json(
                    "401 Unauthorized",
                    r#"{"error":"invalid_token"}"#.to_owned(),
                )
            } else {
                json("200 OK", restore_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &restore_request(future_deadline()),
            )
            .await
            .expect("seed restore");

        service.start_restore().await.expect("new restore");
        let snapshot = service.snapshot().await.expect("snapshot");
        assert_eq!(snapshot.requests.len(), 1);
        assert_eq!(snapshot.requests[0].kind, RequestKind::Restore);
        assert_eq!(snapshot.requests[0].code, "WDJB-MJHT");
    }

    #[tokio::test]
    async fn creation_waits_after_rate_limit() {
        let posts = Arc::new(AtomicUsize::new(0));
        let counter = posts.clone();
        let url = spawn_server(move |method, _| {
            if method == "POST" {
                counter.fetch_add(1, Ordering::Relaxed);
                Reply {
                    status: "429 Too Many Requests",
                    headers: vec![
                        ("Content-Type".to_owned(), "application/json".to_owned()),
                        ("Retry-After".to_owned(), "90".to_owned()),
                    ],
                    body: br#"{"error":"too_many_requests"}"#.to_vec(),
                }
            } else {
                json("200 OK", license_body(&[]))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        let first = service
            .request_purchase("es-fr", DictionaryKind::Bilingual, None)
            .await;
        match first {
            Err(LicenseError::RateLimited(wait)) => {
                assert_eq!(wait, Duration::from_secs(90));
            }
            other => panic!("expected a rate limit, got {other:?}"),
        }
        let second = service
            .request_purchase("de-fr", DictionaryKind::Bilingual, None)
            .await;
        match second {
            Err(LicenseError::RateLimited(remaining)) => {
                assert!(remaining <= Duration::from_secs(90));
                assert!(remaining > Duration::ZERO);
            }
            other => panic!("expected a rate limit, got {other:?}"),
        }
        assert_eq!(posts.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn check_keeps_an_unknown_purchase_until_its_deadline() {
        let url = spawn_server(|method, _| {
            if method == "GET" {
                json(
                    "200 OK",
                    license_body(&[("es-fr", "unknown"), ("de-fr", "unknown")]),
                )
            } else {
                json("200 OK", purchase_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        let future = purchase_request("es-fr", future_deadline());
        let expired = purchase_request(
            "de-fr",
            UnixTimestamp::from(i64::from(UnixTimestamp::now()) - 10),
        );
        service
            .inner
            .store
            .save_created(Some(&secret("rd_saved")), &future)
            .await
            .expect("seed future");
        service
            .inner
            .store
            .save_created(None, &expired)
            .await
            .expect("seed expired");

        service.check().await.expect("check");
        let snapshot = service.snapshot().await.expect("snapshot");
        assert_eq!(snapshot.requests, vec![future]);
    }

    #[test]
    fn locales_are_letters_separated_by_single_hyphens() {
        for locale in ["en", "en-GB", "pt-BR"] {
            assert_eq!(valid_locale(locale), Some(locale));
        }
        for locale in ["", "e", "--", "en--GB", "-en", "en-", "en_GB"] {
            assert_eq!(valid_locale(locale), None);
        }
    }

    #[test]
    fn license_dictionary_ids_map_to_their_sources() {
        assert_eq!(
            license_dictionary_id("es-fr"),
            Some(DictionaryId::Source {
                source: SourceId::ReaderDictPaid,
                key: "es-fr".to_owned(),
            })
        );
        assert_eq!(
            license_dictionary_id("all-fr"),
            Some(DictionaryId::Source {
                source: SourceId::ReaderDictPaid,
                key: "all-fr".to_owned(),
            })
        );
        assert_eq!(
            license_dictionary_id("fr-fr"),
            Some(DictionaryId::Source {
                source: SourceId::ReaderDictMonolingual,
                key: "fr".to_owned(),
            })
        );
        assert_eq!(license_dictionary_id("x"), None);
    }

    #[tokio::test]
    async fn unreadable_token_drops_requests_and_next_purchase_has_no_token() {
        let gets = Arc::new(AtomicUsize::new(0));
        let counter = gets.clone();
        let post = Arc::new(StdMutex::new(Vec::new()));
        let recorded = post.clone();
        let url = spawn_server(move |method, request| {
            if method == "GET" {
                counter.fetch_add(1, Ordering::Relaxed);
                json("200 OK", license_body(&[]))
            } else {
                recorded.lock().unwrap().push(request.to_owned());
                json("200 OK", purchase_body(Some("rd_new")))
            }
        })
        .await;
        let mut database = Database::new(":memory:").await.expect("database");
        database.init_for_test(0).await.expect("migrations");
        let first = ReaderDictLicense::at(&database, &Encryption::from_key_bytes([1u8; 32]), &url)
            .expect("first service");
        first
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("es-fr", future_deadline()),
            )
            .await
            .expect("seed");
        let second = ReaderDictLicense::at(&database, &Encryption::from_key_bytes([2u8; 32]), &url)
            .expect("second service");

        second.check().await.expect("check");
        assert_eq!(gets.load(Ordering::Relaxed), 0);
        let snapshot = second.snapshot().await.expect("snapshot");
        assert!(snapshot.requests.is_empty());
        assert!(snapshot.rejected);

        second
            .request_purchase("es-fr", DictionaryKind::Bilingual, None)
            .await
            .expect("purchase");
        let requests = post.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(!has_authorization(&requests[0]));
    }

    #[tokio::test]
    async fn rate_limited_check_sends_one_get_and_reports_the_wait() {
        let gets = Arc::new(AtomicUsize::new(0));
        let counter = gets.clone();
        let url = spawn_server(move |method, _| {
            if method == "GET" {
                counter.fetch_add(1, Ordering::Relaxed);
                Reply {
                    status: "429 Too Many Requests",
                    headers: vec![
                        ("Content-Type".to_owned(), "application/json".to_owned()),
                        ("Retry-After".to_owned(), "90".to_owned()),
                    ],
                    body: br#"{"error":"rate_limited"}"#.to_vec(),
                }
            } else {
                json("200 OK", purchase_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("es-fr", future_deadline()),
            )
            .await
            .expect("seed");
        let error = service.check().await.expect_err("check must rate limit");
        match error {
            LicenseError::RateLimited(wait) => {
                assert_eq!(wait, Duration::from_secs(90));
            }
            other => panic!("expected RateLimited, got {other:?}"),
        }
        assert_eq!(gets.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn follow_checks_at_once_with_a_stored_request() {
        let gets = Arc::new(AtomicUsize::new(0));
        let counter = gets.clone();
        let url = spawn_server(move |method, _| {
            if method == "GET" {
                counter.fetch_add(1, Ordering::Relaxed);
                json("200 OK", license_body(&[("es-fr", "active")]))
            } else {
                json("200 OK", purchase_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("es-fr", future_deadline()),
            )
            .await
            .expect("seed");
        service.set_check_interval(Duration::from_secs(60));
        let job = service.follow();
        wait_until_no_requests(&service).await;
        assert_eq!(gets.load(Ordering::Relaxed), 1);
        job.cancel();
        let _ = job.join(Duration::from_secs(1)).await;
    }

    #[tokio::test]
    async fn follow_continues_after_a_failure() {
        let gets = Arc::new(AtomicUsize::new(0));
        let counter = gets.clone();
        let url = spawn_server(move |method, _| {
            if method == "GET" {
                let call = counter.fetch_add(1, Ordering::Relaxed);
                if call == 0 {
                    html()
                } else {
                    json("200 OK", license_body(&[("es-fr", "active")]))
                }
            } else {
                json("200 OK", purchase_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("es-fr", future_deadline()),
            )
            .await
            .expect("seed");
        service.set_check_interval(Duration::from_millis(10));
        let job = service.follow();
        wait_until_no_requests(&service).await;
        assert_eq!(gets.load(Ordering::Relaxed), 2);
        job.cancel();
        let _ = job.join(Duration::from_secs(1)).await;
    }

    #[tokio::test]
    async fn follow_waits_after_rate_limit() {
        let gets = Arc::new(AtomicUsize::new(0));
        let counter = gets.clone();
        let url = spawn_server(move |_, _| {
            counter.fetch_add(1, Ordering::Relaxed);
            Reply {
                status: "429 Too Many Requests",
                headers: vec![
                    ("Content-Type".to_owned(), "application/json".to_owned()),
                    ("Retry-After".to_owned(), "90".to_owned()),
                ],
                body: br#"{"error":"rate_limited"}"#.to_vec(),
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("es-fr", future_deadline()),
            )
            .await
            .expect("seed");
        service.set_check_interval(Duration::from_millis(10));
        let job = service.follow();
        wait_until(|| gets.load(Ordering::Relaxed) >= 1, Duration::from_secs(4)).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(gets.load(Ordering::Relaxed), 1);
        job.cancel();
        let _ = job.join(Duration::from_secs(1)).await;
    }

    #[tokio::test]
    async fn follow_stops_when_dropped() {
        let gets = Arc::new(AtomicUsize::new(0));
        let counter = gets.clone();
        let url = spawn_server(move |method, _| {
            if method == "GET" {
                counter.fetch_add(1, Ordering::Relaxed);
                json("200 OK", license_body(&[("es-fr", "pending")]))
            } else {
                json("200 OK", purchase_body(None))
            }
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service
            .inner
            .store
            .save_created(
                Some(&secret("rd_saved")),
                &purchase_request("es-fr", future_deadline()),
            )
            .await
            .expect("seed");
        service.set_check_interval(Duration::from_millis(50));
        let job = service.follow();
        wait_until(|| gets.load(Ordering::Relaxed) >= 1, Duration::from_secs(2)).await;
        let count = gets.load(Ordering::Relaxed);
        drop(job);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(gets.load(Ordering::Relaxed), count);
    }

    #[tokio::test]
    async fn follow_sends_nothing_without_requests() {
        let gets = Arc::new(AtomicUsize::new(0));
        let counter = gets.clone();
        let url = spawn_server(move |_, _| {
            counter.fetch_add(1, Ordering::Relaxed);
            json("200 OK", license_body(&[]))
        })
        .await;
        let (_db, service) = test_service(&url, Encryption::development()).await;
        service.set_check_interval(Duration::from_millis(10));
        let job = service.follow();
        tokio::time::sleep(Duration::from_millis(120)).await;
        assert_eq!(gets.load(Ordering::Relaxed), 0);
        job.cancel();
        let _ = job.join(Duration::from_secs(1)).await;
    }
}
