//! reader.dict catalogue client.
//!
//! The client serves both reader.dict sources: the free monolingual one and
//! the paid one with Bilingual and Universal dictionaries. Buying, restoring
//! and checking the license live in [`license`].

pub(crate) mod license;

use std::collections::HashMap;
use std::io::Read as _;
use std::time::Duration;

use crate::db::types::UnixTimestamp;
use cadmus_http::Client;
use chrono::NaiveDate;
use flate2::read::GzDecoder;
use http::StatusCode;
use secrecy::SecretString;
use serde::{Deserialize, Serialize};

use super::{
    CatalogueEntry, CheckOutcome, DictionarySource, DownloadSpec, InstalledFile, Price, SourceId,
    SourceInfo, SourceLanguages, UpdateCheck, authenticate, is_web_page, read_body_bounded,
    response_header, valid_source_key,
};
use crate::dictionary::errors::DictionaryError;

pub(super) const WEBSITE: &str = "https://www.reader-dict.com";

/// The licence is stated at <https://www.reader-dict.com/about#funding>.
pub(super) const MONOLINGUAL: SourceInfo = SourceInfo {
    id: "reader-dict-monolingual",
    name: "reader.dict",
    folder: "reader-dict",
    page: monolingual_page,
    licence: Some("CC BY-SA 4.0"),
    offers_etymologies: true,
    paid: false,
    languages: monolingual_languages,
};

/// Bilingual and Universal dictionaries sold by reader.dict.
pub(super) const PAID: SourceInfo = SourceInfo {
    id: "reader-dict-paid",
    name: "reader.dict",
    folder: "reader-dict-paid",
    page: paid_page,
    licence: Some("CC BY-SA 4.0"),
    offers_etymologies: true,
    paid: true,
    languages: paid_languages,
};

const MAX_CATALOGUE_BYTES: usize = 16 * 1024 * 1024;
const MAX_DECODED_CATALOGUE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_PRICES_BYTES: usize = 1024 * 1024;
const DATE_FORMAT: &str = "%Y-%m-%d";
const READER_DICT_USER_AGENT: &str = concat!("cadmus/", env!("GIT_VERSION"));
const DEFAULT_RATE_LIMIT_WAIT: Duration = Duration::from_secs(60);
const MIN_RATE_LIMIT_WAIT: Duration = Duration::from_secs(5);
const RATE_LIMIT_BUDGET: Duration = Duration::from_secs(60);

/// Top-level reader.dict catalogue: source language → target language → entry.
pub(crate) type DictionariesResponse = HashMap<String, HashMap<String, DictionaryEntry>>;

/// One entry in the reader.dict catalogue.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub(crate) struct DictionaryEntry {
    pub(crate) formats: String,
    #[serde(with = "date_serde")]
    pub(crate) updated: NaiveDate,
    pub(crate) words: u64,
    pub(crate) name: Option<String>,
    #[serde(rename = "name-loc")]
    pub(crate) name_loc: Option<String>,
}

#[derive(Deserialize)]
struct PricesResponse {
    currency: String,
    prices: HashMap<String, u32>,
}

/// A monolingual key is a language code, such as `fr`.
fn monolingual_languages(key: &str) -> Option<SourceLanguages> {
    valid_source_key(key).then(|| SourceLanguages::Pair {
        from: key.to_owned(),
        to: key.to_owned(),
    })
}

/// A paid key is `<from>-<to>` with no hyphen in either side; `all-<to>` is a
/// Universal dictionary. Equal languages belong to the free source.
fn paid_languages(key: &str) -> Option<SourceLanguages> {
    let (from, to) = key.split_once('-')?;
    if to.contains('-') || from == to || !valid_source_key(from) || !valid_source_key(to) {
        return None;
    }
    if from == "all" {
        Some(SourceLanguages::Universal { to: to.to_owned() })
    } else {
        Some(SourceLanguages::Pair {
            from: from.to_owned(),
            to: to.to_owned(),
        })
    }
}

fn monolingual_page(key: &str) -> Option<String> {
    monolingual_languages(key).map(dictionary_page)
}

fn paid_page(key: &str) -> Option<String> {
    paid_languages(key).map(dictionary_page)
}

/// The English page of a dictionary, which reader.dict names by its own
/// language codes and `all` for every language.
fn dictionary_page(languages: SourceLanguages) -> String {
    let (from, to) = match languages {
        SourceLanguages::Pair { from, to } => (from, to),
        SourceLanguages::Universal { to } => ("all".to_owned(), to),
    };
    format!("{WEBSITE}/get/{from}/{to}")
}

/// HTTP-only reader.dict client. Persistence belongs to the service.
pub(crate) struct ReaderDict {
    http: Client,
    base_url: String,
    source: SourceId,
    rate_limit_budget: Duration,
}

impl std::fmt::Debug for ReaderDict {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReaderDict")
            .field("base_url", &self.base_url)
            .field("source", &self.source)
            .finish_non_exhaustive()
    }
}

impl ReaderDict {
    pub(super) fn new(base_url: &str, source: SourceId) -> Result<Self, DictionaryError> {
        Ok(Self {
            http: Client::new(READER_DICT_USER_AGENT, cadmus_http::TrustRoots::Bundled)?,
            base_url: base_url.to_owned(),
            source,
            rate_limit_budget: RATE_LIMIT_BUDGET,
        })
    }

    fn metadata_url(&self) -> String {
        format!("{}/api/v1/dictionaries", self.base_url)
    }

    fn prices_url(&self) -> String {
        format!("{}/api/v1/prices", self.base_url)
    }

    /// URL of the DICT.org archive with etymologies.
    fn download_url(&self, lang: &str) -> String {
        format!("{}/file/{lang}/dictorg-{lang}-{lang}.zip", self.base_url)
    }

    /// URL of the smaller DICT.org archive without etymologies.
    fn download_url_no_etym(&self, lang: &str) -> String {
        format!(
            "{}/file/{lang}/dictorg-{lang}-{lang}-noetym.zip",
            self.base_url
        )
    }

    fn paid_download_url(&self, key: &str, etymologies: bool) -> String {
        let url = format!("{}/api/v1/license/files/{key}/dictorg", self.base_url);
        if etymologies {
            url
        } else {
            format!("{url}?etymologies=0")
        }
    }

    /// Address of the archive of `key`, for both downloading it and checking
    /// it for changes.
    fn file_url(&self, key: &str, etymologies: bool) -> String {
        match self.source {
            SourceId::ReaderDictMonolingual if etymologies => self.download_url(key),
            SourceId::ReaderDictMonolingual => self.download_url_no_etym(key),
            SourceId::ReaderDictPaid => self.paid_download_url(key, etymologies),
        }
    }
}

impl DictionarySource for ReaderDict {
    fn http(&self) -> &Client {
        &self.http
    }

    /// Sends a conditional HEAD first, then downloads the catalogue only when
    /// the server reports a change.
    ///
    /// The catalogue is read from `/api/v1/dictionaries`. Each source takes
    /// its own entries from it, skipping entries whose comma-separated
    /// `formats` do not contain `dictorg`.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    async fn check(&self, validator: Option<&str>) -> Result<CheckOutcome, DictionaryError> {
        let url = self.metadata_url();

        if let Some(since) = validator.filter(|value| !value.is_empty()) {
            let response = self
                .http
                .head(&url)
                .header("Accept", "application/json")
                .header("If-Modified-Since", since)
                .send()
                .await
                .map_err(|error| DictionaryError::Network(error.to_string()))?;
            match response.status() {
                StatusCode::NOT_MODIFIED => return Ok(CheckOutcome::Unchanged),
                status if status.is_success() => {}
                status => {
                    return Err(DictionaryError::Network(format!(
                        "HEAD {url} returned {status}"
                    )));
                }
            }
        }

        let response = self
            .http
            .get(&url)
            .header("Accept", "application/json")
            .header("Accept-Encoding", "gzip")
            .send()
            .await
            .map_err(|error| DictionaryError::Network(error.to_string()))?;
        if !response.status().is_success() {
            return Err(DictionaryError::Network(format!(
                "GET {url} returned {}",
                response.status()
            )));
        }

        let validator = response_header(&response, "last-modified");
        let gzip = response_header(&response, "content-encoding")
            .is_some_and(|encoding| encoding.eq_ignore_ascii_case("gzip"));
        let body = read_body_bounded(response, MAX_CATALOGUE_BYTES).await?;
        let bytes = if gzip || body.starts_with(&[0x1f, 0x8b]) {
            decompress_bounded(&body)?
        } else {
            body
        };
        if bytes.len() as u64 > MAX_DECODED_CATALOGUE_BYTES {
            return Err(DictionaryError::Damaged(
                "decoded catalogue is too large".to_owned(),
            ));
        }

        let response: DictionariesResponse = serde_json::from_slice(&bytes)?;
        Ok(CheckOutcome::Changed {
            entries: catalogue_entries(self.source, response),
            validator,
        })
    }

    /// Only the paid source loads prices, from `GET /api/v1/prices`.
    async fn prices(&self) -> Result<Option<HashMap<String, Price>>, DictionaryError> {
        if self.source != SourceId::ReaderDictPaid {
            return Ok(None);
        }
        let url = self.prices_url();
        let response = self
            .http
            .get(&url)
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|error| DictionaryError::Network(error.to_string()))?;
        if !response.status().is_success() {
            return Err(DictionaryError::Network(format!(
                "GET {url} returned {}",
                response.status()
            )));
        }
        let body = read_body_bounded(response, MAX_PRICES_BYTES).await?;
        let parsed: PricesResponse = serde_json::from_slice(&body)?;
        Ok(Some(
            parsed
                .prices
                .into_iter()
                .map(|(kind, cents)| {
                    (
                        kind,
                        Price {
                            cents,
                            currency: parsed.currency.clone(),
                        },
                    )
                })
                .collect(),
        ))
    }

    /// Unpacked files use the stem `Reader-Dict-<key>`.
    fn download(&self, entry: &CatalogueEntry, etymologies: bool) -> DownloadSpec {
        DownloadSpec {
            url: self.file_url(&entry.key, etymologies),
            file_stem: format!("Reader-Dict-{}", entry.key),
        }
    }

    /// Sends one `HEAD` per installed file, to the URL and etymology choice
    /// used for the download, with the stored validator as `If-Modified-Since`
    /// when there is one. The free source sends no token; the paid source sends
    /// the license token.
    ///
    /// Requests run one after another because reader.dict allows 30 requests in
    /// 60 seconds per token, shared by license checks, downloads and update
    /// checks. After a `429` the same file is asked again after `Retry-After`
    /// while all waits of one check stay within 60 seconds. A wait is never
    /// under 5 seconds, so the budget always runs out and the check always
    /// ends. A longer wait is not taken or shortened: the check stops, keeps
    /// the finished results and counts the rest as failed. A web page with
    /// status `200` is a failed check.
    async fn check_installed(
        &self,
        installed: &[InstalledFile],
        token: Option<&SecretString>,
    ) -> Vec<(String, Result<UpdateCheck, DictionaryError>)> {
        let mut results = Vec::with_capacity(installed.len());
        let mut stopped: Option<String> = None;
        let mut remaining_budget = self.rate_limit_budget;
        for file in installed {
            if let Some(message) = &stopped {
                results.push((
                    file.key.clone(),
                    Err(DictionaryError::Network(message.clone())),
                ));
                continue;
            }
            let result = loop {
                match self.check_installed_file(file, token).await {
                    Ok(check) => break Ok(check),
                    Err(CheckInstalledError::Failed(error)) => break Err(error),
                    Err(CheckInstalledError::RateLimited { wait, error }) => {
                        if !reserve_rate_limit_wait(&mut remaining_budget, wait) {
                            let message = match &error {
                                DictionaryError::Network(message) => message.clone(),
                                other => other.to_string(),
                            };
                            stopped = Some(message);
                            break Err(error);
                        }
                        tokio::time::sleep(wait).await;
                    }
                }
            };
            results.push((file.key.clone(), result));
        }
        results
    }
}

enum CheckInstalledError {
    RateLimited {
        wait: Duration,
        error: DictionaryError,
    },
    Failed(DictionaryError),
}

/// Reads seconds from `Retry-After`. Without a header or a number it is 60
/// seconds, and never under 5.
fn rate_limit_wait(retry_after: Option<&str>) -> Duration {
    let seconds = retry_after
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or(DEFAULT_RATE_LIMIT_WAIT.as_secs());
    Duration::from_secs(seconds).max(MIN_RATE_LIMIT_WAIT)
}

fn reserve_rate_limit_wait(remaining: &mut Duration, wait: Duration) -> bool {
    if wait > *remaining {
        return false;
    }
    *remaining -= wait;
    true
}

impl ReaderDict {
    /// `304` means unchanged. `200` with a `Last-Modified` date means changed
    /// when that date differs from the stored one, earlier or later. `200`
    /// without the date is logged and counts as `Unknown`, never as an update.
    async fn check_installed_file(
        &self,
        file: &InstalledFile,
        token: Option<&SecretString>,
    ) -> Result<UpdateCheck, CheckInstalledError> {
        let url = self.file_url(&file.key, file.etymologies);
        let mut request = self.http.head(&url);
        if let Some(date) = &file.validator {
            request = request.header("If-Modified-Since", date);
        }
        let response = authenticate(request, token).send().await.map_err(|error| {
            CheckInstalledError::Failed(DictionaryError::Network(error.to_string()))
        })?;
        let status = response.status();
        match status {
            StatusCode::TOO_MANY_REQUESTS => Err(CheckInstalledError::RateLimited {
                wait: rate_limit_wait(response_header(&response, "retry-after").as_deref()),
                error: DictionaryError::Network(format!("HEAD {url} returned {status}")),
            }),
            StatusCode::NOT_MODIFIED => Ok(UpdateCheck::Unchanged),
            StatusCode::OK => {
                if is_web_page(&response) {
                    return Err(CheckInstalledError::Failed(DictionaryError::Network(
                        format!("HEAD {url} answered with a web page"),
                    )));
                }
                let Some(date) = response_header(&response, "last-modified") else {
                    tracing::debug!(key = %file.key, "update check answer had no Last-Modified");
                    return Ok(UpdateCheck::Unknown);
                };
                if file.validator.as_deref() == Some(date.as_str()) {
                    Ok(UpdateCheck::Unchanged)
                } else {
                    Ok(UpdateCheck::Changed { validator: date })
                }
            }
            status => Err(CheckInstalledError::Failed(DictionaryError::Network(
                format!("HEAD {url} returned {status}"),
            ))),
        }
    }
}

fn decompress_bounded(bytes: &[u8]) -> Result<Vec<u8>, DictionaryError> {
    let mut decoder = GzDecoder::new(bytes).take(MAX_DECODED_CATALOGUE_BYTES.saturating_add(1));
    let mut decoded = Vec::new();
    decoder
        .read_to_end(&mut decoded)
        .map_err(|error| DictionaryError::Damaged(format!("invalid gzip catalogue: {error}")))?;
    if decoded.len() as u64 > MAX_DECODED_CATALOGUE_BYTES {
        return Err(DictionaryError::Damaged(
            "decoded catalogue is too large".to_owned(),
        ));
    }
    Ok(decoded)
}

fn has_format(entry: &DictionaryEntry, format: &str) -> bool {
    entry
        .formats
        .split(',')
        .any(|available| available.trim() == format)
}

fn catalogue_entries(source: SourceId, response: DictionariesResponse) -> Vec<CatalogueEntry> {
    match source {
        SourceId::ReaderDictMonolingual => monolingual_entries(response),
        SourceId::ReaderDictPaid => paid_entries(response),
    }
}

fn paid_entries(response: DictionariesResponse) -> Vec<CatalogueEntry> {
    let mut entries = Vec::new();
    for (from, targets) in response {
        if !valid_source_key(&from) {
            continue;
        }
        for (to, entry) in targets {
            if from == to || !has_format(&entry, "dictorg") {
                continue;
            }
            let key = format!("{from}-{to}");
            if !valid_source_key(&key) {
                continue;
            }
            let released = UnixTimestamp::from(entry.updated);
            entries.push(CatalogueEntry {
                source: SourceId::ReaderDictPaid,
                key,
                from_lang: from.clone(),
                to_lang: to,
                name: entry.name,
                native_name: entry.name_loc,
                words: entry.words,
                version: entry.updated.format(DATE_FORMAT).to_string(),
                released: Some(i64::from(released)),
            });
        }
    }
    entries.sort_by(|left, right| left.key.cmp(&right.key));
    entries
}

fn monolingual_entries(response: DictionariesResponse) -> Vec<CatalogueEntry> {
    let mut entries = Vec::new();
    for (lang, mut targets) in response {
        if !valid_source_key(&lang) {
            continue;
        }
        let Some(entry) = targets.remove(&lang) else {
            continue;
        };
        if !has_format(&entry, "dictorg") {
            continue;
        }
        let released = UnixTimestamp::from(entry.updated);
        entries.push(CatalogueEntry {
            source: SourceId::ReaderDictMonolingual,
            key: lang.clone(),
            from_lang: lang.clone(),
            to_lang: lang,
            name: entry.name,
            native_name: entry.name_loc,
            words: entry.words,
            version: entry.updated.format(DATE_FORMAT).to_string(),
            released: Some(i64::from(released)),
        });
    }
    entries.sort_by(|left, right| left.key.cmp(&right.key));
    entries
}

mod date_serde {
    use chrono::NaiveDate;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    const FORMAT: &str = "%Y-%m-%d";

    pub fn serialize<S>(date: &NaiveDate, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        date.format(FORMAT).to_string().serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<NaiveDate, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        NaiveDate::parse_from_str(&value, FORMAT).map_err(serde::de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary::test_support::{Reply, gzip, spawn_server};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const CATALOGUE: &str = r#"{
        "en": {
            "en": {"formats": "dictorg", "updated": "2026-04-01", "words": 1381375, "name": "English", "name-loc": "English"},
            "fr": {"formats": "dictorg", "updated": "2026-04-01", "words": 50000, "name": "English - French"}
        },
        "fr": {
            "fr": {"formats": "dictorg", "updated": "2026-03-01", "words": 2050655, "name": "French", "name-loc": "français"}
        }
    }"#;

    fn client(base_url: String) -> ReaderDict {
        client_for(SourceId::ReaderDictMonolingual, base_url)
    }

    fn client_for(source: SourceId, base_url: String) -> ReaderDict {
        crate::crypto::init_crypto_provider();
        ReaderDict::new(&base_url, source).expect("client")
    }

    #[test]
    fn archive_urls_use_the_language_key() {
        let client = client("http://127.0.0.1:1".to_owned());
        assert_eq!(
            client.download_url("en"),
            "http://127.0.0.1:1/file/en/dictorg-en-en.zip"
        );
        assert_eq!(
            client.download_url_no_etym("fr"),
            "http://127.0.0.1:1/file/fr/dictorg-fr-fr-noetym.zip"
        );
        assert_eq!(
            client.metadata_url(),
            "http://127.0.0.1:1/api/v1/dictionaries"
        );
        let paid = client_for(SourceId::ReaderDictPaid, "http://127.0.0.1:1".to_owned());
        assert_eq!(
            paid.paid_download_url("es-fr", true),
            "http://127.0.0.1:1/api/v1/license/files/es-fr/dictorg"
        );
        assert_eq!(
            paid.paid_download_url("es-fr", false),
            "http://127.0.0.1:1/api/v1/license/files/es-fr/dictorg?etymologies=0"
        );
    }

    #[test]
    fn catalogue_is_split_between_the_sources() {
        let catalogue = r#"{
            "en": {
                "en": {"formats": "dictorg", "updated": "2026-04-01", "words": 10, "name": "English"},
                "fr": {"formats": "dictorg", "updated": "2026-04-01", "words": 20, "name": "English - French"},
                "de": {"formats": "stardict", "updated": "2026-04-01", "words": 30, "name": "Not dictorg"}
            },
            "all": {
                "fr": {"formats": "dictorg", "updated": "2026-04-01", "words": 40, "name": "Universal"}
            },
            "bad lang": {
                "fr": {"formats": "dictorg", "updated": "2026-04-01", "words": 50, "name": "Malformed"}
            }
        }"#;
        let response: DictionariesResponse = serde_json::from_str(catalogue).expect("catalogue");

        let free = catalogue_entries(SourceId::ReaderDictMonolingual, response.clone());
        assert_eq!(
            free.iter()
                .map(|entry| entry.key.as_str())
                .collect::<Vec<_>>(),
            ["en"]
        );

        let paid = catalogue_entries(SourceId::ReaderDictPaid, response);
        assert_eq!(
            paid.iter()
                .map(|entry| entry.key.as_str())
                .collect::<Vec<_>>(),
            ["all-fr", "en-fr"]
        );
        let universal = paid
            .iter()
            .find(|entry| entry.key == "all-fr")
            .expect("all-fr");
        assert_eq!(universal.from_lang, "all");
        assert_eq!(universal.to_lang, "fr");
        assert_eq!(
            universal.kind(),
            Some(super::super::DictionaryKind::Universal)
        );
    }

    #[test]
    fn formats_are_compared_as_comma_separated_entries() {
        let catalogue = r#"{
            "en": {
                "en": {"formats": "df,dictorg,kobo", "updated": "2026-04-01", "words": 10, "name": "English"},
                "fr": {"formats": "dictorg-nosyn", "updated": "2026-04-01", "words": 20, "name": "English - French"}
            },
            "es": {
                "fr": {"formats": "df,dic,dictorg,kobo,stardict,stardict-nosyn", "updated": "2026-04-01", "words": 30, "name": "Spanish - French"},
                "de": {"formats": "dictorg-nosyn", "updated": "2026-04-01", "words": 40, "name": "Spanish - German"}
            }
        }"#;
        let response: DictionariesResponse = serde_json::from_str(catalogue).expect("catalogue");

        let free = catalogue_entries(SourceId::ReaderDictMonolingual, response.clone());
        assert_eq!(
            free.iter()
                .map(|entry| entry.key.as_str())
                .collect::<Vec<_>>(),
            ["en"]
        );

        let paid = catalogue_entries(SourceId::ReaderDictPaid, response);
        assert_eq!(
            paid.iter()
                .map(|entry| entry.key.as_str())
                .collect::<Vec<_>>(),
            ["es-fr"]
        );
    }

    #[tokio::test]
    async fn list_and_prices_ask_for_json() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        let base_url = spawn_server(move |method, request| {
            recorded.lock().unwrap().push(request.to_ascii_lowercase());
            if request.contains("/api/v1/prices") {
                Reply::ok(br#"{"currency":"EUR","prices":{"single":499}}"#.to_vec())
            } else if method == "HEAD" {
                Reply::ok(Vec::new())
            } else {
                Reply::ok(CATALOGUE.as_bytes().to_vec())
            }
        })
        .await;
        let source = client_for(SourceId::ReaderDictPaid, base_url);
        source
            .check(Some("Mon, 01 Dec 2025 12:00:00 GMT"))
            .await
            .expect("list");
        source.prices().await.expect("prices");

        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 3);
        for request in requests.iter() {
            assert!(request.contains("accept: application/json"), "{request}");
        }
    }

    #[tokio::test]
    async fn unchanged_sends_no_get() {
        let gets = Arc::new(AtomicUsize::new(0));
        let gets_for_server = Arc::clone(&gets);
        let base_url = spawn_server(move |method, _| {
            if method == "GET" {
                gets_for_server.fetch_add(1, Ordering::SeqCst);
            }
            Reply {
                status: "304 Not Modified",
                headers: Vec::new(),
                body: Vec::new(),
            }
        })
        .await;

        let outcome = client(base_url)
            .check(Some("Mon, 01 Dec 2025 12:00:00 GMT"))
            .await
            .expect("check");

        assert!(matches!(outcome, CheckOutcome::Unchanged));
        assert_eq!(gets.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn changed_uses_head_then_gzip_get_and_skips_bilingual_entries() {
        let gets = Arc::new(AtomicUsize::new(0));
        let gets_for_server = Arc::clone(&gets);
        let base_url = spawn_server(move |method, request| {
            if method == "HEAD" {
                assert!(
                    !request
                        .to_ascii_lowercase()
                        .contains("if-modified-since: x")
                );
                return Reply {
                    status: "200 OK",
                    headers: Vec::new(),
                    body: Vec::new(),
                };
            }
            gets_for_server.fetch_add(1, Ordering::SeqCst);
            assert!(
                request
                    .to_ascii_lowercase()
                    .contains("accept-encoding: gzip")
            );
            Reply {
                status: "200 OK",
                headers: vec![
                    (
                        "Last-Modified".to_owned(),
                        "Tue, 02 Dec 2025 12:00:00 GMT".to_owned(),
                    ),
                    ("Content-Encoding".to_owned(), "gzip".to_owned()),
                ],
                body: gzip(CATALOGUE.as_bytes()),
            }
        })
        .await;

        let outcome = client(base_url)
            .check(Some("Mon, 01 Dec 2025 12:00:00 GMT"))
            .await
            .expect("check");
        let CheckOutcome::Changed { entries, validator } = outcome else {
            panic!("expected a changed catalogue");
        };

        assert_eq!(gets.load(Ordering::SeqCst), 1);
        assert_eq!(validator.as_deref(), Some("Tue, 02 Dec 2025 12:00:00 GMT"));
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|entry| entry.from_lang == entry.to_lang));
        assert!(entries.iter().all(|entry| entry.key != "en-fr"));
        let en = entries.iter().find(|entry| entry.key == "en").expect("en");
        assert_eq!(en.version, "2026-04-01");
        assert_eq!(en.words, 1_381_375);
    }

    #[tokio::test]
    async fn plain_catalogue_is_accepted_without_a_validator() {
        let base_url = spawn_server(|method, _| {
            if method == "HEAD" {
                return Reply {
                    status: "200 OK",
                    headers: Vec::new(),
                    body: Vec::new(),
                };
            }
            Reply::ok(CATALOGUE.as_bytes().to_vec())
        })
        .await;

        let outcome = client(base_url).check(None).await.expect("check");
        let CheckOutcome::Changed { entries, validator } = outcome else {
            panic!("expected a changed catalogue");
        };
        assert_eq!(entries.len(), 2);
        assert_eq!(validator, None);
    }

    #[tokio::test]
    async fn failed_get_is_an_error() {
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

        let error = client(base_url)
            .check(Some("Mon, 01 Dec 2025 12:00:00 GMT"))
            .await
            .expect_err("GET failure");
        assert!(matches!(error, DictionaryError::Network(_)));
    }

    #[tokio::test]
    async fn probe_reads_content_range_date_and_sends_the_token() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        let base_url = spawn_server(move |_, request| {
            recorded.lock().unwrap().push(request.to_owned());
            Reply {
                status: "206 Partial Content",
                headers: vec![
                    ("Content-Range".to_owned(), "bytes 0-0/123456".to_owned()),
                    (
                        "Last-Modified".to_owned(),
                        "Thu, 01 Oct 2026 00:00:00 GMT".to_owned(),
                    ),
                ],
                body: vec![0],
            }
        })
        .await;

        let source = client(base_url.clone());
        let token = SecretString::from("rd_secret".to_owned());
        let probe = super::super::probe(
            source.http(),
            &format!("{base_url}/api/v1/license/files/es-fr/dictorg"),
            Some(&token),
        )
        .await
        .expect("probe");
        assert_eq!(probe.size, 123456);
        assert_eq!(
            probe.last_modified.as_deref(),
            Some("Thu, 01 Oct 2026 00:00:00 GMT")
        );
        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(
            requests[0]
                .to_ascii_lowercase()
                .contains("authorization: bearer rd_secret")
        );
    }

    #[tokio::test]
    async fn probe_reads_the_size_of_a_whole_answer_but_not_of_a_web_page() {
        for (content_type, size) in [("application/zip", Some(4)), ("text/html", None)] {
            let base_url = spawn_server(move |_, _| Reply {
                status: "200 OK",
                headers: vec![("Content-Type".to_owned(), content_type.to_owned())],
                body: vec![0; 4],
            })
            .await;
            let source = client(base_url.clone());
            let probe = super::super::probe(source.http(), &base_url, None).await;
            assert_eq!(probe.ok().map(|probe| probe.size), size, "{content_type}");
        }
    }

    #[tokio::test]
    async fn update_check_uses_the_installed_choice_and_date() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = Arc::clone(&seen);
        let base_url = spawn_server(move |_, request| {
            recorded.lock().unwrap().push(request.to_owned());
            Reply {
                status: "304 Not Modified",
                headers: Vec::new(),
                body: Vec::new(),
            }
        })
        .await;
        let source = client_for(SourceId::ReaderDictPaid, base_url.clone());
        let token = SecretString::from("rd_secret".to_owned());
        let results = source
            .check_installed(
                &[InstalledFile {
                    key: "es-fr".to_owned(),
                    etymologies: false,
                    validator: Some("Thu, 01 Oct 2026 00:00:00 GMT".to_owned()),
                }],
                Some(&token),
            )
            .await;
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].1.as_ref().unwrap(), &UpdateCheck::Unchanged);
        let requests = seen.lock().unwrap();
        let lower = requests[0].to_ascii_lowercase();
        assert!(lower.starts_with("head /api/v1/license/files/es-fr/dictorg?etymologies=0 "));
        assert!(lower.contains("if-modified-since: thu, 01 oct 2026 00:00:00 gmt"));
        assert!(lower.contains("authorization: bearer rd_secret"));
        assert!(!lower.contains("accept: application/json"));
    }

    #[test]
    fn rate_limit_wait_uses_default_and_retry_after() {
        assert_eq!(rate_limit_wait(Some("30")), Duration::from_secs(30));
        assert_eq!(rate_limit_wait(None), Duration::from_secs(60));
        assert_eq!(rate_limit_wait(Some("soon")), Duration::from_secs(60));
        assert_eq!(rate_limit_wait(Some("600")), Duration::from_secs(600));
        assert_eq!(rate_limit_wait(Some("0")), Duration::from_secs(5));
    }

    #[test]
    fn repeated_minimum_waits_use_up_the_budget() {
        let mut remaining = RATE_LIMIT_BUDGET;
        let mut rounds = 0;
        while reserve_rate_limit_wait(&mut remaining, rate_limit_wait(Some("0"))) {
            rounds += 1;
        }
        assert_eq!(rounds, 12);
    }

    #[test]
    fn rate_limit_budget_is_shared_across_waits() {
        let mut remaining = RATE_LIMIT_BUDGET;
        assert!(reserve_rate_limit_wait(
            &mut remaining,
            Duration::from_secs(40)
        ));
        assert_eq!(remaining, Duration::from_secs(20));
        assert!(!reserve_rate_limit_wait(
            &mut remaining,
            Duration::from_secs(40)
        ));
        assert_eq!(remaining, Duration::from_secs(20));
    }

    #[tokio::test]
    async fn rate_limited_update_check_retries_the_same_file_after_waiting() {
        let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let attempts = Arc::new(AtomicUsize::new(0));
        let attempts_for_server = Arc::clone(&attempts);
        let base_url = spawn_server(move |_, request| {
            recorded.lock().unwrap().push(request.to_owned());
            if attempts_for_server.fetch_add(1, Ordering::SeqCst) < 3 {
                return Reply {
                    status: "429 Too Many Requests",
                    headers: vec![("Retry-After".to_owned(), "0".to_owned())],
                    body: Vec::new(),
                };
            }
            Reply {
                status: "304 Not Modified",
                headers: Vec::new(),
                body: Vec::new(),
            }
        })
        .await;
        let source = client_for(SourceId::ReaderDictPaid, base_url);
        let token = SecretString::from("rd_secret".to_owned());
        let results = source
            .check_installed(
                &[InstalledFile {
                    key: "es-fr".to_owned(),
                    etymologies: false,
                    validator: Some("Thu, 01 Oct 2026 00:00:00 GMT".to_owned()),
                }],
                Some(&token),
            )
            .await;
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].1.as_ref().unwrap(), &UpdateCheck::Unchanged);
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 4);
        assert!(requests.iter().all(|request| request.contains("es-fr")));
    }

    #[tokio::test]
    async fn wait_beyond_budget_stops_and_marks_the_rest_failed() {
        let requests = Arc::new(std::sync::Mutex::new(Vec::new()));
        let recorded = Arc::clone(&requests);
        let base_url = spawn_server(move |_, request| {
            recorded.lock().unwrap().push(request.to_owned());
            if request.starts_with("HEAD /api/v1/license/files/es-fr/dictorg") {
                return Reply {
                    status: "304 Not Modified",
                    headers: Vec::new(),
                    body: Vec::new(),
                };
            }
            if request.starts_with("HEAD /api/v1/license/files/de-fr/dictorg") {
                return Reply {
                    status: "429 Too Many Requests",
                    headers: vec![("Retry-After".to_owned(), "600".to_owned())],
                    body: Vec::new(),
                };
            }
            Reply {
                status: "304 Not Modified",
                headers: Vec::new(),
                body: Vec::new(),
            }
        })
        .await;
        let source = client_for(SourceId::ReaderDictPaid, base_url);
        let token = SecretString::from("rd_secret".to_owned());
        let results = source
            .check_installed(
                &[
                    InstalledFile {
                        key: "es-fr".to_owned(),
                        etymologies: true,
                        validator: Some("Thu, 01 Oct 2026 00:00:00 GMT".to_owned()),
                    },
                    InstalledFile {
                        key: "de-fr".to_owned(),
                        etymologies: false,
                        validator: None,
                    },
                    InstalledFile {
                        key: "fr-de".to_owned(),
                        etymologies: true,
                        validator: None,
                    },
                ],
                Some(&token),
            )
            .await;
        assert_eq!(results.len(), 3);
        assert_eq!(results[0].0, "es-fr");
        assert_eq!(results[0].1.as_ref().unwrap(), &UpdateCheck::Unchanged);
        assert!(matches!(&results[1].1, Err(DictionaryError::Network(_))));
        assert!(matches!(&results[2].1, Err(DictionaryError::Network(_))));
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].starts_with("HEAD /api/v1/license/files/es-fr/dictorg"));
        assert!(requests[1].starts_with("HEAD /api/v1/license/files/de-fr/dictorg"));
    }

    #[tokio::test]
    async fn update_check_treats_an_html_answer_as_an_error() {
        let base_url = spawn_server(|_, _| Reply {
            status: "200 OK",
            headers: vec![
                (
                    "Content-Type".to_owned(),
                    "text/html; charset=UTF-8".to_owned(),
                ),
                (
                    "Last-Modified".to_owned(),
                    "Thu, 01 Oct 2026 00:00:00 GMT".to_owned(),
                ),
            ],
            body: Vec::new(),
        })
        .await;
        let source = client_for(SourceId::ReaderDictPaid, base_url);
        let token = SecretString::from("rd_secret".to_owned());
        let results = source
            .check_installed(
                &[InstalledFile {
                    key: "es-fr".to_owned(),
                    etymologies: true,
                    validator: Some("Thu, 01 Oct 2026 00:00:00 GMT".to_owned()),
                }],
                Some(&token),
            )
            .await;
        assert_eq!(results.len(), 1);
        assert!(matches!(&results[0].1, Err(DictionaryError::Network(_))));
    }

    /// Checks the real catalogue twice: the second check must not download it.
    ///
    /// Run with: `cargo test -- --ignored`
    #[tokio::test]
    #[ignore = "requires network access to www.reader-dict.com"]
    async fn second_check_is_unchanged_live() {
        let client = client(WEBSITE.to_owned());
        let validator = match client.check(None).await.expect("first check") {
            CheckOutcome::Changed { validator, .. } => validator,
            CheckOutcome::Unchanged => panic!("first live check was unchanged"),
        };
        assert!(
            validator.is_some(),
            "live server did not send Last-Modified"
        );

        let outcome = client
            .check(validator.as_deref())
            .await
            .expect("second check");
        assert!(matches!(outcome, CheckOutcome::Unchanged));
    }
}
