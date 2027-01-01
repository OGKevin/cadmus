//! Dictionary sources: the contract each one implements, and its
//! implementations.
//!
//! A source knows its own facts ([`SourceInfo`]), how to check its catalogue
//! and what to download ([`DictionarySource`]). Installing, unpacking and
//! bookkeeping are shared and live in [`super::service`].

mod reader_dict;

use super::errors::DictionaryError;
use cadmus_http::Client;

use std::collections::HashMap;
use std::fmt;
use std::future::Future;
use std::str::FromStr;

const READER_DICT_ADDRESS: &str = reader_dict::WEBSITE;

/// Identifies one dictionary source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourceId {
    /// reader.dict monolingual dictionaries.
    ReaderDictMonolingual,
    /// reader.dict Bilingual and Universal dictionaries.
    ReaderDictPaid,
}

impl SourceId {
    /// Every source in a stable order.
    pub const ALL: [Self; 2] = [Self::ReaderDictMonolingual, Self::ReaderDictPaid];

    /// Facts about the source that need no request.
    pub fn info(self) -> &'static SourceInfo {
        match self {
            Self::ReaderDictMonolingual => &reader_dict::MONOLINGUAL,
            Self::ReaderDictPaid => &reader_dict::PAID,
        }
    }

    /// The kind of dictionary `key` names, derived from its languages.
    pub fn kind(self, key: &str) -> Option<DictionaryKind> {
        match (self.info().languages)(key)? {
            SourceLanguages::Pair { from, to } if from == to => Some(DictionaryKind::Monolingual),
            SourceLanguages::Pair { .. } => Some(DictionaryKind::Bilingual),
            SourceLanguages::Universal { .. } => Some(DictionaryKind::Universal),
        }
    }

    /// Opens the source at its own address.
    pub(crate) fn open(self) -> Result<Source, DictionaryError> {
        self.open_at(&reader_dict_address())
    }

    /// Opens the source at `base_url`, which tests point at a local server.
    pub(crate) fn open_at(self, base_url: &str) -> Result<Source, DictionaryError> {
        Ok(match self {
            Self::ReaderDictMonolingual => Source::ReaderDictMonolingual(
                reader_dict::ReaderDict::new(base_url, SourceId::ReaderDictMonolingual)?,
            ),
            Self::ReaderDictPaid => Source::ReaderDictPaid(reader_dict::ReaderDict::new(
                base_url,
                SourceId::ReaderDictPaid,
            )?),
        })
    }

    /// Stable identifier stored in the database and used by the API.
    pub fn as_str(self) -> &'static str {
        self.info().id
    }
}

impl fmt::Display for SourceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for SourceId {
    type Err = DictionaryError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|source| source.as_str() == value)
            .ok_or_else(|| DictionaryError::NotFound(format!("unknown dictionary source: {value}")))
    }
}

#[cfg(any(feature = "emulator", feature = "test", test))]
fn normalized_address(value: Option<&str>) -> Option<&str> {
    let value = value?.trim_end_matches('/');
    (!value.is_empty()).then_some(value)
}

#[cfg(any(feature = "emulator", feature = "test", test))]
fn choose_reader_dict_address(runtime: Option<&str>, build: Option<&str>) -> String {
    normalized_address(runtime)
        .or_else(|| normalized_address(build))
        .unwrap_or(READER_DICT_ADDRESS)
        .to_owned()
}

#[cfg(any(feature = "emulator", feature = "test"))]
fn reader_dict_address() -> String {
    choose_reader_dict_address(
        std::env::var("CADMUS_READER_DICT_URL").ok().as_deref(),
        option_env!("CADMUS_READER_DICT_URL"),
    )
}

#[cfg(not(any(feature = "emulator", feature = "test")))]
fn reader_dict_address() -> String {
    READER_DICT_ADDRESS.to_owned()
}

/// What a dictionary of a source translates between.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceLanguages {
    /// Words in one language, definitions in one language (may be equal).
    Pair { from: String, to: String },
    /// Words of every language, definitions in one language.
    Universal { to: String },
}

/// What a dictionary of a source is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DictionaryKind {
    Monolingual,
    Bilingual,
    Universal,
}

/// An amount in the smallest unit of its currency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Price {
    pub cents: u32,
    pub currency: String,
}

/// Facts about a source that need no request.
#[derive(Debug)]
pub struct SourceInfo {
    /// Stable identifier stored in the database and used by the API.
    pub id: &'static str,
    /// Name shown to the user.
    pub name: &'static str,
    /// Subdirectory of `dictionaries/` that holds this source's dictionaries.
    pub folder: &'static str,
    pub website: &'static str,
    /// Licence of every dictionary, when the source has a single one.
    pub licence: Option<&'static str>,
    /// Whether dictionaries can be downloaded with etymologies.
    pub offers_etymologies: bool,
    /// Whether dictionaries need to be purchased.
    pub paid: bool,
    /// Derives the word and definition languages from a dictionary's key.
    pub languages: fn(&str) -> Option<SourceLanguages>,
}

/// What a source must implement.
pub(crate) trait DictionarySource: fmt::Debug + Send + Sync {
    /// The HTTP client used for this source's requests and downloads.
    fn http(&self) -> &Client;

    /// Asks whether the catalogue changed since `validator`, the value the
    /// previous check returned.
    fn check(
        &self,
        validator: Option<&str>,
    ) -> impl Future<Output = Result<CheckOutcome, DictionaryError>> + Send;

    /// The prices of a paid source, or nothing for a free one.
    fn prices(
        &self,
    ) -> impl Future<Output = Result<Option<HashMap<String, Price>>, DictionaryError>> + Send;

    /// Describes the archive of `entry` with the given etymology choice.
    fn download(&self, entry: &CatalogueEntry, etymologies: bool) -> DownloadSpec;
}

/// An opened source, picked by its [`SourceId`].
#[derive(Debug)]
pub(crate) enum Source {
    ReaderDictMonolingual(reader_dict::ReaderDict),
    ReaderDictPaid(reader_dict::ReaderDict),
}

impl DictionarySource for Source {
    fn http(&self) -> &Client {
        match self {
            Self::ReaderDictMonolingual(source) => source.http(),
            Self::ReaderDictPaid(source) => source.http(),
        }
    }

    async fn check(&self, validator: Option<&str>) -> Result<CheckOutcome, DictionaryError> {
        match self {
            Self::ReaderDictMonolingual(source) => source.check(validator).await,
            Self::ReaderDictPaid(source) => source.check(validator).await,
        }
    }

    async fn prices(&self) -> Result<Option<HashMap<String, Price>>, DictionaryError> {
        match self {
            Self::ReaderDictMonolingual(source) => source.prices().await,
            Self::ReaderDictPaid(source) => source.prices().await,
        }
    }

    fn download(&self, entry: &CatalogueEntry, etymologies: bool) -> DownloadSpec {
        match self {
            Self::ReaderDictMonolingual(source) => source.download(entry, etymologies),
            Self::ReaderDictPaid(source) => source.download(entry, etymologies),
        }
    }
}

/// Whether `key` is safe to use as a directory name and database key.
pub(crate) fn valid_source_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// One dictionary listed by a source's catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogueEntry {
    pub source: SourceId,
    pub key: String,
    pub from_lang: String,
    pub to_lang: String,
    pub name: Option<String>,
    pub native_name: Option<String>,
    pub words: u64,
    pub version: String,
    pub released: Option<i64>,
}

impl CatalogueEntry {
    /// What kind of dictionary this entry is.
    pub fn kind(&self) -> Option<DictionaryKind> {
        self.source.kind(&self.key)
    }
}

/// Outcome of asking a source whether its catalogue changed.
#[derive(Debug, Clone)]
pub enum CheckOutcome {
    Unchanged,
    Changed {
        entries: Vec<CatalogueEntry>,
        validator: Option<String>,
    },
}

/// Everything needed to download one archive.
#[derive(Debug, Clone)]
pub struct DownloadSpec {
    pub url: String,
    /// Name given to the unpacked `.index` and `.dict` files.
    pub(crate) file_stem: String,
}

/// Reads an HTTP response body, refusing anything larger than `limit` bytes.
pub(crate) async fn read_body_bounded(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, DictionaryError> {
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| DictionaryError::Network(error.to_string()))?
    {
        if body.len().saturating_add(chunk.len()) > limit {
            return Err(DictionaryError::Damaged(format!(
                "response exceeds {limit} bytes"
            )));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// A response header, when it is present and not empty.
fn response_header(response: &reqwest::Response, name: &str) -> Option<String> {
    response
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Asks the server for the size of the file at `url` without downloading it.
pub(crate) async fn probe_size(http: &Client, url: &str) -> Result<u64, DictionaryError> {
    let response = http
        .head(url)
        .header("Range", "bytes=0-0")
        .send()
        .await
        .map_err(|error| DictionaryError::Network(error.to_string()))?
        .error_for_status()
        .map_err(|error| DictionaryError::Network(error.to_string()))?;
    response_header(&response, "content-range")
        .and_then(|value| value.rsplit('/').next().and_then(|size| size.parse().ok()))
        .ok_or_else(|| {
            DictionaryError::Network(format!("{url} did not report a Content-Range size"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_ids_round_trip() {
        for id in SourceId::ALL {
            assert_eq!(id.as_str().parse::<SourceId>().unwrap(), id);
        }
    }

    #[test]
    fn stored_ids_and_folders_stay_stable() {
        let stored = SourceId::ALL.map(|source| (source.info().id, source.info().folder));
        assert_eq!(
            stored,
            [
                ("reader-dict-monolingual", "reader-dict"),
                ("reader-dict-paid", "reader-dict-paid"),
            ]
        );
    }

    #[test]
    fn source_languages_come_from_the_key() {
        assert_eq!(
            (SourceId::ReaderDictMonolingual.info().languages)("fr"),
            Some(SourceLanguages::Pair {
                from: "fr".to_owned(),
                to: "fr".to_owned(),
            })
        );
    }

    #[test]
    fn paid_source_languages_and_kinds() {
        let languages = SourceId::ReaderDictPaid.info().languages;
        assert_eq!(
            languages("es-fr"),
            Some(SourceLanguages::Pair {
                from: "es".to_owned(),
                to: "fr".to_owned(),
            })
        );
        assert_eq!(
            languages("all-fr"),
            Some(SourceLanguages::Universal {
                to: "fr".to_owned(),
            })
        );
        assert_eq!(languages("fr-fr"), None);
        assert_eq!(languages("es"), None);
        assert_eq!(languages("es-fr-de"), None);
        assert_eq!(
            SourceId::ReaderDictPaid.kind("es-fr"),
            Some(DictionaryKind::Bilingual)
        );
        assert_eq!(
            SourceId::ReaderDictPaid.kind("all-fr"),
            Some(DictionaryKind::Universal)
        );
        assert_eq!(
            SourceId::ReaderDictMonolingual.kind("fr"),
            Some(DictionaryKind::Monolingual)
        );
    }

    #[test]
    fn reader_dict_address_prefers_runtime_then_build_time() {
        assert_eq!(
            choose_reader_dict_address(Some("http://runtime/"), None),
            "http://runtime"
        );
        assert_eq!(
            choose_reader_dict_address(None, Some("http://build/")),
            "http://build"
        );
        assert_eq!(
            choose_reader_dict_address(Some("http://runtime"), Some("http://build")),
            "http://runtime"
        );
        assert_eq!(
            choose_reader_dict_address(Some(""), Some("http://build")),
            "http://build"
        );
        assert_eq!(
            choose_reader_dict_address(Some("/"), Some("")),
            READER_DICT_ADDRESS
        );
        assert_eq!(choose_reader_dict_address(None, None), READER_DICT_ADDRESS);
    }

    #[cfg(not(any(feature = "emulator", feature = "test")))]
    #[test]
    fn reader_dict_address_is_the_constant_without_dev_features() {
        assert_eq!(reader_dict_address(), READER_DICT_ADDRESS);
    }
}
