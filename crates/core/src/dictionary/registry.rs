//! Database access for dictionary sources, catalogues and installs.

use anyhow::Error;
use sqlx::SqlitePool;
use std::collections::HashMap;

use super::errors::DictionaryError;
use super::source::{CatalogueEntry, InstalledFile, Price, SourceId};
use crate::db::Database;
use crate::db::types::UnixTimestamp;

/// Database handle for dictionary source tables.
#[derive(Clone, Debug)]
pub(crate) struct Db {
    pool: SqlitePool,
}

/// One persisted source row.
#[derive(Debug, Clone)]
pub(crate) struct SourceRow {
    pub(crate) validator: Option<String>,
    pub(crate) checked_at: UnixTimestamp,
}

/// One persisted price row.
#[derive(Debug, Clone)]
pub(crate) struct PriceRow {
    pub(crate) kind: String,
    pub(crate) cents: i64,
    pub(crate) currency: String,
}

/// One installed dictionary row, joined with its known catalogue entry.
#[derive(Debug, Clone)]
pub(crate) struct InstalledRow {
    pub(crate) source: SourceId,
    pub(crate) key: String,
    pub(crate) version: String,
    pub(crate) etymologies: bool,
    /// Validator of the downloaded file.
    pub(crate) validator: Option<String>,
    /// Validator of a changed file offered by the last check.
    pub(crate) available_validator: Option<String>,
    pub(crate) catalogue_version: Option<String>,
    pub(crate) name: Option<String>,
    pub(crate) native_name: Option<String>,
    pub(crate) from_lang: Option<String>,
    pub(crate) to_lang: Option<String>,
}

impl Db {
    pub(crate) fn new(database: &Database) -> Self {
        Self {
            pool: database.pool().clone(),
        }
    }

    /// Replaces all catalogue rows of one source together with its validator
    /// and check time. A failure leaves the source's previous rows intact.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, entries), fields(source = %source, count = entries.len()))
    )]
    pub(crate) async fn replace_source_catalogue(
        &self,
        source: SourceId,
        validator: Option<&str>,
        checked_at: UnixTimestamp,
        entries: &[CatalogueEntry],
    ) -> Result<(), Error> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query!(
            "DELETE FROM dictionary_catalogue WHERE source = ?",
            source.as_str()
        )
        .execute(&mut *transaction)
        .await?;
        sqlx::query!(
            r#"INSERT INTO dictionary_source (source, validator, checked_at)
               VALUES (?, ?, ?)
               ON CONFLICT(source) DO UPDATE SET
                   validator = excluded.validator,
                   checked_at = excluded.checked_at"#,
            source.as_str(),
            validator,
            checked_at,
        )
        .execute(&mut *transaction)
        .await?;

        for entry in entries {
            let words = entry.words as i64;
            sqlx::query!(
                r#"INSERT INTO dictionary_catalogue
                       (source, key, from_lang, to_lang, name, native_name, words,
                        version, released)
                   VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)"#,
                source.as_str(),
                entry.key,
                entry.from_lang,
                entry.to_lang,
                entry.name,
                entry.native_name,
                words,
                entry.version,
                entry.released,
            )
            .execute(&mut *transaction)
            .await?;
        }

        transaction.commit().await?;
        Ok(())
    }

    /// Records a successful check that did not change the catalogue.
    pub(crate) async fn touch_source(
        &self,
        source: SourceId,
        validator: Option<&str>,
        checked_at: UnixTimestamp,
    ) -> Result<(), Error> {
        sqlx::query!(
            r#"INSERT INTO dictionary_source (source, validator, checked_at)
               VALUES (?, ?, ?)
               ON CONFLICT(source) DO UPDATE SET
                   validator = excluded.validator,
                   checked_at = excluded.checked_at"#,
            source.as_str(),
            validator,
            checked_at,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Returns the persisted validator and last successful check time.
    pub(crate) async fn source_row(&self, source: SourceId) -> Result<Option<SourceRow>, Error> {
        let row = sqlx::query!(
            r#"SELECT validator, checked_at AS "checked_at: UnixTimestamp"
               FROM dictionary_source WHERE source = ?"#,
            source.as_str(),
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|row| SourceRow {
            validator: row.validator,
            checked_at: row.checked_at,
        }))
    }

    /// Lists cached catalogue entries, optionally for one source only.
    pub(crate) async fn list_catalogue(
        &self,
        source: Option<SourceId>,
    ) -> Result<Vec<CatalogueEntry>, Error> {
        let records: Vec<CatalogueRecord> = match source {
            Some(source) => {
                sqlx::query_as!(
                    CatalogueRecord,
                    r#"SELECT source, key, from_lang, to_lang, name, native_name, words,
                              version, released
                       FROM dictionary_catalogue WHERE source = ? ORDER BY key"#,
                    source.as_str(),
                )
                .fetch_all(&self.pool)
                .await?
            }
            None => {
                sqlx::query_as!(
                    CatalogueRecord,
                    r#"SELECT source, key, from_lang, to_lang, name, native_name, words,
                              version, released
                       FROM dictionary_catalogue ORDER BY source, key"#,
                )
                .fetch_all(&self.pool)
                .await?
            }
        };
        Ok(records
            .into_iter()
            .filter_map(CatalogueRecord::into_entry)
            .collect())
    }

    /// Returns one catalogue entry, when the source knows it.
    pub(crate) async fn catalogue_entry(
        &self,
        source: SourceId,
        key: &str,
    ) -> Result<Option<CatalogueEntry>, DictionaryError> {
        let row = sqlx::query!(
            r#"SELECT from_lang, to_lang, name, native_name, words, version, released
               FROM dictionary_catalogue WHERE source = ? AND key = ?"#,
            source.as_str(),
            key,
        )
        .fetch_optional(&self.pool)
        .await?;

        Ok(row.map(|row| CatalogueEntry {
            source,
            key: key.to_owned(),
            from_lang: row.from_lang,
            to_lang: row.to_lang,
            name: row.name,
            native_name: row.native_name,
            words: row.words as u64,
            version: row.version,
            released: row.released,
        }))
    }

    /// Records or updates an installed dictionary.
    pub(crate) async fn record_install(
        &self,
        source: SourceId,
        key: &str,
        version: &str,
        etymologies: bool,
        validator: Option<&str>,
        installed_at: UnixTimestamp,
    ) -> Result<(), Error> {
        let etymologies = i64::from(etymologies);
        sqlx::query!(
            r#"INSERT INTO dictionary_installed
                   (source, key, version, etymologies, validator, available_validator, installed_at)
               VALUES (?, ?, ?, ?, ?, NULL, ?)
               ON CONFLICT(source, key) DO UPDATE SET
                   version = excluded.version,
                   etymologies = excluded.etymologies,
                   validator = excluded.validator,
                   available_validator = NULL,
                   installed_at = excluded.installed_at"#,
            source.as_str(),
            key,
            version,
            etymologies,
            validator,
            installed_at,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Sets or clears the validator of an update the source offered for one
    /// installation. It changes nothing when the dictionary was replaced since
    /// the check.
    pub(crate) async fn set_available_validator(
        &self,
        source: SourceId,
        checked: &InstalledFile,
        validator: Option<&str>,
    ) -> Result<(), Error> {
        let etymologies = i64::from(checked.etymologies);
        sqlx::query!(
            r#"UPDATE dictionary_installed SET available_validator = ?
               WHERE source = ? AND key = ? AND etymologies = ? AND validator IS ?"#,
            validator,
            source.as_str(),
            checked.key,
            etymologies,
            checked.validator.as_deref(),
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Removes an installed dictionary's registry row.
    pub(crate) async fn remove_installed(&self, source: SourceId, key: &str) -> Result<(), Error> {
        sqlx::query!(
            "DELETE FROM dictionary_installed WHERE source = ? AND key = ?",
            source.as_str(),
            key,
        )
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    /// Lists installed dictionaries joined with their known catalogue rows.
    pub(crate) async fn list_installed(
        &self,
        source: Option<SourceId>,
    ) -> Result<Vec<InstalledRow>, Error> {
        let records: Vec<InstalledRecord> = match source {
            Some(source) => {
                sqlx::query_as!(
                    InstalledRecord,
                    r#"SELECT i.source, i.key, i.version, i.etymologies,
                              i.validator AS "validator?", i.available_validator AS "available_validator?",
                              c.version AS "catalogue_version?",
                              c.name AS "name?", c.native_name AS "native_name?",
                              c.from_lang AS "from_lang?", c.to_lang AS "to_lang?"
                       FROM dictionary_installed i
                       LEFT JOIN dictionary_catalogue c
                         ON c.source = i.source AND c.key = i.key
                       WHERE i.source = ?
                       ORDER BY i.source, i.key"#,
                    source.as_str(),
                )
                .fetch_all(&self.pool)
                .await?
            }
            None => {
                sqlx::query_as!(
                    InstalledRecord,
                    r#"SELECT i.source, i.key, i.version, i.etymologies,
                              i.validator AS "validator?", i.available_validator AS "available_validator?",
                              c.version AS "catalogue_version?",
                              c.name AS "name?", c.native_name AS "native_name?",
                              c.from_lang AS "from_lang?", c.to_lang AS "to_lang?"
                       FROM dictionary_installed i
                       LEFT JOIN dictionary_catalogue c
                         ON c.source = i.source AND c.key = i.key
                       ORDER BY i.source, i.key"#,
                )
                .fetch_all(&self.pool)
                .await?
            }
        };
        Ok(records
            .into_iter()
            .filter_map(InstalledRecord::into_installed)
            .collect())
    }

    /// Returns the installed row for one source key.
    pub(crate) async fn installed_row(
        &self,
        source: SourceId,
        key: &str,
    ) -> Result<Option<InstalledRow>, DictionaryError> {
        let mut rows = self.list_installed(Some(source)).await?;
        let index = rows.iter().position(|row| row.key == key);
        Ok(index.map(|index| rows.remove(index)))
    }

    /// Replaces the stored prices in one transaction.
    pub(crate) async fn replace_prices(
        &self,
        prices: &HashMap<String, Price>,
    ) -> Result<(), Error> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query!("DELETE FROM reader_dict_price")
            .execute(&mut *transaction)
            .await?;
        for (kind, price) in prices {
            let cents = i64::from(price.cents);
            sqlx::query!(
                "INSERT INTO reader_dict_price (type, cents, currency) VALUES (?, ?, ?)",
                kind.as_str(),
                cents,
                price.currency.as_str(),
            )
            .execute(&mut *transaction)
            .await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    /// Lists every stored price row.
    pub(crate) async fn list_prices(&self) -> Result<Vec<PriceRow>, Error> {
        let rows = sqlx::query!(r#"SELECT type AS kind, cents, currency FROM reader_dict_price"#)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| PriceRow {
                kind: row.kind,
                cents: row.cents,
                currency: row.currency,
            })
            .collect())
    }

    /// Keys recorded as installed for one source, in stable order.
    pub(crate) async fn registered_keys(&self, source: SourceId) -> Result<Vec<String>, Error> {
        Ok(sqlx::query!(
            "SELECT key FROM dictionary_installed WHERE source = ? ORDER BY key",
            source.as_str(),
        )
        .fetch_all(&self.pool)
        .await?
        .into_iter()
        .map(|row| row.key)
        .collect())
    }
}

#[derive(Debug)]
struct CatalogueRecord {
    source: String,
    key: String,
    from_lang: String,
    to_lang: String,
    name: Option<String>,
    native_name: Option<String>,
    words: i64,
    version: String,
    released: Option<i64>,
}

impl CatalogueRecord {
    fn into_entry(self) -> Option<CatalogueEntry> {
        let source = match self.source.parse() {
            Ok(source) => source,
            Err(error) => {
                tracing::warn!(error = %error, source = %self.source, "skipping unknown source row");
                return None;
            }
        };
        Some(CatalogueEntry {
            source,
            key: self.key,
            from_lang: self.from_lang,
            to_lang: self.to_lang,
            name: self.name,
            native_name: self.native_name,
            words: self.words as u64,
            version: self.version,
            released: self.released,
        })
    }
}

#[derive(Debug)]
struct InstalledRecord {
    source: String,
    key: String,
    version: String,
    etymologies: i64,
    validator: Option<String>,
    available_validator: Option<String>,
    catalogue_version: Option<String>,
    name: Option<String>,
    native_name: Option<String>,
    from_lang: Option<String>,
    to_lang: Option<String>,
}

impl InstalledRecord {
    fn into_installed(self) -> Option<InstalledRow> {
        let source = match self.source.parse() {
            Ok(source) => source,
            Err(error) => {
                tracing::warn!(error = %error, source = %self.source, "skipping unknown source row");
                return None;
            }
        };
        Some(InstalledRow {
            source,
            key: self.key,
            version: self.version,
            etymologies: self.etymologies != 0,
            validator: self.validator,
            available_validator: self.available_validator,
            catalogue_version: self.catalogue_version,
            name: self.name,
            native_name: self.native_name,
            from_lang: self.from_lang,
            to_lang: self.to_lang,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn test_db() -> (Database, Db) {
        let mut database = Database::new(":memory:").await.expect("in-memory database");
        database.init_for_test(0).await.expect("migrations");
        let db = Db::new(&database);
        (database, db)
    }

    fn entry(source: SourceId, key: &str, version: &str) -> CatalogueEntry {
        CatalogueEntry {
            source,
            key: key.to_owned(),
            from_lang: key.to_owned(),
            to_lang: key.to_owned(),
            name: Some(key.to_owned()),
            native_name: None,
            words: 100,
            version: version.to_owned(),
            released: Some(0),
        }
    }

    #[tokio::test]
    async fn replacing_a_catalogue_saves_validator_and_entries_together() {
        let (_database, db) = test_db().await;
        let now = UnixTimestamp::from(1_700_000_000);

        db.replace_source_catalogue(
            SourceId::ReaderDictMonolingual,
            Some("\"v1\""),
            now,
            &[
                entry(SourceId::ReaderDictMonolingual, "fr", "0.8.3"),
                entry(SourceId::ReaderDictMonolingual, "de", "1.0"),
            ],
        )
        .await
        .expect("replace");

        let source = db
            .source_row(SourceId::ReaderDictMonolingual)
            .await
            .expect("source row")
            .expect("row exists");
        assert_eq!(source.validator.as_deref(), Some("\"v1\""));
        assert_eq!(source.checked_at, now);
        assert_eq!(
            db.list_catalogue(Some(SourceId::ReaderDictMonolingual))
                .await
                .unwrap()
                .len(),
            2
        );

        db.replace_source_catalogue(
            SourceId::ReaderDictMonolingual,
            None,
            now,
            &[entry(SourceId::ReaderDictMonolingual, "fr", "0.8.4")],
        )
        .await
        .expect("second replace");
        let entries = db
            .list_catalogue(Some(SourceId::ReaderDictMonolingual))
            .await
            .unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].version, "0.8.4");
    }

    #[tokio::test]
    async fn update_version_is_the_catalogue_version_when_it_differs() {
        let (_database, db) = test_db().await;
        let now = UnixTimestamp::from(1_700_000_000);
        db.replace_source_catalogue(
            SourceId::ReaderDictMonolingual,
            None,
            now,
            &[entry(SourceId::ReaderDictMonolingual, "fr", "2026-04-01")],
        )
        .await
        .expect("catalogue");
        db.record_install(
            SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            true,
            None,
            now,
        )
        .await
        .expect("install");

        let installed = db
            .installed_row(SourceId::ReaderDictMonolingual, "fr")
            .await
            .expect("query")
            .expect("row");
        assert!(installed.etymologies);
        assert_eq!(installed.version, "2026-01-01");
        assert_eq!(installed.catalogue_version.as_deref(), Some("2026-04-01"));
    }

    #[tokio::test]
    async fn available_validator_is_dropped_after_reinstall_with_other_etymologies() {
        let (_database, db) = test_db().await;
        let now = UnixTimestamp::from(1_700_000_000);
        db.record_install(
            SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            false,
            Some("A"),
            now,
        )
        .await
        .expect("install");
        db.record_install(
            SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            true,
            Some("B"),
            now,
        )
        .await
        .expect("reinstall");
        let checked = InstalledFile {
            key: "fr".to_owned(),
            etymologies: false,
            validator: Some("A".to_owned()),
        };
        db.set_available_validator(SourceId::ReaderDictMonolingual, &checked, Some("C"))
            .await
            .expect("set available validator");
        let installed = db.list_installed(None).await.expect("list");
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].available_validator, None);
    }

    #[tokio::test]
    async fn available_validator_is_dropped_after_update() {
        let (_database, db) = test_db().await;
        let now = UnixTimestamp::from(1_700_000_000);
        db.record_install(
            SourceId::ReaderDictMonolingual,
            "fr",
            "2026-01-01",
            false,
            Some("A"),
            now,
        )
        .await
        .expect("install");
        db.record_install(
            SourceId::ReaderDictMonolingual,
            "fr",
            "2026-02-01",
            false,
            Some("B"),
            now,
        )
        .await
        .expect("update");
        let checked = InstalledFile {
            key: "fr".to_owned(),
            etymologies: false,
            validator: Some("A".to_owned()),
        };
        db.set_available_validator(SourceId::ReaderDictMonolingual, &checked, Some("C"))
            .await
            .expect("set available validator");
        let installed = db.list_installed(None).await.expect("list");
        assert_eq!(installed.len(), 1);
        assert_eq!(installed[0].available_validator, None);
    }

    #[tokio::test]
    async fn available_validator_is_stored_for_the_unchanged_installation() {
        for validator in [Some("A"), None] {
            let (_database, db) = test_db().await;
            let now = UnixTimestamp::from(1_700_000_000);
            db.record_install(
                SourceId::ReaderDictMonolingual,
                "fr",
                "2026-01-01",
                false,
                validator,
                now,
            )
            .await
            .expect("install");
            let checked = InstalledFile {
                key: "fr".to_owned(),
                etymologies: false,
                validator: validator.map(str::to_owned),
            };
            db.set_available_validator(SourceId::ReaderDictMonolingual, &checked, Some("C"))
                .await
                .expect("set available validator");
            let installed = db.list_installed(None).await.expect("list");
            assert_eq!(installed.len(), 1);
            assert_eq!(installed[0].available_validator.as_deref(), Some("C"));
        }
    }

    #[tokio::test]
    async fn migration_copies_installs_with_date_versions_and_drops_old_tables() {
        let database = Database::new(":memory:").await.expect("in-memory database");
        sqlx::raw_sql(
            r#"CREATE TABLE reader_dict_monolingual_installed (
                   lang TEXT PRIMARY KEY NOT NULL,
                   installed_at INTEGER NOT NULL,
                   installed_version INTEGER NOT NULL
               ) STRICT;
               CREATE TABLE reader_dict_monolingual_metadata (
                   lang TEXT PRIMARY KEY NOT NULL,
                   formats TEXT NOT NULL,
                   updated INTEGER NOT NULL,
                   words INTEGER NOT NULL,
                   cached_at INTEGER NOT NULL,
                   name TEXT,
                   name_loc TEXT
               ) STRICT;"#,
        )
        .execute(database.pool())
        .await
        .expect("old schema");
        sqlx::query(
            "INSERT INTO reader_dict_monolingual_installed (lang, installed_at, installed_version) VALUES (?, ?, ?), (?, ?, ?), (?, ?, ?)",
        )
        .bind("en")
        .bind(1_700_000_000_i64)
        .bind(1_700_000_000_i64)
        .bind("fr")
        .bind(1_600_000_000_i64)
        .bind(1_600_000_000_i64)
        .bind("zz")
        .bind(1_500_000_000_i64)
        .bind(0_i64)
        .execute(database.pool())
        .await
        .expect("old rows");

        sqlx::raw_sql(include_str!("../../migrations/020_dictionary_sources.sql"))
            .execute(database.pool())
            .await
            .expect("migration");

        let rows: Vec<(String, String, i64, i64)> = sqlx::query_as(
            "SELECT key, version, etymologies, installed_at FROM dictionary_installed ORDER BY key",
        )
        .fetch_all(database.pool())
        .await
        .expect("copied rows");
        assert_eq!(rows.len(), 3);
        assert_eq!(
            rows[0],
            ("en".to_owned(), "2023-11-14".to_owned(), 0, 1_700_000_000)
        );
        assert_eq!(
            rows[1],
            ("fr".to_owned(), "2020-09-13".to_owned(), 0, 1_600_000_000)
        );
        assert_eq!(
            rows[2],
            ("zz".to_owned(), "1970-01-01".to_owned(), 0, 1_500_000_000)
        );

        let old: Option<String> = sqlx::query_scalar(
            "SELECT name FROM sqlite_master WHERE type = 'table' AND name = 'reader_dict_monolingual_installed'",
        )
        .fetch_optional(database.pool())
        .await
        .expect("sqlite_master");
        assert_eq!(old, None);
    }
}
