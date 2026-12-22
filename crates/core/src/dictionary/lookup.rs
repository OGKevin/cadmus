//! Looking words up in the loaded dictionaries.

use std::collections::HashSet;

use super::LookupEntry;
use super::db_index::Suggestion;
use super::id::DictionaryId;
use super::loaded::{LoadedDictionaries, LoadedDictionary};

/// Longest word that can be looked up from outside the e-reader, in bytes.
/// Longer words are not suggested either.
pub(crate) const MAX_WORD_BYTES: usize = 256;

/// Most similar spellings returned when nothing matched.
pub(crate) const MAX_SIMILAR_WORDS: usize = 16;

/// Most words returned by a suggestion query.
pub(crate) const MAX_SUGGESTIONS: usize = 8;

/// Why a dictionary could not give complete results.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LookupProblem {
    /// The word index is incomplete; entries found so far are returned.
    Indexing,
    /// The dictionary's files cannot be read.
    Unreadable,
}

/// Lookup results for one dictionary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DictionaryAnswer {
    pub(crate) dictionary: DictionaryId,
    pub(crate) entries: Vec<LookupEntry>,
    /// Whether there was a match, also when its entries were left out.
    pub(crate) matched: bool,
    /// Whether entries were left out because of a limit.
    pub(crate) truncated: bool,
    pub(crate) problem: Option<LookupProblem>,
}

/// Which entries count as a match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spelling {
    /// The word itself, as typed or in lower case.
    Exact,
    /// Also words that differ by one letter.
    Similar,
}

/// How much one lookup returns. Entries over a limit are left out.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    pub(crate) entries_per_dictionary: usize,
    /// Headword and body bytes of all dictionaries together.
    pub(crate) bytes: usize,
}

impl Limits {
    pub(crate) const NONE: Self = Self {
        entries_per_dictionary: usize::MAX,
        bytes: usize::MAX,
    };
}

impl LoadedDictionaries {
    /// Looks `word` up in the dictionaries `ids`, in that order.
    ///
    /// This is the one lookup for the e-reader and for Companion. A problem in
    /// one dictionary is reported on its answer and never fails the call or
    /// hides another dictionary's entries. The e-reader passes the dictionaries
    /// matching the book's language or the chosen one with `Limits::NONE`;
    /// Companion passes the requested dictionary or all loaded IDs, also those
    /// still waiting for indexing, and limits the answer.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, ids, limits), fields(word = %word)))]
    pub(crate) async fn look_up(
        &self,
        word: &str,
        ids: &[DictionaryId],
        spelling: Spelling,
        limits: Limits,
    ) -> Vec<DictionaryAnswer> {
        let mut answers = Vec::with_capacity(ids.len());
        let mut bytes_left = limits.bytes;
        for id in ids {
            let answer = self
                .look_up_in(
                    id,
                    word,
                    spelling,
                    Limits {
                        bytes: bytes_left,
                        ..limits
                    },
                )
                .await;
            for entry in &answer.entries {
                bytes_left = bytes_left.saturating_sub(entry.headword.len() + entry.body.len());
            }
            answers.push(answer);
        }
        answers
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(name = "dictionary_lookup", skip_all, fields(dictionary = %id))
    )]
    async fn look_up_in(
        &self,
        id: &DictionaryId,
        word: &str,
        spelling: Spelling,
        limits: Limits,
    ) -> DictionaryAnswer {
        let mut answer = DictionaryAnswer {
            dictionary: id.clone(),
            entries: Vec::new(),
            matched: false,
            truncated: false,
            problem: self.unavailable.get(id).copied(),
        };
        let Some(LoadedDictionary { dictionary, .. }) = self.by_id.get(id) else {
            return answer;
        };
        let mut found = match spelling {
            Spelling::Exact => dictionary.find(word).await,
            Spelling::Similar => dictionary.find_similar(word).await,
        };
        answer.matched = !found.is_empty();
        let total = found.len();
        found.truncate(limits.entries_per_dictionary);
        match dictionary.read(found, limits.bytes).await {
            Ok(entries) => {
                answer.truncated = entries.len() < total;
                answer.entries = entries;
                answer.problem = (!dictionary.is_indexed()).then_some(LookupProblem::Indexing);
            }
            Err(error) => {
                tracing::warn!(
                    dictionary = %id,
                    error = %error,
                    "failed to read dictionary entries"
                );
                answer.problem = Some(LookupProblem::Unreadable);
            }
        }
        answer
    }

    /// Returns words that start with `prefix`, from the dictionaries `ids`
    /// together, without duplicates.
    ///
    /// Merges the per-dictionary results, removes duplicates by spelling, and
    /// keeps at most [`MAX_SUGGESTIONS`] words. Words longer than
    /// [`MAX_WORD_BYTES`] are skipped.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, ids), fields(prefix = %prefix)))]
    pub(crate) async fn suggest(&self, prefix: &str, ids: &[DictionaryId]) -> Vec<String> {
        let mut candidates: Vec<Suggestion> = Vec::new();
        for entry in ids.iter().filter_map(|id| self.by_id.get(id)) {
            candidates.extend(entry.dictionary.suggest(prefix, MAX_SUGGESTIONS).await);
        }
        candidates.sort_by(|left, right| {
            left.word
                .cmp(&right.word)
                .then_with(|| left.spelling.cmp(&right.spelling))
        });
        let mut seen = HashSet::new();
        candidates
            .into_iter()
            .map(|candidate| candidate.spelling)
            .filter(|spelling| spelling.len() <= MAX_WORD_BYTES && seen.insert(spelling.clone()))
            .take(MAX_SUGGESTIONS)
            .collect()
    }

    /// Returns words spelled like `word`, from the dictionaries `ids` together,
    /// shortest first.
    ///
    /// Words longer than [`MAX_WORD_BYTES`] are skipped, because they cannot be
    /// looked up from outside the e-reader.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, ids), fields(word = %word)))]
    pub(crate) async fn similar_words(&self, word: &str, ids: &[DictionaryId]) -> Vec<String> {
        let mut found = Vec::new();
        for entry in ids.iter().filter_map(|id| self.by_id.get(id)) {
            for entry in entry.dictionary.find_similar(word).await {
                let spelling = entry.original.unwrap_or(entry.headword);
                if spelling.len() > MAX_WORD_BYTES {
                    continue;
                }
                if !found.contains(&spelling) {
                    found.push(spelling);
                }
            }
        }
        found.sort_by(|left, right| {
            left.chars()
                .count()
                .cmp(&right.chars().count())
                .then_with(|| left.cmp(right))
        });
        found.truncate(MAX_SIMILAR_WORDS);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::dictionary::DictionaryDb;
    use crate::dictionary::SourceId;
    use crate::dictionary::test_support::record_index_file;
    use crate::dictionary::{
        DictionaryService, SharedDictionaries, apply_transform, load_dictionaries,
    };
    use crate::helpers::Fingerprint as _;
    use sqlx::{Row as _, SqlitePool};
    use std::path::Path;

    struct Fixture {
        dictionaries: SharedDictionaries,
        service: DictionaryService,
        pool: SqlitePool,
        dir: tempfile::TempDir,
        _database: Database,
        _dictionary_db: DictionaryDb,
    }

    async fn fixture() -> Fixture {
        crate::crypto::init_crypto_provider();
        let dir = tempfile::TempDir::new().expect("temp dir");
        let mut database = Database::new(":memory:").await.expect("database");
        database.init_for_test(0).await.expect("library migrations");
        let dictionary_db = DictionaryDb::open(":memory:")
            .await
            .expect("dictionary database");
        let service = DictionaryService::new(&database, dir.path()).expect("dictionary service");
        Fixture {
            dictionaries: SharedDictionaries::default(),
            service,
            pool: dictionary_db.pool().clone(),
            dir,
            _database: database,
            _dictionary_db: dictionary_db,
        }
    }

    struct Answer {
        dictionaries: Vec<DictionaryAnswer>,
        similar: Vec<String>,
    }

    impl Fixture {
        /// Loads the dictionaries again, as the main loop does.
        async fn reload(&self) {
            let loaded = load_dictionaries(self.dir.path(), &self.pool).await;
            self.dictionaries.replace(loaded);
        }

        async fn lookup(&self, word: &str) -> Answer {
            let loaded = self.dictionaries.current();
            let ids = loaded.ids();
            let dictionaries = loaded
                .look_up(word, &ids, Spelling::Exact, Limits::NONE)
                .await;
            let similar = if dictionaries.iter().any(|answer| answer.matched) {
                Vec::new()
            } else {
                loaded.similar_words(word, &ids).await
            };
            Answer {
                dictionaries,
                similar,
            }
        }

        async fn suggest(&self, prefix: &str) -> Vec<String> {
            let loaded = self.dictionaries.current();
            loaded.suggest(prefix, &loaded.ids()).await
        }
    }

    async fn insert_metadata(fixture: &Fixture, dict_id: i64, word: &str) {
        sqlx::query!(
            "INSERT INTO dictionary_index_entry (dict_id, word, offset, size, original) VALUES (?, ?, 0, 0, NULL)",
            dict_id,
            word,
        )
        .execute(&fixture.pool)
        .await
        .expect("insert dictionary metadata entry");
    }

    async fn seed_files(
        fixture: &Fixture,
        index_path: &Path,
        content_path: &Path,
        entries: &[(&str, Option<&str>, &str)],
        completed: bool,
        all_chars: bool,
        case_sensitive: bool,
    ) {
        let mut content = Vec::new();
        let mut rows = Vec::new();
        for (word, original, body) in entries {
            let offset = content.len() as u64;
            content.extend_from_slice(body.as_bytes());
            rows.push((*word, *original, offset, body.len() as u64));
        }
        std::fs::write(content_path, &content).expect("write dictionary content");
        let mut index_text = format!(
            "{}\n{completed}\n{all_chars}\n{case_sensitive}\n",
            content_path.display()
        );
        for (word, original, body) in entries {
            index_text.push_str(word);
            index_text.push('\t');
            index_text.push_str(original.unwrap_or(""));
            index_text.push('\t');
            index_text.push_str(body);
            index_text.push('\n');
        }
        std::fs::write(index_path, index_text.as_bytes()).expect("write dictionary index");
        let fingerprint = index_path.fingerprint().await.expect("fingerprint index");
        let dict_id = sqlx::query_scalar!(
            r#"INSERT INTO dictionary_index_meta
                   (fingerprint, total_lines, indexed_lines, completed)
               VALUES (?, ?, ?, ?)
               RETURNING dict_id"#,
            fingerprint.to_string(),
            1_i64,
            1_i64,
            i64::from(completed),
        )
        .fetch_one(&fixture.pool)
        .await
        .expect("insert dictionary meta");
        for (word, original, offset, size) in rows {
            let normalized = apply_transform(word, !all_chars, !case_sensitive);
            let stored_original = original
                .map(str::to_owned)
                .or_else(|| (normalized != word).then(|| word.to_owned()));
            sqlx::query!(
                "INSERT INTO dictionary_index_entry (dict_id, word, offset, size, original) VALUES (?, ?, ?, ?, ?)",
                dict_id,
                normalized,
                offset as i64,
                size as i64,
                stored_original,
            )
            .execute(&fixture.pool)
            .await
            .expect("insert dictionary entry");
        }
        if all_chars {
            insert_metadata(fixture, dict_id, "00-database-allchars").await;
        }
        if case_sensitive {
            let word = if all_chars {
                "00-database-case-sensitive"
            } else {
                "00databasecasesensitive"
            };
            insert_metadata(fixture, dict_id, word).await;
        }
        record_index_file(&fixture.pool, index_path, Some(dict_id)).await;
        fixture.reload().await;
    }

    async fn seed_source(
        fixture: &Fixture,
        key: &str,
        entries: &[(&str, Option<&str>, &str)],
        completed: bool,
        all_chars: bool,
        case_sensitive: bool,
    ) -> DictionaryId {
        let dir = fixture
            .service
            .seed_installed_for_test(SourceId::ReaderDictMonolingual, key, "1", false)
            .await
            .expect("seed installed dictionary");
        seed_files(
            fixture,
            &dir.join("seed.index"),
            &dir.join("seed.dict"),
            entries,
            completed,
            all_chars,
            case_sensitive,
        )
        .await;
        DictionaryId::Source {
            source: SourceId::ReaderDictMonolingual,
            key: key.to_owned(),
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn capital_letter_finds_lower_case_entry() {
        let fixture = fixture().await;
        let id = seed_source(
            &fixture,
            "one",
            &[("flowing", None, "to move like water")],
            true,
            false,
            false,
        )
        .await;
        let answer = fixture.lookup("Flowing").await;
        assert_eq!(answer.dictionaries.len(), 1);
        let matches = &answer.dictionaries[0];
        assert_eq!(matches.dictionary, id);
        assert_eq!(matches.entries.len(), 1);
        assert_eq!(matches.entries[0].headword, "flowing");
        assert_eq!(matches.entries[0].body, "to move like water");
        assert_eq!(matches.problem, None);
        assert!(answer.similar.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn lower_case_fallback_matches_case_sensitive_entry() {
        let fixture = fixture().await;
        seed_source(
            &fixture,
            "one",
            &[("flowing", None, "to move like water")],
            true,
            false,
            true,
        )
        .await;
        let answer = fixture.lookup("Flowing").await;
        assert_eq!(answer.dictionaries[0].entries.len(), 1);
        assert_eq!(answer.dictionaries[0].entries[0].body, "to move like water");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn inflected_words_offer_similar_spellings_only_when_nothing_matched() {
        let fixture = fixture().await;
        seed_source(
            &fixture,
            "one",
            &[
                ("run", None, "move fast"),
                ("running", None, "moving"),
                ("apple", None, "fruit"),
            ],
            true,
            false,
            false,
        )
        .await;
        let runs = fixture.lookup("runs").await;
        assert!(runs.dictionaries[0].entries.is_empty());
        assert_eq!(runs.similar, vec!["run".to_owned()]);
        let runing = fixture.lookup("runing").await;
        assert_eq!(runing.similar, vec!["running".to_owned()]);
        let nothing = fixture.lookup("zzzz").await;
        assert!(nothing.similar.is_empty());
        let matched = fixture.lookup("run").await;
        assert_eq!(matched.dictionaries[0].entries.len(), 1);
        assert!(matched.similar.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn suggest_returns_eight_distinct_words_closest_first() {
        let fixture = fixture().await;
        seed_source(
            &fixture,
            "one",
            &[
                ("run", Some("Run"), "one"),
                ("runa", None, "two"),
                ("runb", None, "three"),
                ("runc", None, "four"),
                ("rund", None, "five"),
                ("rune", None, "six"),
                ("runf", None, "seven"),
                ("rung", None, "eight"),
                ("runh", None, "nine"),
                ("runi", None, "ten"),
            ],
            true,
            false,
            false,
        )
        .await;
        let words = fixture.suggest("run").await;
        assert_eq!(words.len(), MAX_SUGGESTIONS);
        let mut unique = words.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), MAX_SUGGESTIONS);
        assert_eq!(words[0], "Run");
        assert!(
            words
                .iter()
                .all(|word| word.to_lowercase().starts_with("ru"))
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn suggest_treats_wildcards_literally() {
        let fixture = fixture().await;
        seed_source(
            &fixture,
            "one",
            &[
                ("a%b", None, "percent"),
                ("a_b", None, "underscore"),
                ("axb", None, "letter"),
            ],
            true,
            true,
            false,
        )
        .await;
        let percent = fixture.suggest("a%").await;
        assert_eq!(percent, vec!["a%b".to_owned()]);
        let underscore = fixture.suggest("a_").await;
        assert_eq!(underscore, vec!["a_b".to_owned()]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn metadata_words_are_excluded_from_lookups_similar_and_suggestions() {
        let fixture = fixture().await;
        seed_source(
            &fixture,
            "one",
            &[
                ("00-database-short", None, "metadata"),
                ("00databaseinfo", None, "metadata"),
                ("flowing", None, "to move like water"),
            ],
            true,
            true,
            false,
        )
        .await;
        for word in [
            "00-database-short",
            "00databaseinfo",
            "00-database-allchars",
        ] {
            let answer = fixture.lookup(word).await;
            assert!(answer.dictionaries[0].entries.is_empty(), "{word}");
            assert!(answer.similar.is_empty(), "{word}");
        }
        let typo = fixture.lookup("00-database-shor").await;
        assert!(typo.similar.is_empty());
        let suggestions = fixture.suggest("00").await;
        assert!(suggestions.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn updated_dictionary_uses_new_handle_and_deleted_one_disappears() {
        let fixture = fixture().await;
        let one = seed_source(
            &fixture,
            "one",
            &[("word", None, "old body")],
            true,
            false,
            false,
        )
        .await;
        let two = seed_source(
            &fixture,
            "two",
            &[("word", None, "second body")],
            true,
            false,
            false,
        )
        .await;
        let first = fixture.lookup("word").await;
        assert_eq!(first.dictionaries.len(), 2);

        seed_source(
            &fixture,
            "one",
            &[("word", None, "a much longer updated body")],
            true,
            false,
            false,
        )
        .await;
        fixture
            .service
            .delete(&two)
            .await
            .expect("delete second dictionary");
        fixture.reload().await;

        let second = fixture.lookup("word").await;
        assert_eq!(second.dictionaries.len(), 1);
        assert_eq!(second.dictionaries[0].dictionary, one);
        assert_eq!(
            second.dictionaries[0].entries[0].body,
            "a much longer updated body"
        );
        assert!(
            fixture
                .dictionaries
                .current()
                .find_id(&two.to_string())
                .is_none()
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn unreadable_dictionary_reports_problem_beside_working_dictionary() {
        let fixture = fixture().await;
        seed_source(
            &fixture,
            "good",
            &[("word", None, "ok")],
            true,
            false,
            false,
        )
        .await;
        seed_source(
            &fixture,
            "bad",
            &[("word", None, "bad")],
            true,
            false,
            false,
        )
        .await;
        let bad_content = fixture
            .dir
            .path()
            .join("reader-dict")
            .join("bad")
            .join("seed.dict");
        std::fs::write(&bad_content, [0xff, 0xfe, 0xfd]).expect("write invalid content");

        let answer = fixture.lookup("word").await;
        assert_eq!(answer.dictionaries.len(), 2);
        let good = answer
            .dictionaries
            .iter()
            .find(|item| item.dictionary.to_string().ends_with(":good"))
            .expect("good dictionary");
        assert_eq!(good.entries[0].body, "ok");
        assert_eq!(good.problem, None);
        let bad = answer
            .dictionaries
            .iter()
            .find(|item| item.dictionary.to_string().ends_with(":bad"))
            .expect("bad dictionary");
        assert!(bad.entries.is_empty());
        assert_eq!(bad.problem, Some(LookupProblem::Unreadable));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn dictionaries_that_are_not_loaded_report_why() {
        let fixture = fixture().await;
        let broken = seed_source(
            &fixture,
            "broken",
            &[("word", None, "body")],
            true,
            false,
            false,
        )
        .await;
        let content = fixture.dir.path().join("reader-dict/broken/seed.dict.dz");
        std::fs::write(content, b"not a dictzip file").expect("write damaged content");
        fixture.reload().await;
        let waiting = fixture
            .service
            .seed_installed_for_test(SourceId::ReaderDictMonolingual, "waiting", "1", false)
            .await
            .expect("install without indexing");
        record_index_file(&fixture.pool, &waiting.join("seed.index"), None).await;
        fixture.reload().await;

        let answer = fixture.lookup("word").await;

        assert_eq!(answer.dictionaries.len(), 2);
        for item in answer.dictionaries {
            let expected = if item.dictionary == broken {
                LookupProblem::Unreadable
            } else {
                LookupProblem::Indexing
            };
            assert_eq!(item.problem, Some(expected), "{}", item.dictionary);
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn partly_indexed_dictionary_reports_entries_and_indexing_problem() {
        let fixture = fixture().await;
        seed_source(
            &fixture,
            "part",
            &[("flowing", None, "partial body")],
            false,
            false,
            false,
        )
        .await;
        let answer = fixture.lookup("flowing").await;
        assert_eq!(answer.dictionaries.len(), 1);
        assert_eq!(answer.dictionaries[0].entries.len(), 1);
        assert_eq!(answer.dictionaries[0].entries[0].body, "partial body");
        assert_eq!(
            answer.dictionaries[0].problem,
            Some(LookupProblem::Indexing)
        );
        let missing = fixture.lookup("absent").await;
        assert!(missing.dictionaries[0].entries.is_empty());
        assert_eq!(
            missing.dictionaries[0].problem,
            Some(LookupProblem::Indexing)
        );
    }

    /// Uses an untyped query because the offline cache cannot describe an
    /// `EXPLAIN QUERY PLAN` result.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn suggestion_query_uses_an_index_range() {
        let fixture = fixture().await;
        let rows = sqlx::query(
            r#"EXPLAIN QUERY PLAN
               SELECT word AS "word!: String",
                      MAX(COALESCE(original, word)) AS "spelling!: String"
               FROM dictionary_index_entry
               WHERE dict_id = ? AND word >= ? AND word < ?
                 AND word NOT LIKE '00-database-%'
                 AND word NOT LIKE '00database%'
               GROUP BY word
               ORDER BY word
               LIMIT ?"#,
        )
        .bind(1_i64)
        .bind("run")
        .bind("ruo")
        .bind(MAX_SUGGESTIONS as i64)
        .fetch_all(&fixture.pool)
        .await
        .expect("explain query plan");
        let plan: Vec<String> = rows.iter().map(|row| row.get("detail")).collect();
        assert_eq!(
            plan,
            ["SEARCH dictionary_index_entry USING PRIMARY KEY (dict_id=? AND word>? AND word<?)"],
            "a range of the primary key, without sorting"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn incomplete_index_detects_metadata_again_until_completed() {
        let fixture = fixture().await;
        seed_source(
            &fixture,
            "one",
            &[("placeholder", None, "xhyphen body")],
            false,
            false,
            false,
        )
        .await;
        let before = fixture.lookup("placeholder").await;
        assert_eq!(before.dictionaries[0].entries.len(), 1);

        let dict_id: i64 = sqlx::query_scalar!(
            r#"SELECT dict_id AS "dict_id!: i64" FROM dictionary_index_meta LIMIT 1"#
        )
        .fetch_one(&fixture.pool)
        .await
        .expect("dictionary id");
        insert_metadata(&fixture, dict_id, "00-database-allchars").await;
        sqlx::query!(
            "INSERT INTO dictionary_index_entry (dict_id, word, offset, size, original) VALUES (?, ?, ?, ?, NULL)",
            dict_id,
            "foo-bar",
            1_i64,
            11_i64,
        )
        .execute(&fixture.pool)
        .await
        .expect("insert all chars entry");
        sqlx::query!(
            "UPDATE dictionary_index_meta SET completed = 1 WHERE dict_id = ?",
            dict_id,
        )
        .execute(&fixture.pool)
        .await
        .expect("complete index");
        fixture.reload().await;

        let after = fixture.lookup("foo-bar").await;
        assert_eq!(after.dictionaries[0].entries.len(), 1);
        assert_eq!(after.dictionaries[0].entries[0].headword, "foo-bar");
        assert_eq!(after.dictionaries[0].entries[0].body, "hyphen body");
        assert_eq!(after.dictionaries[0].problem, None);
        let again = fixture.lookup("foo-bar").await;
        assert_eq!(again.dictionaries[0].entries.len(), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn identical_index_files_keep_separate_content_handles() {
        let fixture = fixture().await;
        let source = seed_source(
            &fixture,
            "one",
            &[("word", None, "shared body")],
            true,
            false,
            false,
        )
        .await;
        let source_dir = fixture.dir.path().join("reader-dict").join("one");
        let manual_dir = fixture.dir.path().join("custom");
        std::fs::create_dir_all(&manual_dir).expect("manual directory");
        std::fs::copy(source_dir.join("seed.index"), manual_dir.join("one.index"))
            .expect("copy index");
        std::fs::copy(source_dir.join("seed.dict"), manual_dir.join("one.dict"))
            .expect("copy content");
        let dict_id: i64 = sqlx::query_scalar!(
            r#"SELECT dict_id AS "dict_id!: i64" FROM dictionary_index_meta LIMIT 1"#
        )
        .fetch_one(&fixture.pool)
        .await
        .expect("dictionary id");
        record_index_file(&fixture.pool, &manual_dir.join("one.index"), Some(dict_id)).await;
        fixture.reload().await;
        let first = fixture.lookup("absent").await;
        assert_eq!(first.dictionaries.len(), 2);

        fixture
            .service
            .delete(&source)
            .await
            .expect("delete source");
        fixture.reload().await;
        let manual = DictionaryId::Manual {
            path: "custom/one".to_owned(),
        };
        let second = fixture.lookup("word").await;
        assert_eq!(second.dictionaries.len(), 1);
        assert_eq!(second.dictionaries[0].dictionary, manual);
        assert_eq!(second.dictionaries[0].entries.len(), 1);
        assert_eq!(second.dictionaries[0].entries[0].body, "shared body");
        assert_eq!(second.dictionaries[0].problem, None);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn suggestion_prefers_lower_case_spelling() {
        let fixture = fixture().await;
        seed_source(
            &fixture,
            "one",
            &[
                ("house", Some("House"), "capital"),
                ("house", Some("house"), "lower"),
            ],
            true,
            false,
            false,
        )
        .await;
        let words = fixture.suggest("hou").await;
        assert_eq!(words, vec!["house".to_owned()]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn one_source_folder_indexed_and_waiting_shares_id_once() {
        let fixture = fixture().await;
        let id = seed_source(
            &fixture,
            "one",
            &[("word", None, "body")],
            true,
            false,
            false,
        )
        .await;
        let source_dir = fixture.dir.path().join("reader-dict").join("one");
        std::fs::copy(source_dir.join("seed.dict"), source_dir.join("second.dict"))
            .expect("copy content");
        std::fs::write(source_dir.join("second.index"), b"waiting").expect("write waiting index");
        record_index_file(&fixture.pool, &source_dir.join("second.index"), None).await;
        fixture.reload().await;

        let loaded = fixture.dictionaries.current();
        let matching = loaded
            .ids()
            .into_iter()
            .filter(|candidate| candidate == &id)
            .count();
        assert_eq!(matching, 1);
        let answers = loaded
            .look_up("word", &loaded.ids(), Spelling::Exact, Limits::NONE)
            .await;
        assert_eq!(answers.len(), 1);
        assert_eq!(answers[0].entries.len(), 1);
        assert_eq!(answers[0].entries[0].body, "body");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn similar_words_skip_spellings_longer_than_the_limit() {
        let fixture = fixture().await;
        let word = "a".repeat(MAX_WORD_BYTES);
        let long = "a".repeat(MAX_WORD_BYTES + 1);
        let short = "a".repeat(MAX_WORD_BYTES - 1);
        seed_source(
            &fixture,
            "one",
            &[
                (&word, Some(&long), "long"),
                (&short, Some(&short), "short"),
            ],
            true,
            true,
            false,
        )
        .await;
        let loaded = fixture.dictionaries.current();
        let similar = loaded.similar_words(&word, &loaded.ids()).await;
        assert!(!similar.contains(&long));
        assert!(similar.contains(&short));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn suggestion_returns_nothing_for_prefix_without_upper_bound() {
        let fixture = fixture().await;
        seed_source(
            &fixture,
            "one",
            &[("\u{10FFFF}word", None, "max")],
            true,
            true,
            false,
        )
        .await;
        let words = fixture.suggest("\u{10FFFF}").await;
        assert!(words.is_empty());
    }
}
