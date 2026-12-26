//! reader.dict catalogue client.
//!
//! The client serves both reader.dict sources: the free monolingual one and
//! the paid one with Bilingual and Universal dictionaries.

use std::collections::HashMap;
use std::io::Read as _;

use crate::db::types::UnixTimestamp;
use cadmus_http::Client;
use chrono::NaiveDate;
use flate2::read::GzDecoder;
use http::StatusCode;
use serde::{Deserialize, Serialize};

use super::{
    CatalogueEntry, CheckOutcome, DictionarySource, DownloadSpec, Price, SourceId, SourceInfo,
    SourceLanguages, read_body_bounded, response_header, valid_source_key,
};
use crate::dictionary::errors::DictionaryError;

pub(super) const WEBSITE: &str = "https://www.reader-dict.com";

/// The licence is stated at <https://www.reader-dict.com/about#funding>.
pub(super) const MONOLINGUAL: SourceInfo = SourceInfo {
    id: "reader-dict-monolingual",
    name: "reader.dict",
    folder: "reader-dict",
    website: WEBSITE,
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
    website: WEBSITE,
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

fn monolingual_languages(key: &str) -> Option<SourceLanguages> {
    valid_source_key(key).then(|| SourceLanguages::Pair {
        from: key.to_owned(),
        to: key.to_owned(),
    })
}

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

/// HTTP-only reader.dict client. Persistence belongs to the service.
pub(crate) struct ReaderDict {
    http: Client,
    base_url: String,
    source: SourceId,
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
}

impl DictionarySource for ReaderDict {
    fn http(&self) -> &Client {
        &self.http
    }

    /// Sends a conditional HEAD first, then downloads the catalogue only when
    /// the server reports a change.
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

    fn download(&self, entry: &CatalogueEntry, etymologies: bool) -> DownloadSpec {
        let url = match self.source {
            SourceId::ReaderDictMonolingual => {
                if etymologies {
                    self.download_url(&entry.key)
                } else {
                    self.download_url_no_etym(&entry.key)
                }
            }
            SourceId::ReaderDictPaid => self.paid_download_url(&entry.key, etymologies),
        };
        DownloadSpec {
            url,
            file_stem: format!("Reader-Dict-{}", entry.key),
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
    async fn probe_size_reads_content_range() {
        let base_url = spawn_server(|_, _| Reply {
            status: "206 Partial Content",
            headers: vec![("Content-Range".to_owned(), "bytes 0-0/123456".to_owned())],
            body: vec![0],
        })
        .await;

        let source = client(base_url.clone());
        let size =
            super::super::probe_size(source.http(), &format!("{base_url}/file/en/archive.zip"))
                .await
                .expect("probe");
        assert_eq!(size, 123456);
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
