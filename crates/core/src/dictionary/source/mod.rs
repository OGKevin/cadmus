//! Dictionary sources: the contract each one implements, and its
//! implementations.
//!
//! A source knows its own facts ([`SourceInfo`]), how to check its catalogue
//! and what to download ([`DictionarySource`]). Installing, unpacking and
//! bookkeeping are shared and live in [`super::service`].

mod reader_dict;

use super::errors::DictionaryError;
use crate::http::Client;

use std::fmt;
use std::future::Future;
use std::str::FromStr;

/// Identifies one dictionary source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SourceId {
    /// Reader-dict monolingual dictionaries.
    ReaderDictMonolingual,
}

impl SourceId {
    /// Every source in a stable order.
    pub const ALL: [Self; 1] = [Self::ReaderDictMonolingual];

    /// Facts about the source that need no request.
    pub fn info(self) -> &'static SourceInfo {
        match self {
            Self::ReaderDictMonolingual => &reader_dict::MONOLINGUAL,
        }
    }

    /// Opens the source at its own website.
    pub(crate) fn open(self) -> Result<Source, DictionaryError> {
        self.open_at(self.info().website)
    }

    /// Opens the source at `base_url`, which tests point at a local server.
    pub(crate) fn open_at(self, base_url: &str) -> Result<Source, DictionaryError> {
        Ok(match self {
            Self::ReaderDictMonolingual => {
                Source::ReaderDictMonolingual(reader_dict::ReaderDict::new(base_url)?)
            }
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
    /// Derives the word and definition languages from a dictionary's key.
    pub languages: fn(&str) -> Option<(String, String)>,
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

    /// Describes the archive of `entry` with the given etymology choice.
    fn download(&self, entry: &CatalogueEntry, etymologies: bool) -> DownloadSpec;
}

/// An opened source, picked by its [`SourceId`].
#[derive(Debug)]
pub(crate) enum Source {
    ReaderDictMonolingual(reader_dict::ReaderDict),
}

impl DictionarySource for Source {
    fn http(&self) -> &Client {
        match self {
            Self::ReaderDictMonolingual(source) => source.http(),
        }
    }

    async fn check(&self, validator: Option<&str>) -> Result<CheckOutcome, DictionaryError> {
        match self {
            Self::ReaderDictMonolingual(source) => source.check(validator).await,
        }
    }

    fn download(&self, entry: &CatalogueEntry, etymologies: bool) -> DownloadSpec {
        match self {
            Self::ReaderDictMonolingual(source) => source.download(entry, etymologies),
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
        assert_eq!(stored, [("reader-dict-monolingual", "reader-dict")]);
    }

    #[test]
    fn source_languages_come_from_the_key() {
        assert_eq!(
            (SourceId::ReaderDictMonolingual.info().languages)("fr"),
            Some(("fr".to_owned(), "fr".to_owned()))
        );
    }
}
