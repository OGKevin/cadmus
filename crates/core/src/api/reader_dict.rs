//! Companion-only ReaderDict service.
//!
//! The handlers map [`ReaderDictLicense`], which knows how reader.dict sells
//! and restores dictionaries, to API messages. The license check job belongs
//! to the listener session: dropping its owner ends the job with Companion.

use crate::dictionary::source::reader_dict::license::{
    LicenseError, LicenseSnapshot, LicenseStatus, PendingRequest, ReaderDictLicense, RequestKind,
    license_dictionary_id,
};
use crate::dictionary::{DictionaryId, DictionaryKind, SourceLanguages, language};
use crate::runtime::Job;
use buffa_types::google::protobuf::Timestamp;
use cadmus_api_proto::cadmus::api::public::v1::{
    DictionaryKind as ProtoKind, GetReaderDictPurchasesRequest, ReaderDict,
    ReaderDictPendingPurchase, ReaderDictPendingRestore, ReaderDictPurchaseStatus,
    ReaderDictPurchasedDictionary, ReaderDictPurchases, RemoveReaderDictPurchaseRequest,
    StartReaderDictPurchaseRequest, StartReaderDictRestoreRequest,
};
use connectrpc::{ConnectError, Encodable, RequestContext, ServiceRequest, ServiceResult};
use std::future::Future;

/// Owner of a session's reader.dict license check. Dropping it stops the job.
pub(super) struct PurchasesSession {
    job: Option<Job<()>>,
}

impl Drop for PurchasesSession {
    fn drop(&mut self) {
        self.job.take();
    }
}

/// Companion-only ReaderDict handler. Registered on the Companion listener
/// only and needs the PIN.
///
/// No message includes the license token. The page reloads `GetPurchases`
/// while a Purchase or Restore is pending and polls it every 5 seconds;
/// `GetPurchases` itself never uses the network.
pub(super) struct ReaderDictRpc {
    license: ReaderDictLicense,
}

impl ReaderDictRpc {
    pub(super) fn new(license: ReaderDictLicense) -> (Self, PurchasesSession) {
        let job = license.follow();
        (Self { license }, PurchasesSession { job: Some(job) })
    }

    pub(super) async fn purchases(&self) -> Result<ReaderDictPurchases, ConnectError> {
        let snapshot = self.license.snapshot().await.map_err(license_error)?;
        Ok(purchases_proto(snapshot))
    }

    pub(super) async fn start_purchase(
        &self,
        id: &str,
        locale: &str,
    ) -> Result<ReaderDictPurchases, ConnectError> {
        let id = parse_id(id)?;
        self.license
            .start_purchase(&id, locale)
            .await
            .map_err(license_error)?;
        self.purchases().await
    }

    pub(super) async fn start_restore(&self) -> Result<ReaderDictPurchases, ConnectError> {
        self.license.start_restore().await.map_err(license_error)?;
        self.purchases().await
    }

    pub(super) async fn remove_purchase(
        &self,
        id: &str,
    ) -> Result<ReaderDictPurchases, ConnectError> {
        let id = parse_id(id)?;
        self.license
            .remove_purchase(&id)
            .await
            .map_err(license_error)?;
        self.purchases().await
    }
}

fn parse_id(id: &str) -> Result<DictionaryId, ConnectError> {
    id.parse()
        .map_err(|_| ConnectError::not_found("dictionary not found"))
}

fn license_error(error: LicenseError) -> ConnectError {
    tracing::warn!(error = %error, "reader.dict license request failed");
    match error {
        LicenseError::NotSold => ConnectError::invalid_argument("dictionary is not sold"),
        LicenseError::NotFound => ConnectError::not_found("dictionary not found"),
        LicenseError::Catalogue(_) => ConnectError::unavailable("dictionary catalogue unavailable"),
        LicenseError::Rejected => {
            ConnectError::permission_denied("reader.dict rejected the license")
        }
        LicenseError::AlreadyActive => {
            ConnectError::failed_precondition("dictionary is already active")
        }
        LicenseError::RateLimited(_) => {
            ConnectError::resource_exhausted("reader.dict asked to wait")
        }
        LicenseError::UnsafeAddress => {
            ConnectError::internal("reader.dict gave an unusable payment address")
        }
        LicenseError::EncryptionUnavailable | LicenseError::Storage(_) => {
            ConnectError::failed_precondition("license cannot be stored safely")
        }
        LicenseError::Network(_) => ConnectError::unavailable("reader.dict cannot be reached"),
        LicenseError::Service(_) => ConnectError::internal("reader.dict returned an error"),
    }
}

fn language_text(value: Option<&str>) -> String {
    value.and_then(language::normalize).unwrap_or_default()
}

fn timestamp(seconds: i64) -> Option<Timestamp> {
    Some(Timestamp {
        seconds,
        nanos: 0,
        ..Default::default()
    })
}

fn proto_kind(kind: DictionaryKind) -> ProtoKind {
    match kind {
        DictionaryKind::Monolingual => ProtoKind::Monolingual,
        DictionaryKind::Bilingual => ProtoKind::Bilingual,
        DictionaryKind::Universal => ProtoKind::Universal,
    }
}

fn dictionary_fields(id: &DictionaryId) -> Option<(DictionaryKind, String, String)> {
    let DictionaryId::Source { source, key } = id else {
        return None;
    };
    let kind = source.kind(key)?;
    let (from, to) = match (source.info().languages)(key)? {
        SourceLanguages::Pair { from, to } => {
            (language_text(Some(&from)), language_text(Some(&to)))
        }
        SourceLanguages::Universal { to } => (String::new(), language_text(Some(&to))),
    };
    Some((kind, from, to))
}

fn purchases_proto(snapshot: LicenseSnapshot) -> ReaderDictPurchases {
    let LicenseSnapshot {
        items,
        requests,
        rejected,
    } = snapshot;
    let mut dictionaries = Vec::new();
    for item in items {
        if item.status == LicenseStatus::Pending {
            continue;
        }
        let Some(id) = license_dictionary_id(&item.dictionary) else {
            continue;
        };
        let Some((kind, from, to)) = dictionary_fields(&id) else {
            continue;
        };
        let status = match item.status {
            LicenseStatus::Active => ReaderDictPurchaseStatus::Active,
            LicenseStatus::Revoked => ReaderDictPurchaseStatus::Revoked,
            LicenseStatus::NeedsRestore => ReaderDictPurchaseStatus::NeedsRestore,
            LicenseStatus::Pending | LicenseStatus::Unknown => {
                ReaderDictPurchaseStatus::Unspecified
            }
        };
        dictionaries.push(ReaderDictPurchasedDictionary {
            id: id.to_string(),
            status: status.into(),
            order: item.purchase.unwrap_or_default(),
            from_language: from,
            to_language: to,
            kind: proto_kind(kind).into(),
            ..Default::default()
        });
    }
    let mut pending = Vec::new();
    let mut restore = None;
    for request in requests {
        map_request(request, &mut pending, &mut restore);
    }
    ReaderDictPurchases {
        dictionaries,
        pending,
        restore: restore.into(),
        license_rejected: rejected,
        ..Default::default()
    }
}

fn map_request(
    request: PendingRequest,
    pending: &mut Vec<ReaderDictPendingPurchase>,
    restore: &mut Option<ReaderDictPendingRestore>,
) {
    match request.kind {
        RequestKind::Purchase { dictionary } => {
            let Some(id) = license_dictionary_id(&dictionary) else {
                return;
            };
            let Some((kind, from, to)) = dictionary_fields(&id) else {
                return;
            };
            pending.push(ReaderDictPendingPurchase {
                id: id.to_string(),
                code: request.code,
                url: request.url.unwrap_or_default(),
                expires: timestamp(i64::from(request.deadline)).into(),
                from_language: from,
                to_language: to,
                kind: proto_kind(kind).into(),
                ..Default::default()
            });
        }
        RequestKind::Restore => {
            if restore.is_none() {
                *restore = Some(ReaderDictPendingRestore {
                    code: request.code,
                    expires: timestamp(i64::from(request.deadline)).into(),
                    ..Default::default()
                });
            }
        }
    }
}

impl ReaderDict for ReaderDictRpc {
    #[cfg_attr(
        not(feature = "tracing"),
        expect(
            clippy::manual_async_fn,
            reason = "an async fn cannot satisfy the generated trait's capture set"
        )
    )]
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn get_purchases<'a>(
        &'a self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, GetReaderDictPurchasesRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<ReaderDictPurchases> + Send + use<'a>>> + Send
    {
        async move { self.purchases().await.and_then(connectrpc::Response::ok) }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn start_purchase<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, StartReaderDictPurchaseRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<ReaderDictPurchases> + Send + use<'a>>> + Send
    {
        let request = request.to_owned_message();
        async move {
            self.start_purchase(&request.id, &request.locale)
                .await
                .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(
        not(feature = "tracing"),
        expect(
            clippy::manual_async_fn,
            reason = "an async fn cannot satisfy the generated trait's capture set"
        )
    )]
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn start_restore<'a>(
        &'a self,
        _ctx: RequestContext,
        _request: ServiceRequest<'_, StartReaderDictRestoreRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<ReaderDictPurchases> + Send + use<'a>>> + Send
    {
        async move {
            self.start_restore()
                .await
                .and_then(connectrpc::Response::ok)
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    fn remove_purchase<'a>(
        &'a self,
        _ctx: RequestContext,
        request: ServiceRequest<'_, RemoveReaderDictPurchaseRequest>,
    ) -> impl Future<Output = ServiceResult<impl Encodable<ReaderDictPurchases> + Send + use<'a>>> + Send
    {
        let request = request.to_owned_message();
        async move {
            self.remove_purchase(&request.id)
                .await
                .and_then(connectrpc::Response::ok)
        }
    }
}

#[cfg(test)]
mod tests;
