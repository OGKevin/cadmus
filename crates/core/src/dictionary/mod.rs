//! A dict format (`*.dict`) reader crate.
//!
//! This crate can read dictionaries in the dict format, as used by dictd. It supports both
//! uncompressed and compressed dictionaries.
//!
//! It also provides support for dictionaries from external sources.

mod archive;
mod db;
mod dictreader;
mod errors;
mod id;
pub(crate) mod language;
mod loaded;
mod lookup;
mod migrations;

pub use db::DictionaryDb;
cfg_select! {
    feature = "bench" => { pub mod indexing; }
    _ => { mod indexing; }
}

cfg_select! {
    feature = "bench" => { pub mod db_index; }
    _ => { pub(crate) mod db_index; }
}
mod registry;
mod service;
pub(crate) mod source;
#[cfg(test)]
pub(crate) mod test_support;
pub(crate) mod upload;

pub(crate) use errors::DictionaryError;
pub(crate) use id::{DictionaryId, dictionary_id_from_relative_path};
pub(crate) use loaded::{
    LoadedDictionaries, LoadedDictionary, SharedDictionaries, load_dictionaries,
};
#[cfg(test)]
pub(crate) use lookup::MAX_SUGGESTIONS;
pub(crate) use lookup::{DictionaryAnswer, Limits, LookupProblem, MAX_WORD_BYTES, Spelling};
pub(crate) use service::{DictionaryService, InstallProgress, reconcile_installed_dictionaries};
pub(crate) use source::{CatalogueEntry, DictionaryKind, Price, SourceId, SourceLanguages};

use std::collections::HashSet;
use std::path::PathBuf;

use self::db_index::{DbIndexReader, Suggestion};
use self::dictreader::{DictReader, load_dict};
pub(crate) use self::indexing::{Entry, apply_transform, decode_number, normalize};
use sqlx::SqlitePool;
use tokio::sync::Mutex as AsyncMutex;

/// One dictionary: its words in the database and its content file.
///
/// Private to this module: [`loaded::LoadedDictionaries::look_up`] is the way to look a
/// word up. Files are read on the blocking pool, behind a lock per dictionary.
pub(crate) struct Dictionary {
    index: DbIndexReader,
    state: IndexState,
    content_path: PathBuf,
    metadata: AsyncMutex<Option<Metadata>>,
    content: AsyncMutex<Option<Box<dyn DictReader>>>,
}

/// The special metadata entries that we care about.
///
/// These entries should appear close to the beginning of the index file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Metadata {
    pub all_chars: bool,
    pub case_sensitive: bool,
}

/// One entry of a dictionary, with its body unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LookupEntry {
    pub(crate) headword: String,
    pub(crate) body: String,
}

/// Why the content file of a dictionary could not be read.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ReadError {
    #[error(transparent)]
    Dictionary(#[from] errors::DictError),
    #[error("dictionary read task failed: {0}")]
    Task(#[from] tokio::task::JoinError),
}

impl Dictionary {
    /// Creates a dictionary without opening its content file.
    fn new(pool: &SqlitePool, state: IndexState, content_path: PathBuf) -> Self {
        Self {
            index: DbIndexReader::new(pool, Some(state.dict_id)),
            state,
            content_path,
            metadata: AsyncMutex::new(None),
            content: AsyncMutex::new(None),
        }
    }

    /// Whether all words were in the database when this dictionary was created.
    fn is_indexed(&self) -> bool {
        self.state.completed
    }

    /// Finds the entries for `word` as typed or, without any, in lower case.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(word = %word)))]
    async fn find(&self, word: &str) -> Vec<Entry> {
        let metadata = self.metadata().await;
        let typed = transform(word, metadata);
        let entries = self.find_words(&typed, false).await;
        if !entries.is_empty() {
            return entries;
        }
        let lower = transform(&word.to_lowercase(), metadata);
        if lower == typed {
            return Vec::new();
        }
        self.find_words(&lower, false).await
    }

    /// Finds the entries spelled like `word`, as typed and in lower case.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(word = %word)))]
    async fn find_similar(&self, word: &str) -> Vec<Entry> {
        let metadata = self.metadata().await;
        let typed = transform(word, metadata);
        let mut entries = self.find_words(&typed, true).await;
        let lower = transform(&word.to_lowercase(), metadata);
        if lower != typed {
            let seen: HashSet<(String, u64)> = entries
                .iter()
                .map(|entry| (entry.headword.clone(), entry.offset))
                .collect();
            entries.extend(
                self.find_words(&lower, true)
                    .await
                    .into_iter()
                    .filter(|entry| !seen.contains(&(entry.headword.clone(), entry.offset))),
            );
        }
        entries
    }

    /// Returns up to `limit` distinct normalized words that start with
    /// `prefix`, after applying the same character and case transform as
    /// lookups.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(prefix = %prefix, limit)))]
    async fn suggest(&self, prefix: &str, limit: usize) -> Vec<Suggestion> {
        let query = transform(prefix, self.metadata().await);
        if query.is_empty() {
            return Vec::new();
        }
        self.index.suggest(self.state.dict_id, &query, limit).await
    }

    /// Reads the bodies of `entries`, up to the first that would bring the
    /// headwords and bodies over `max_bytes`.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(count = entries.len())))]
    async fn read(
        &self,
        entries: Vec<Entry>,
        max_bytes: usize,
    ) -> Result<Vec<LookupEntry>, ReadError> {
        if entries.is_empty() || max_bytes == 0 {
            return Ok(Vec::new());
        }
        self.with_content(move |reader| read_entries(reader, entries, max_bytes))
            .await
    }

    /// Returns the name given with the `-s` option of `dictfmt`, if there is a
    /// readable one.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    async fn short_name(&self) -> Option<String> {
        let word = if self.metadata().await.all_chars {
            "00-database-short"
        } else {
            "00databaseshort"
        };
        let entry = self.index.find(word, false).await.into_iter().next()?;
        let text = self
            .with_content(move |reader| reader.fetch_definition(entry.offset, entry.size))
            .await
            .ok()?;
        let start = text
            .find('\n')
            .filter(|position| *position < text.len() - 1)
            .unwrap_or(0);
        Some(text[start..].trim().to_owned())
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(path = %self.content_path.display())))]
    async fn open(&self) -> Result<(), ReadError> {
        self.with_content(|_| Ok(())).await
    }

    /// Runs `read` with the content file on the blocking pool. The file is
    /// opened on first use and stays open.
    async fn with_content<T: Send + 'static>(
        &self,
        read: impl FnOnce(&mut dyn DictReader) -> Result<T, errors::DictError> + Send + 'static,
    ) -> Result<T, ReadError> {
        let mut content = self.content.lock().await;
        let opened = content.take();
        let path = self.content_path.clone();
        let span = tracing::Span::current();
        let (reader, result) = crate::runtime::spawn_blocking(move || {
            span.in_scope(|| {
                let mut reader = match opened {
                    Some(reader) => reader,
                    None => load_dict(&path)?,
                };
                let result = read(reader.as_mut());
                Ok::<_, errors::DictError>((reader, result))
            })
        })
        .await??;
        *content = Some(reader);
        Ok(result?)
    }

    /// Reads how words were changed before they were stored. The answer is
    /// kept only once all words are stored, because the entries that declare
    /// it can still be missing before that.
    async fn metadata(&self) -> Metadata {
        if !self.state.completed {
            return self.detect_metadata().await;
        }
        let mut known = self.metadata.lock().await;
        if let Some(metadata) = *known {
            return metadata;
        }
        let metadata = self.detect_metadata().await;
        *known = Some(metadata);
        metadata
    }

    async fn detect_metadata(&self) -> Metadata {
        let all_chars = !self
            .index
            .find("00-database-allchars", false)
            .await
            .is_empty();
        let case_word = if all_chars {
            "00-database-case-sensitive"
        } else {
            "00databasecasesensitive"
        };
        Metadata {
            all_chars,
            case_sensitive: !self.index.find(case_word, false).await.is_empty(),
        }
    }

    /// Queries the index without returning entries that describe the
    /// dictionary itself. Headwords that start with `00-database-` or
    /// `00database` are left out of lookups and similar spellings.
    async fn find_words(&self, query: &str, fuzzy: bool) -> Vec<Entry> {
        let mut entries = self.index.find(query, fuzzy).await;
        entries.retain(|entry| {
            !entry.headword.starts_with("00-database-") && !entry.headword.starts_with("00database")
        });
        entries
    }
}

fn transform(word: &str, metadata: Metadata) -> String {
    apply_transform(word, !metadata.all_chars, !metadata.case_sensitive)
}

fn read_entries(
    reader: &mut dyn DictReader,
    entries: Vec<Entry>,
    max_bytes: usize,
) -> Result<Vec<LookupEntry>, errors::DictError> {
    let mut read = Vec::new();
    let mut left = max_bytes;
    for entry in entries {
        let headword = entry.original.unwrap_or(entry.headword);
        let Some(left_for_body) = left.checked_sub(headword.len()) else {
            break;
        };
        let body = reader.fetch_definition(entry.offset, entry.size)?;
        let Some(left_after) = left_for_body.checked_sub(body.len()) else {
            break;
        };
        left = left_after;
        read.push(LookupEntry { headword, body });
    }
    Ok(read)
}

/// How far the words of one dictionary are in the database.
#[derive(Debug, Clone, Copy)]
struct IndexState {
    dict_id: i64,
    completed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    // Resolved from CARGO_MANIFEST_DIR, not a bare relative path: the USB-share
    // tests call `set_current_dir("/tmp")`, which is process-global, so a
    // relative path here would break whenever those tests run first.
    fn testdata(name: &str) -> String {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/dictionary/testdata")
            .join(name)
            .to_string_lossy()
            .into_owned()
    }
    type TestEntry = (&'static str, i64, i64, Option<&'static str>);

    const CASE_INSENSITIVE_ENTRIES: &[TestEntry] = &[
        ("00-database-allchars", 1, 1, None),
        ("bar", 443, 30, None),
        ("foo", 428, 15, None),
        ("straße", 516, 44, None),
    ];

    const CASE_SENSITIVE_ENTRIES: &[TestEntry] = &[
        ("00-database-allchars", 1, 1, None),
        ("00-database-case-sensitive", 2, 1, None),
        ("Bar", 459, 30, None),
        ("foo", 444, 15, None),
        ("straße", 532, 44, None),
    ];

    async fn load_test_dictionary(
        content_path: &str,
        entries: &[TestEntry],
        case_sensitive: bool,
        all_chars: bool,
    ) -> Dictionary {
        let db = DictionaryDb::open(":memory:")
            .await
            .expect("in-memory dictionary database");

        sqlx::query!(
                r#"INSERT INTO dictionary_index_meta (fingerprint, total_lines, indexed_lines, completed)
                   VALUES ('test', 0, 0, 0)"#,
            )
            .execute(db.pool())
            .await
            .expect("insert meta");

        for (word, offset, size, original) in entries {
            let normalized = apply_transform(word, !all_chars, !case_sensitive);
            let stored_original = if normalized != *word {
                Some(*word)
            } else {
                None
            };
            let final_original = original.or(stored_original);

            sqlx::query!(
                    r#"INSERT OR IGNORE INTO dictionary_index_entry (dict_id, word, offset, size, original)
                       VALUES (?, ?, ?, ?, ?)"#,
                    1_i64,
                    normalized,
                    offset,
                    size,
                    final_original,
                )
                .execute(db.pool())
                .await
                .expect("insert entry");
        }

        let state = IndexState {
            dict_id: 1,
            completed: false,
        };
        let dictionary = Dictionary::new(db.pool(), state, content_path.into());
        dictionary.open().await.expect("open content");
        dictionary
    }

    async fn read_all(dict: &Dictionary, entries: Vec<Entry>) -> Vec<LookupEntry> {
        dict.read(entries, usize::MAX).await.expect("read entries")
    }

    async fn assert_dict_word_exists(dict: &Dictionary, headword: &str, definition: &str) {
        let search = read_all(dict, dict.find(headword).await).await;
        assert_eq!(search.len(), 1, "{headword}");
        assert!(search[0].body.contains(definition));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn test_load_dictionary_from_db() {
        let r = load_test_dictionary(
            &testdata("case_insensitive_dict.dict"),
            CASE_INSENSITIVE_ENTRIES,
            false,
            true,
        )
        .await;
        let metadata = r.metadata().await;
        assert!(
            metadata.all_chars,
            "the test data declares 00-database-allchars"
        );
        assert!(
            !metadata.case_sensitive,
            "case-insensitive test data has no 00-database-case-sensitive entry"
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn test_dictionary_lookup_case_insensitive() {
        let r = load_test_dictionary(
            &testdata("case_insensitive_dict.dict"),
            CASE_INSENSITIVE_ENTRIES,
            false,
            true,
        )
        .await;
        let dict = r;

        assert_dict_word_exists(&dict, "bar", "test for case-sensitivity").await;
        assert_dict_word_exists(&dict, "Bar", "test for case-sensitivity").await;
        assert_dict_word_exists(&dict, "straße", "test for non-latin case-sensitivity").await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn test_dictionary_lookup_case_insensitive_fuzzy() {
        let r = load_test_dictionary(
            &testdata("case_insensitive_dict.dict"),
            CASE_INSENSITIVE_ENTRIES,
            false,
            true,
        )
        .await;
        let dict = r;

        let search = read_all(&dict, dict.find_similar("ba").await).await;
        assert_eq!(search.len(), 1);
        assert_eq!(search[0].headword, "bar");
        assert!(search[0].body.contains("test for case-sensitivity"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn test_dictionary_lookup_case_sensitive() {
        let r = load_test_dictionary(
            &testdata("case_sensitive_dict.dict"),
            CASE_SENSITIVE_ENTRIES,
            true,
            true,
        )
        .await;
        let dict = r;

        assert_dict_word_exists(&dict, "Bar", "test for case-sensitivity").await;
        assert_dict_word_exists(&dict, "straße", "test for non-latin case-sensitivity").await;

        assert!(
            dict.find("bar").await.is_empty(),
            "a case-sensitive dictionary must not match \"bar\" against \"Bar\""
        );
        assert!(
            dict.find("strasse").await.is_empty(),
            "a case-sensitive dictionary must not fold \"ß\" to \"ss\""
        );
        assert_dict_word_exists(&dict, "FOO", "").await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn test_dictionary_lookup_case_sensitive_fuzzy() {
        let r = load_test_dictionary(
            &testdata("case_sensitive_dict.dict"),
            CASE_SENSITIVE_ENTRIES,
            true,
            true,
        )
        .await;
        let dict = r;

        let search = read_all(&dict, dict.find_similar("Ba").await).await;
        assert_eq!(search.len(), 1);
        assert_eq!(search[0].headword, "Bar");
        assert!(search[0].body.contains("test for case-sensitivity"));
    }
}
