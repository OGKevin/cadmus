//! A dict format (`*.dict`) reader crate.
//!
//! This crate can read dictionaries in the dict format, as used by dictd. It supports both
//! uncompressed and compressed dictionaries.
//!
//! It also provides support for downloading dictionaries from the monolingual project.

mod db;
mod dictreader;
mod errors;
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
mod monolingual;

pub(crate) use monolingual::{
    DictionaryEntry, MonolingualDictionaryService, dictionary_label,
    reconcile_installed_dictionaries,
};

use std::collections::HashMap;
use std::path::Path;

use self::dictreader::DictReader;
use self::indexing::IndexReader;
pub(crate) use self::indexing::{Entry, apply_transform, normalize};
use crate::db::types::{FileSize, UnixTimestamp};
use crate::helpers::{FingerprintStamp, Fp};
use sqlx::SqlitePool;

/// A dictionary wrapper.
///
/// A dictionary is made up of a `*.dict` or `*.dict.dz` file with the actual content and a
/// `*.index` file with a list of all headwords and with positions in the dict file + length
/// information. It provides a convenience function to look up headwords directly, without caring
/// about the details of the index and the underlying dict format.
pub struct Dictionary {
    content: Box<dyn DictReader>,
    index: Box<dyn IndexReader>,
    metadata: Metadata,
}

/// The special metadata entries that we care about.
///
/// These entries should appear close to the beginning of the index file.
pub struct Metadata {
    pub all_chars: bool,
    pub case_sensitive: bool,
}

impl Dictionary {
    /// Look up a word in a dictionary.
    ///
    /// Words are looked up in the index and then retrieved from the dict file. If no word was
    /// found, the returned vector is empty. Errors result from the parsing of the underlying files.
    ///
    /// Normalization (lowercasing, char filtering) is applied at index time, so the query word
    /// must be normalized the same way before calling this method.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(word = %word, fuzzy)))]
    pub async fn lookup(
        &mut self,
        word: &str,
        fuzzy: bool,
    ) -> Result<Vec<[String; 2]>, errors::DictError> {
        let query = apply_transform(
            word,
            !self.metadata.all_chars,
            !self.metadata.case_sensitive,
        );
        let entries = self
            .index
            .load_and_find(&query, fuzzy, &self.metadata)
            .await;
        let mut results = Vec::new();
        for entry in entries.into_iter() {
            results.push([
                entry.original.unwrap_or(entry.headword),
                self.content.fetch_definition(entry.offset, entry.size)?,
            ]);
        }
        Ok(results)
    }

    /// Retreive metadata from the dictionaries.
    ///
    /// The metadata headwords start with `00-database-` or `00database`.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(name = %name)))]
    pub async fn metadata(&mut self, name: &str) -> Result<String, errors::DictError> {
        let mut query = format!("00-database-{}", name);
        if !self.metadata.all_chars {
            query = query.replace(|c: char| !c.is_alphanumeric(), "");
        }
        let entries = self.index.find(&query, false).await;
        let entry = entries
            .get(0)
            .ok_or_else(|| errors::DictError::WordNotFound(name.into()))?;
        self.content
            .fetch_definition(entry.offset, entry.size)
            .map(|def| {
                let start = def
                    .find('\n')
                    .filter(|pos| *pos < def.len() - 1)
                    .unwrap_or(0);
                def[start..].trim().to_string()
            })
    }

    /// Get the short name.
    ///
    /// This returns the short name of a dictionary. This corresponds to the
    /// value passed to the `-s` option of `dictfmt`.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub async fn short_name(&mut self) -> Result<String, errors::DictError> {
        self.metadata("short").await
    }

    /// Get the URL.
    ///
    /// This returns the URL of a dictionary. This corresponds to the
    /// value passed to the `-u` option of `dictfmt`.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub async fn url(&mut self) -> Result<String, errors::DictError> {
        self.metadata("url").await
    }
}

/// Maps on-disk `.index` paths to the fingerprint and file stamp recorded by
/// the indexer.
///
/// Used by [`crate::context::Context::load_dictionaries`] to skip re-hashing an
/// index file whose size and mtime are unchanged since it was indexed.
#[cfg_attr(feature = "tracing", tracing::instrument(skip(pool)))]
pub(crate) async fn index_meta_by_path(
    pool: &SqlitePool,
) -> HashMap<String, (Fp, FingerprintStamp)> {
    let rows = match sqlx::query!(
        r#"SELECT dict_path, fingerprint AS "fingerprint: Fp", index_mtime, index_size
           FROM dictionary_index_meta"#,
    )
    .fetch_all(pool)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "failed to load dictionary_index_meta for reload");
            return HashMap::new();
        }
    };
    rows.into_iter()
        .map(|row| {
            let stamp = FingerprintStamp {
                mtime: row.index_mtime.map(UnixTimestamp::from),
                size: FileSize::from(row.index_size.unwrap_or_default()),
            };
            (row.dict_path, (row.fingerprint, stamp))
        })
        .collect()
}

/// Resolves the `dict_id` for a given fingerprint from the database.
///
/// Returns `None` if the fingerprint is not found in `dictionary_index_meta`.
#[cfg_attr(feature = "tracing", tracing::instrument(skip(pool), fields(fingerprint = %fingerprint)))]
pub async fn resolve_dict_id(pool: &SqlitePool, fingerprint: &Fp) -> Option<i64> {
    let fp_str = fingerprint.to_string();

    sqlx::query_scalar!(
        "SELECT dict_id FROM dictionary_index_meta WHERE fingerprint = ?",
        fp_str
    )
    .fetch_optional(pool)
    .await
    .ok()
    .flatten()
}

/// Load dictionary using a database-backed index reader.
///
/// The content file is read from disk; index lookups are served from the
/// database. Returns an error if the dictionary has not yet been registered
/// in `dictionary_index_meta` — this happens when the indexing task has not
/// run yet for this file. The caller should skip the dictionary in that case
/// and retry after indexing completes.
#[cfg_attr(feature = "tracing", tracing::instrument(skip(pool), fields(fingerprint = %fingerprint)))]
pub async fn load_dictionary_from_db<P: AsRef<Path> + std::fmt::Debug>(
    content_path: P,
    pool: &SqlitePool,
    fingerprint: Fp,
) -> Result<Dictionary, errors::DictError> {
    let dict_id = match resolve_dict_id(pool, &fingerprint).await {
        Some(id) => id,
        None => {
            tracing::warn!(fingerprint = %fingerprint, "dictionary not yet indexed, skipping");
            return Err(errors::DictError::InvalidFileFormat(
                "dictionary not yet indexed".into(),
                None,
            ));
        }
    };
    let content = dictreader::load_dict(content_path)?;
    let index = Box::new(db_index::DbIndexReader::new(pool, Some(dict_id)));
    Ok(load_dictionary(content, index).await)
}

/// Load dictionary from given `DictReader` and `Index`.
///
/// A dictionary is made of an index and a dictionary (data). Both are required for look up. This
/// function allows abstraction from the underlying source by only requiring a
/// `DictReader` and an [`IndexReader`].
#[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
pub async fn load_dictionary(
    content: Box<dyn DictReader>,
    index: Box<dyn IndexReader>,
) -> Dictionary {
    let all_chars = !index.find("00-database-allchars", false).await.is_empty();
    let word = if all_chars {
        "00-database-case-sensitive"
    } else {
        "00databasecasesensitive"
    };
    let case_sensitive = !index.find(word, false).await.is_empty();
    Dictionary {
        content,
        index,
        metadata: Metadata {
            all_chars,
            case_sensitive,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    ) -> Result<Dictionary, errors::DictError> {
        let db = DictionaryDb::open(":memory:")
            .await
            .expect("in-memory dictionary database");

        let fp = Fp::from_u64(1);
        let fp_str = fp.to_string();

        sqlx::query!(
                r#"INSERT INTO dictionary_index_meta (fingerprint, dict_path, total_lines, indexed_lines, completed)
                   VALUES (?, ?, ?, 0, 0)"#,
                fp_str,
                content_path,
                0_i64,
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

        load_dictionary_from_db(content_path, db.pool(), fp).await
    }

    async fn assert_dict_word_exists(
        mut dict: Dictionary,
        headword: &str,
        definition: &str,
    ) -> Dictionary {
        let r = dict.lookup(headword, false).await;
        let search = r.unwrap_or_else(|e| panic!("lookup failed: {e:?}"));
        assert_eq!(search.len(), 1);
        assert!(search[0][1].contains(definition));

        dict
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
        let dict = r.unwrap_or_else(|e| panic!("dictionary should load from the index: {e:?}"));
        assert!(
            dict.metadata.all_chars,
            "the test data declares 00-database-allchars"
        );
        assert!(
            !dict.metadata.case_sensitive,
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
        let mut dict = r.unwrap_or_else(|e| panic!("dictionary should load from the index: {e:?}"));

        dict = assert_dict_word_exists(dict, "bar", "test for case-sensitivity").await;
        dict = assert_dict_word_exists(dict, "Bar", "test for case-sensitivity").await;
        assert_dict_word_exists(dict, "straße", "test for non-latin case-sensitivity").await;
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
        let mut dict = r.unwrap_or_else(|e| panic!("dictionary should load from the index: {e:?}"));

        let r = dict.lookup("ba", true).await;
        let search = r.unwrap_or_else(|e| panic!("lookup failed: {e:?}"));
        assert_eq!(search.len(), 1);
        assert_eq!(search[0][0], "bar");
        assert!(search[0][1].contains("test for case-sensitivity"));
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
        let mut dict = r.unwrap_or_else(|e| panic!("dictionary should load from the index: {e:?}"));

        dict = assert_dict_word_exists(dict, "Bar", "test for case-sensitivity").await;
        dict = assert_dict_word_exists(dict, "straße", "test for non-latin case-sensitivity").await;

        let bare_bar = dict
            .lookup("bar", false)
            .await
            .unwrap_or_else(|e| panic!("lookup failed: {e:?}"));
        assert!(
            bare_bar.is_empty(),
            "a case-sensitive dictionary must not match \"bar\" against \"Bar\""
        );

        let ascii_strasse = dict
            .lookup("strasse", false)
            .await
            .unwrap_or_else(|e| panic!("lookup failed: {e:?}"));
        assert!(
            ascii_strasse.is_empty(),
            "a case-sensitive dictionary must not fold \"ß\" to \"ss\""
        );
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
        let mut dict = r.unwrap_or_else(|e| panic!("dictionary should load from the index: {e:?}"));

        let r = dict.lookup("Ba", true).await;
        let search = r.unwrap_or_else(|e| panic!("lookup failed: {e:?}"));
        assert_eq!(search.len(), 1);
        assert_eq!(search[0][0], "Bar");
        assert!(search[0][1].contains("test for case-sensitivity"));
    }
}
