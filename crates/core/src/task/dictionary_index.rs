//! Background task that reads `.index` files from disk and inserts their
//! entries into SQLite for fast lookups.

use std::collections::{HashMap, HashSet};
use std::num::NonZeroU64;

use tokio::io::{AsyncBufReadExt, BufReader};

use globset::Glob;
use sqlx::SqlitePool;
use walkdir::WalkDir;

use crate::context::DICTIONARIES_DIRNAME;
use crate::device::inhibitor::{Inhibitor, Kind, SoftSuspendName};
use crate::dictionary::{Entry, Metadata, decode_number, normalize};
use crate::fl;
use crate::helpers::{Fingerprint, FingerprintStamp, Fp, IsHidden};
use crate::task::{BackgroundTask, TaskId};
use crate::view::notification::{NotificationEvent, PinnedProgress};
use crate::view::{Event, ID_FEEDER, ViewId};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

const BATCH_SIZE: usize = 5000;

/// Rows per multi-row `INSERT` statement.
///
/// A transaction still batches [`BATCH_SIZE`] entries, but each statement stays
/// at 500 rows (2500 bound values): SQLite caps host parameters per statement at
/// [`SQLITE_MAX_VARIABLE_NUMBER`](https://www.sqlite.org/limits.html#max_variable_number)
/// (32766 by default), so five values per row must stay under that cap.
const INSERT_CHUNK_ROWS: usize = 500;

struct IndexFileJob<'a> {
    index_path: &'a std::path::Path,
    path_str: &'a str,
    dict_id: i64,
    dict_name: &'a str,
    total_lines: u64,
    notif_id: ViewId,
    metadata: Metadata,
}

/// One normalized entry queued for insertion into `dictionary_index_entry`.
///
/// Mirrors the insert column order so batch construction and binding stay
/// readable without positional tuples.
struct IndexEntry {
    dict_id: i64,
    word: String,
    offset: i64,
    size: i64,
    original: Option<String>,
}

/// Indexes `.index` dictionary files into SQLite for fast word lookups.
///
/// On each startup the task resumes from where it left off, so large
/// dictionaries are indexed incrementally across restarts.
pub struct DictionaryIndexTask {
    pool: SqlitePool,
    data_path: std::path::PathBuf,
    inhibitor: Arc<Inhibitor>,
}

impl DictionaryIndexTask {
    /// Creates a new [`DictionaryIndexTask`].
    pub fn new(pool: SqlitePool, data_path: std::path::PathBuf, inhibitor: Arc<Inhibitor>) -> Self {
        Self {
            pool,
            data_path,
            inhibitor,
        }
    }

    /// Detects dictionary metadata by scanning the first lines of the `.index`
    /// file for `00-database-allchars` and `00-database-case-sensitive` entries.
    ///
    /// Returns `(case_sensitive, all_chars)`.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(path = %path_str)))]
    async fn detect_metadata(path_str: &str) -> (bool, bool) {
        let file = match tokio::fs::File::open(path_str).await {
            Ok(f) => f,
            Err(e) => {
                tracing::error!(path = %path_str, error = %e, "failed to open index file for metadata detection");
                return (false, false);
            }
        };

        let mut all_chars = false;
        let mut case_sensitive = false;
        let mut lines = BufReader::new(file).lines();

        loop {
            let line = match lines.next_line().await {
                Ok(Some(line)) => line,
                Ok(None) => break,
                Err(_) => continue,
            };

            let word = line.split('\t').next().unwrap_or("");

            if word.is_empty() {
                continue;
            } else if word == "00-database-allchars" {
                all_chars = true;
            } else if word == "00-database-case-sensitive" || word == "00databasecasesensitive" {
                case_sensitive = true;
            } else if !word.starts_with("00-database-") && !word.starts_with("00database") {
                break;
            }

            if all_chars && case_sensitive {
                break;
            }
        }

        (case_sensitive, all_chars)
    }

    /// Queries or initialises the metadata row for `fp_str`, returning
    /// `(dict_id, skip_lines, total_lines, completed)`.
    ///
    /// Returns `None` when the file or the database cannot be read, signalling
    /// that `index_file` should skip this file.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(path = %path_str, fingerprint = %fp_str)))]
    async fn resolve_index_state(
        &self,
        index_path: &std::path::Path,
        path_str: &str,
        fp_str: &str,
    ) -> Option<(i64, u64, u64, bool)> {
        let pool = self.pool.clone();

        let meta = sqlx::query!(
            r#"SELECT dict_id, total_lines, indexed_lines, completed
                   FROM dictionary_index_meta
                   WHERE fingerprint = ?"#,
            fp_str,
        )
        .fetch_optional(&pool)
        .await;

        let meta = match meta {
            Ok(m) => m,
            Err(e) => {
                tracing::error!(path = %path_str, fingerprint = %fp_str, error = %e, "failed to query dictionary_index_meta");
                return None;
            }
        };

        if let Some(row) = meta {
            return Some((
                row.dict_id,
                row.indexed_lines as u64,
                row.total_lines as u64,
                row.completed != 0,
            ));
        }

        let file = match tokio::fs::File::open(index_path).await {
            Ok(f) => f,
            Err(e) => {
                tracing::error!(path = %path_str, error = %e, "failed to open index file for line count");
                return None;
            }
        };

        let mut line_reader = BufReader::new(file).lines();
        let total = match count_lines(&mut line_reader).await {
            Ok(total) => total,
            Err(e) => {
                tracing::error!(
                    path = %path_str,
                    fingerprint = %fp_str,
                    error = %e,
                    "failed to read index file for line count"
                );
                return None;
            }
        };

        let result = sqlx::query!(
            r#"INSERT INTO dictionary_index_meta (fingerprint, total_lines, indexed_lines, completed)
                   VALUES (?, ?, 0, 0)"#,
            fp_str,
            total,
        )
        .execute(&pool)
        .await;

        if let Err(e) = result {
            tracing::error!(path = %path_str, error = %e, "failed to insert dictionary_index_meta row");
            return None;
        }

        let dict_id: i64 = sqlx::query_scalar!(
            "SELECT dict_id FROM dictionary_index_meta WHERE fingerprint = ?",
            fp_str
        )
        .fetch_one(&pool)
        .await
        .ok()?;

        Some((dict_id, 0u64, total as u64, false))
    }

    /// Records which `.index` files are on disk, so that loading dictionaries
    /// does not have to search the folder. Returns whether anything changed.
    ///
    /// A new or changed file is recorded without an index until
    /// [`Self::link_file`] connects it to one.
    ///
    /// The transaction takes the write lock at the start. SQLite does not wait
    /// for the lock when a transaction that has already read wants to write.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(count = files.len())))]
    async fn record_files(
        &self,
        files: &[(std::path::PathBuf, Option<FingerprintStamp>)],
    ) -> Result<bool, sqlx::Error> {
        let mut on_disk: HashMap<String, (Option<i64>, Option<i64>)> = files
            .iter()
            .map(|(path, stamp)| {
                let mtime = stamp.and_then(|stamp| stamp.mtime).map(i64::from);
                let size = stamp.map(|stamp| i64::from(stamp.size));
                (path.display().to_string(), (mtime, size))
            })
            .collect();
        let mut changed = false;
        let mut tx = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let recorded = sqlx::query!("SELECT index_path, mtime, size FROM dictionary_index_file")
            .fetch_all(&mut *tx)
            .await?;
        for row in recorded {
            match on_disk.get(&row.index_path) {
                Some(stamp) if *stamp == (row.mtime, row.size) => {
                    on_disk.remove(&row.index_path);
                }
                Some(_) => {}
                None => {
                    sqlx::query!(
                        "DELETE FROM dictionary_index_file WHERE index_path = ?",
                        row.index_path,
                    )
                    .execute(&mut *tx)
                    .await?;
                    changed = true;
                }
            }
        }
        for (path, (mtime, size)) in on_disk {
            sqlx::query!(
                r#"INSERT INTO dictionary_index_file (index_path, dict_id, mtime, size)
                   VALUES (?, NULL, ?, ?)
                   ON CONFLICT(index_path) DO UPDATE
                   SET dict_id = NULL, mtime = excluded.mtime, size = excluded.size"#,
                path,
                mtime,
                size,
            )
            .execute(&mut *tx)
            .await?;
            changed = true;
        }
        tx.commit().await?;
        Ok(changed)
    }

    /// Connects a recorded file to the index of its content. Returns whether
    /// it was not connected to it before.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(path = %path_str, dict_id)))]
    async fn link_file(&self, path_str: &str, dict_id: i64) -> bool {
        let result = sqlx::query!(
            r#"UPDATE dictionary_index_file
               SET dict_id = ?1
               WHERE index_path = ?2 AND dict_id IS NOT ?1"#,
            dict_id,
            path_str,
        )
        .execute(&self.pool)
        .await;
        match result {
            Ok(done) => done.rows_affected() > 0,
            Err(error) => {
                tracing::error!(path = %path_str, error = %error, "failed to link dictionary file to its index");
                false
            }
        }
    }

    /// Marks the dictionary as fully indexed in the metadata table.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(path = %path_str, dict_id, indexed = current_line, total = total_lines)))]
    async fn mark_completed(
        &self,
        dict_id: i64,
        path_str: &str,
        current_line: u64,
        total_lines: u64,
    ) {
        let pool = self.pool.clone();

        let result = sqlx::query!(
            "UPDATE dictionary_index_meta SET completed = 1 WHERE dict_id = ?",
            dict_id,
        )
        .execute(&pool)
        .await;

        if let Err(e) = result {
            tracing::error!(path = %path_str, error = %e, "failed to mark dictionary as completed");
            return;
        }

        tracing::info!(path = %path_str, indexed = current_line, total = total_lines, "dictionary index complete");
    }

    /// Parses one tab-separated line from a `.index` file.
    ///
    /// Returns `None` for lines that cannot be decoded. On decode failure a
    /// tracing error is emitted so the caller can skip the line without losing
    /// diagnostic info. Metadata lines such as `00-database-*` are parsed
    /// normally so they are indexed and available for dictionary metadata
    /// queries.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(path = %path_str)))]
    fn parse_index_line<'a>(path_str: &str, line: &'a str) -> Option<(&'a str, i64, i64)> {
        let trimmed = line.trim_end();
        let mut cols = trimmed.split('\t');

        let word = cols.next()?;

        let offset_str = cols.next()?;
        let offset = match decode_number(offset_str) {
            Some(o) => o as i64,
            None => {
                tracing::error!(path = %path_str, word, offset_str, "failed to decode offset");
                return None;
            }
        };

        let size_str = cols.next()?;
        let size = match decode_number(size_str) {
            Some(s) => s as i64,
            None => {
                tracing::error!(path = %path_str, word, size_str, "failed to decode size");
                return None;
            }
        };

        Some((word, offset, size))
    }

    /// Drives the line-by-line scan of an open index file, collecting entries
    /// into batches and flushing them to the database.
    ///
    /// Returns `Some(current_line)` when scanning completed normally, `None`
    /// when a flush error, a `next_line()` I/O error, or shutdown cut it short.
    /// Persistent read errors must not retry in a loop (see [`count_lines`]).
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(path = %job.path_str, skip_lines, total_lines = job.total_lines)))]
    async fn scan_and_batch(
        &self,
        job: &IndexFileJob<'_>,
        skip_lines: u64,
        hub: &crate::view::Hub,
        shutdown: &CancellationToken,
    ) -> Option<u64> {
        let file = match tokio::fs::File::open(job.index_path).await {
            Ok(f) => f,
            Err(e) => {
                tracing::error!(path = %job.path_str, error = %e, "failed to open index file");
                return None;
            }
        };

        let mut lines = BufReader::new(file).lines();

        for _ in 0..skip_lines {
            if let Ok(None) = lines.next_line().await {
                break;
            }
        }

        let mut current_line = skip_lines;
        let mut raw_batch: Vec<Entry> = Vec::with_capacity(BATCH_SIZE);

        loop {
            let line = match lines.next_line().await {
                Ok(Some(line)) => line,
                Ok(None) => break,
                Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
                    tracing::warn!(
                        path = %job.path_str,
                        line = current_line,
                        "skipping non-UTF-8 line in index file"
                    );
                    current_line += 1;
                    continue;
                }
                Err(e) => {
                    tracing::error!(path = %job.path_str, line = current_line, error = %e, "failed to read line");
                    return None;
                }
            };

            current_line += 1;

            if let Some((word, offset, size)) = Self::parse_index_line(job.path_str, &line) {
                raw_batch.push(Entry {
                    headword: word.to_string(),
                    offset: offset as u64,
                    size: size as u64,
                    original: None,
                });
            }

            if raw_batch.len() >= BATCH_SIZE {
                let normalized = normalize(&raw_batch, &job.metadata);
                let batch: Vec<IndexEntry> = normalized
                    .into_iter()
                    .map(|e| IndexEntry {
                        dict_id: job.dict_id,
                        word: e.headword,
                        offset: e.offset as i64,
                        size: e.size as i64,
                        original: e.original,
                    })
                    .collect();

                if let Err(e) = self.flush_batch(job, &batch, current_line, hub).await {
                    tracing::error!(path = %job.path_str, error = %e, "failed to flush batch");
                    return None;
                }

                raw_batch.clear();

                if shutdown.is_cancelled() {
                    return None;
                }
            }
        }

        if !raw_batch.is_empty() {
            let normalized = normalize(&raw_batch, &job.metadata);
            let batch: Vec<IndexEntry> = normalized
                .into_iter()
                .map(|e| IndexEntry {
                    dict_id: job.dict_id,
                    word: e.headword,
                    offset: e.offset as i64,
                    size: e.size as i64,
                    original: e.original,
                })
                .collect();

            if let Err(e) = self.flush_batch(job, &batch, current_line, hub).await {
                tracing::error!(path = %job.path_str, error = %e, "failed to flush final batch");
                return None;
            }
        }

        Some(current_line)
    }

    /// Indexes one `.index` file whose fingerprint the caller already computed.
    /// Pinned progress is closed on normal exit, cooperative cancel, and task
    /// abort via [`PinnedProgress`].
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(path = %index_path.display())))]
    async fn index_file(
        &self,
        index_path: &std::path::Path,
        fp: Fp,
        hub: &crate::view::Hub,
        shutdown: &CancellationToken,
    ) {
        let path_str = index_path.display().to_string();

        let dict_name = index_path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path_str.clone());

        let fp_str = fp.to_string();

        let Some((dict_id, skip_lines, total_lines, completed)) = self
            .resolve_index_state(index_path, &path_str, &fp_str)
            .await
        else {
            return;
        };

        if self.link_file(&path_str, dict_id).await {
            hub.send((Event::ReloadDictionaries).into()).ok();
        }
        if completed {
            tracing::debug!(path = %path_str, fingerprint = %fp_str, "dictionary already indexed, skipping");
            return;
        }

        let (case_sensitive, all_chars) = Self::detect_metadata(&path_str).await;
        let metadata = Metadata {
            case_sensitive,
            all_chars,
        };

        let notif_id = ViewId::MessageNotif(ID_FEEDER.next());
        let _pinned = PinnedProgress::show(
            hub,
            notif_id,
            fl!(
                "notification-dictionary-indexing",
                name = dict_name.as_str()
            ),
        );

        let job = IndexFileJob {
            index_path,
            path_str: &path_str,
            dict_id,
            dict_name: &dict_name,
            total_lines,
            notif_id,
            metadata,
        };

        tracing::debug!(path = %path_str, dict_id, skip_lines, total_lines, case_sensitive, all_chars, "starting dictionary indexing");

        if let Some(current_line) = self.scan_and_batch(&job, skip_lines, hub, shutdown).await {
            self.mark_completed(dict_id, &path_str, current_line, total_lines)
                .await;
            hub.send((Event::ReloadDictionaries).into()).ok();
        }
    }

    /// Writes one batch of index entries inside a transaction.
    ///
    /// The batch is inserted as multi-row `INSERT OR IGNORE` statements of up
    /// to [`INSERT_CHUNK_ROWS`] rows. The number of `VALUES` rows is
    /// runtime-dependent (the final chunk is usually partial), so
    /// `sqlx::query!` cannot type-check this statement;
    /// [`sqlx::QueryBuilder`] assembles the runtime-sized `VALUES` list. An
    /// empty batch issues no insert statement.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(batch_size = batch.len(), current_line, total_lines = job.total_lines)))]
    async fn flush_batch(
        &self,
        job: &IndexFileJob<'_>,
        batch: &[IndexEntry],
        current_line: u64,
        hub: &crate::view::Hub,
    ) -> Result<(), anyhow::Error> {
        let pool = self.pool.clone();
        let indexed_lines = current_line as i64;

        let mut tx = pool.begin().await?;

        for chunk in batch.chunks(INSERT_CHUNK_ROWS) {
            Self::insert_chunk(&mut tx, chunk).await?;
        }

        sqlx::query!(
            "UPDATE dictionary_index_meta SET indexed_lines = ? WHERE dict_id = ?",
            indexed_lines,
            job.dict_id,
        )
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;

        let progress = NonZeroU64::new(job.total_lines)
            .and_then(|total_lines| {
                current_line
                    .checked_mul(100)
                    .map(|value| value / total_lines.get())
            })
            .unwrap_or(0)
            .min(100) as u8;
        let msg = fl!("notification-dictionary-indexing", name = job.dict_name);
        hub.send((Event::Notification(NotificationEvent::UpdateText(job.notif_id, msg))).into())
            .ok();
        hub.send(
            (Event::Notification(NotificationEvent::UpdateProgress(job.notif_id, progress))).into(),
        )
        .ok();

        Ok(())
    }

    /// Inserts one chunk of entries with a single multi-row `INSERT OR IGNORE`.
    ///
    /// The runtime row count rules out a compile-time-checked
    /// `sqlx::query!` statement, so [`sqlx::QueryBuilder`] assembles the
    /// `VALUES` list.
    async fn insert_chunk(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        chunk: &[IndexEntry],
    ) -> Result<(), anyhow::Error> {
        let mut insert = sqlx::QueryBuilder::new(
            "INSERT OR IGNORE INTO dictionary_index_entry (dict_id, word, offset, size, original) ",
        );
        insert.push_values(chunk, |mut row, entry| {
            row.push_bind(entry.dict_id)
                .push_bind(entry.word.as_str())
                .push_bind(entry.offset)
                .push_bind(entry.size)
                .push_bind(entry.original.as_deref());
        });
        insert.build().execute(&mut **tx).await?;
        Ok(())
    }

    /// Removes index data for dictionaries that are no longer present on disk.
    ///
    /// For each fingerprint in `dictionary_index_meta` that has no corresponding
    /// `.index` file in `on_disk_fingerprints`, this method marks the meta row as
    /// incomplete before deletion begins. This ensures that if the process is
    /// interrupted mid-deletion, the next startup does not treat a partially
    /// deleted dictionary as fully indexed. Entries are then removed via
    /// [`delete_entries_for_dict`], after which the meta row itself is deleted.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(on_disk_count = on_disk_fingerprints.len())))]
    async fn delete_stale_entries(
        &self,
        on_disk_fingerprints: &[String],
        hub: &crate::view::Hub,
        shutdown: &CancellationToken,
    ) {
        let pool = self.pool.clone();
        let result = purge_stale_dictionary_indexes(&pool, on_disk_fingerprints, shutdown).await;

        match result {
            Ok(true) => {
                hub.send((Event::ReloadDictionaries).into()).ok();
            }
            Ok(false) => {}
            Err(e) => {
                tracing::error!(error = %e, "failed to delete stale dictionary index entries");
            }
        }
    }
}

async fn purge_stale_dictionary_indexes(
    pool: &sqlx::SqlitePool,
    on_disk_fingerprints: &[String],
    shutdown: &CancellationToken,
) -> anyhow::Result<bool> {
    let on_disk_set: HashSet<&str> = on_disk_fingerprints.iter().map(|s| s.as_str()).collect();

    let db_entries = sqlx::query!("SELECT fingerprint, dict_id FROM dictionary_index_meta")
        .fetch_all(pool)
        .await?;

    let mut deleted_any = false;

    for row in db_entries {
        if shutdown.is_cancelled() {
            break;
        }

        let fp = row.fingerprint;

        if on_disk_set.contains(fp.as_str()) {
            continue;
        }

        let dict_id = row.dict_id;

        tracing::info!(fingerprint = %fp, "removing stale dictionary index");

        sqlx::query!(
            "UPDATE dictionary_index_meta SET completed = 0, indexed_lines = 0 WHERE dict_id = ?",
            dict_id,
        )
        .execute(pool)
        .await?;

        let (total_deleted, finished) = delete_entries_for_dict(pool, dict_id, shutdown).await?;
        if !finished {
            break;
        }

        tracing::info!(fingerprint = %fp, total_deleted, "deleted stale dictionary index entries");

        sqlx::query!(
            "DELETE FROM dictionary_index_meta WHERE fingerprint = ?",
            fp
        )
        .execute(pool)
        .await?;

        deleted_any = true;

        if shutdown.is_cancelled() {
            break;
        }
    }

    Ok(deleted_any)
}

/// Counts lines from `reader`. An I/O error stops the count instead of spinning.
async fn count_lines<R>(reader: &mut tokio::io::Lines<R>) -> std::io::Result<i64>
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    let mut total = 0_i64;
    loop {
        match reader.next_line().await {
            Ok(Some(_)) => total += 1,
            Ok(None) => return Ok(total),
            Err(error) if error.kind() == std::io::ErrorKind::InvalidData => continue,
            Err(error) => return Err(error),
        }
    }
}

/// Deletes all index entries for a single dictionary in batches.
///
/// Each batch issues a single `DELETE … LIMIT` statement, keeping write locks
/// short while avoiding per-row overhead.
///
/// Returns the number of rows deleted and whether no rows are left.
///
/// Checks cancellation between batches. A batch that has already been deleted
/// stays deleted, and the function returns that count so a later run can
/// continue from the rows that remain.
#[cfg_attr(
    feature = "tracing",
    tracing::instrument(skip(pool, shutdown), fields(dict_id))
)]
async fn delete_entries_for_dict(
    pool: &sqlx::SqlitePool,
    dict_id: i64,
    shutdown: &CancellationToken,
) -> Result<(u64, bool), anyhow::Error> {
    let batch_size = BATCH_SIZE as i64;
    let mut total_deleted: u64 = 0;

    loop {
        let rows_affected = sqlx::query!(
            "DELETE FROM dictionary_index_entry WHERE dict_id = ? LIMIT ?",
            dict_id,
            batch_size,
        )
        .execute(pool)
        .await?
        .rows_affected();

        if rows_affected == 0 {
            break;
        }

        total_deleted += rows_affected;

        if shutdown.is_cancelled() {
            tracing::info!(total_deleted, "entry deletion interrupted by shutdown");
            return Ok((total_deleted, false));
        }
    }

    Ok((total_deleted, true))
}

#[async_trait::async_trait]
impl BackgroundTask for DictionaryIndexTask {
    fn id(&self) -> TaskId {
        TaskId::DictionaryIndex
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip_all))]
    async fn run(&mut self, hub: &crate::view::Hub, shutdown: &CancellationToken) {
        let _soft_suspend = match self
            .inhibitor
            .acquire(Kind::SoftSuspend, SoftSuspendName::DictionaryIndex)
            .await
        {
            Ok(guard) => Some(guard),
            Err(error) => {
                tracing::error!(
                    error = %error,
                    soft_suspend_lease = %SoftSuspendName::DictionaryIndex,
                    "failed to acquire soft-suspend lease for dictionary index task"
                );
                None
            }
        };
        let glob = match Glob::new("**/*.index") {
            Ok(g) => g.compile_matcher(),
            Err(e) => {
                tracing::error!(error = %e, "failed to compile glob pattern for dictionary index task");
                return;
            }
        };

        let path = self.data_path.join(DICTIONARIES_DIRNAME);

        let index_files = match crate::runtime::spawn_blocking({
            let path = path.clone();
            let glob = glob.clone();
            let shutdown = shutdown.clone();
            move || -> Option<Vec<(std::path::PathBuf, Option<FingerprintStamp>)>> {
                if !path.is_dir() {
                    tracing::warn!(
                        path = %path.display(),
                        "dictionaries directory not found, skipping index"
                    );
                    return None;
                }
                let mut files = Vec::new();
                for entry in WalkDir::new(&path)
                    .min_depth(1)
                    .into_iter()
                    .filter_entry(|e| !e.is_hidden())
                {
                    if shutdown.is_cancelled() {
                        return None;
                    }
                    match entry {
                        Ok(e) if glob.is_match(e.path()) => {
                            let stamp = e
                                .metadata()
                                .ok()
                                .map(|meta| FingerprintStamp::from_metadata(&meta));
                            files.push((e.path().to_path_buf(), stamp));
                        }
                        Ok(_) => {}
                        Err(e) => tracing::error!(error = %e, "failed to read directory entry"),
                    }
                }
                Some(files)
            }
        })
        .await
        {
            Ok(Some(files)) => files,
            Ok(None) => return,
            Err(e) => {
                tracing::error!(error = %e, "dictionary scan task failed");
                return;
            }
        };

        match self.record_files(&index_files).await {
            Ok(true) => {
                hub.send((Event::ReloadDictionaries).into()).ok();
            }
            Ok(false) => {}
            Err(error) => {
                tracing::error!(error = %error, "failed to record dictionary files");
            }
        }

        if index_files.is_empty() {
            if shutdown.is_cancelled() {
                return;
            }
            self.delete_stale_entries(&[], hub, shutdown).await;
            return;
        }

        let mut on_disk_fingerprints: Vec<String> = Vec::new();

        for (index_file, _) in index_files {
            if shutdown.is_cancelled() {
                return;
            }

            let fp = match index_file.fingerprint().await {
                Ok(fp) => fp,
                Err(e) => {
                    tracing::error!(
                        path = %index_file.display(),
                        error = %e,
                        "failed to fingerprint index file"
                    );
                    continue;
                }
            };
            on_disk_fingerprints.push(fp.to_string());

            self.index_file(&index_file, fp, hub, shutdown).await;
        }

        if shutdown.is_cancelled() {
            return;
        }

        self.delete_stale_entries(&on_disk_fingerprints, hub, shutdown)
            .await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::DICTIONARIES_DIRNAME;
    use crate::device::inhibitor::Inhibitor;
    use crate::dictionary::DictionaryDb;
    use std::io;
    use std::time::Duration;
    use tokio::io::AsyncRead;

    struct FailRead;

    impl AsyncRead for FailRead {
        fn poll_read(
            self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
            _buf: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<io::Result<()>> {
            std::task::Poll::Ready(Err(io::Error::other("eio")))
        }
    }

    #[tokio::test]
    async fn count_lines_stops_on_io_error() {
        let mut lines = BufReader::new(FailRead).lines();
        let err = count_lines(&mut lines)
            .await
            .expect_err("persistent read error");
        assert_eq!(err.kind(), io::ErrorKind::Other);
    }

    #[tokio::test]
    async fn count_lines_counts_successful_lines() {
        let mut lines = BufReader::new(&b"one\ntwo\n"[..]).lines();
        assert_eq!(count_lines(&mut lines).await.expect("read"), 2);
    }

    async fn setup_db() -> DictionaryDb {
        DictionaryDb::open(":memory:")
            .await
            .expect("in-memory dictionary database")
    }

    async fn insert_meta(pool: &sqlx::SqlitePool, fingerprint: &str) -> i64 {
        sqlx::query_scalar!(
            "INSERT INTO dictionary_index_meta (fingerprint, total_lines) VALUES (?, ?) RETURNING dict_id",
            fingerprint,
            0_i64,
        )
        .fetch_one(pool)
        .await
        .expect("failed to insert meta")
    }

    async fn insert_entry(pool: &sqlx::SqlitePool, dict_id: i64, word: &str, offset: i64) {
        sqlx::query!(
            "INSERT INTO dictionary_index_entry (dict_id, word, offset, size) VALUES (?, ?, ?, 0)",
            dict_id,
            word,
            offset,
        )
        .execute(pool)
        .await
        .expect("failed to insert entry");
    }

    async fn count_entries(pool: &sqlx::SqlitePool, dict_id: i64) -> i64 {
        sqlx::query_scalar!(
            "SELECT COUNT(*) FROM dictionary_index_entry WHERE dict_id = ?",
            dict_id,
        )
        .fetch_one(pool)
        .await
        .expect("failed to count entries")
    }

    fn batch_rows(
        dict_id: i64,
        count: usize,
        original: impl Fn(usize) -> Option<String>,
    ) -> Vec<IndexEntry> {
        (0..count)
            .map(|i| IndexEntry {
                dict_id,
                word: format!("word{i:06}"),
                offset: i as i64,
                size: (i * 2) as i64,
                original: original(i),
            })
            .collect()
    }

    async fn flush(
        pool: &sqlx::SqlitePool,
        dict_id: i64,
        batch: &[IndexEntry],
        current_line: u64,
    ) -> anyhow::Result<()> {
        let dir = tempfile::tempdir().expect("dictionary index tempdir");
        let path = dir.path().join("dictionaries").join("bench.index");
        let path_str = path.display().to_string();
        let task =
            DictionaryIndexTask::new(pool.clone(), dir.path().to_path_buf(), Inhibitor::noop());
        let job = IndexFileJob {
            index_path: &path,
            path_str: &path_str,
            dict_id,
            dict_name: "bench",
            total_lines: 0,
            notif_id: ViewId::MessageNotif(ID_FEEDER.next()),
            metadata: Metadata {
                all_chars: true,
                case_sensitive: true,
            },
        };
        let (hub, _rx) = crate::view::hub_channel();
        task.flush_batch(&job, batch, current_line, &hub).await
    }

    async fn indexed_lines(pool: &sqlx::SqlitePool, dict_id: i64) -> i64 {
        sqlx::query_scalar!(
            "SELECT indexed_lines FROM dictionary_index_meta WHERE dict_id = ?",
            dict_id,
        )
        .fetch_one(pool)
        .await
        .expect("failed to read indexed_lines")
    }

    async fn entry_rows(
        pool: &sqlx::SqlitePool,
        dict_id: i64,
        word: &str,
    ) -> Vec<(Option<i64>, i64, Option<String>)> {
        sqlx::query!(
            "SELECT offset, size, original FROM dictionary_index_entry WHERE dict_id = ? AND word = ? ORDER BY offset",
            dict_id,
            word,
        )
        .fetch_all(pool)
        .await
        .expect("failed to read entry rows")
        .into_iter()
        .map(|row| (row.offset, row.size, row.original))
        .collect()
    }

    #[tokio::test]
    async fn flush_batch_inserts_a_full_chunk() {
        let db = setup_db().await;
        let pool = db.pool();
        let dict_id = insert_meta(pool, "full-chunk").await;
        let batch = batch_rows(dict_id, 500, |_| None);

        flush(pool, dict_id, &batch, 500).await.expect("flush");

        assert_eq!(count_entries(pool, dict_id).await, 500);
        assert_eq!(
            entry_rows(pool, dict_id, "word000499").await,
            vec![(Some(499), 998, None)]
        );
    }

    #[tokio::test]
    async fn flush_batch_inserts_a_partial_final_chunk_and_a_small_batch() {
        let db = setup_db().await;
        let pool = db.pool();
        let dict_id = insert_meta(pool, "partial-chunk").await;
        let batch = batch_rows(dict_id, 720, |_| None);

        flush(pool, dict_id, &batch, 720).await.expect("flush");

        assert_eq!(count_entries(pool, dict_id).await, 720);
        assert_eq!(
            entry_rows(pool, dict_id, "word000719").await,
            vec![(Some(719), 1438, None)]
        );

        let small_id = insert_meta(pool, "small-batch").await;
        let small = batch_rows(small_id, 37, |_| None);

        flush(pool, small_id, &small, 37).await.expect("flush");

        assert_eq!(count_entries(pool, small_id).await, 37);
    }

    #[tokio::test]
    async fn flush_batch_with_an_empty_batch_inserts_nothing() {
        let db = setup_db().await;
        let pool = db.pool();
        let dict_id = insert_meta(pool, "empty-batch").await;

        flush(pool, dict_id, &[], 42).await.expect("flush");

        assert_eq!(count_entries(pool, dict_id).await, 0);
        assert_eq!(indexed_lines(pool, dict_id).await, 42);
    }

    #[tokio::test]
    async fn flush_batch_stores_original_only_when_present() {
        let db = setup_db().await;
        let pool = db.pool();
        let dict_id = insert_meta(pool, "original").await;
        let batch = batch_rows(dict_id, 37, |i| {
            if i % 2 == 0 {
                Some(format!("Word{i:06}"))
            } else {
                None
            }
        });

        flush(pool, dict_id, &batch, 37).await.expect("flush");

        assert_eq!(
            entry_rows(pool, dict_id, "word000000").await,
            vec![(Some(0), 0, Some("Word000000".to_string()))]
        );
        assert_eq!(
            entry_rows(pool, dict_id, "word000001").await,
            vec![(Some(1), 2, None)]
        );
    }

    #[tokio::test]
    async fn flush_batch_ignores_duplicates_across_chunks() {
        let db = setup_db().await;
        let pool = db.pool();
        let dict_id = insert_meta(pool, "duplicates").await;
        let mut batch = batch_rows(dict_id, 500, |_| None);
        batch.extend(batch_rows(dict_id, 100, |_| None));
        batch.push(IndexEntry {
            dict_id,
            word: "word000000".to_string(),
            offset: 100_000,
            size: 10,
            original: None,
        });

        flush(pool, dict_id, &batch, 601).await.expect("flush");

        assert_eq!(count_entries(pool, dict_id).await, 501);
        assert_eq!(
            entry_rows(pool, dict_id, "word000000").await,
            vec![(Some(0), 0, None), (Some(100_000), 10, None)]
        );
        assert_eq!(
            entry_rows(pool, dict_id, "word000099").await,
            vec![(Some(99), 198, None)]
        );
    }

    #[tokio::test]
    async fn flush_batch_updates_indexed_lines_metadata() {
        let db = setup_db().await;
        let pool = db.pool();
        let dict_id = insert_meta(pool, "metadata").await;
        let batch = batch_rows(dict_id, 120, |_| None);

        flush(pool, dict_id, &batch, 4_999)
            .await
            .expect("first flush");
        assert_eq!(indexed_lines(pool, dict_id).await, 4_999);

        flush(pool, dict_id, &batch, 5_100)
            .await
            .expect("second flush");
        assert_eq!(indexed_lines(pool, dict_id).await, 5_100);
    }

    #[tokio::test]
    async fn test_delete_entries_for_dict_removes_all_entries() {
        let db = setup_db().await;
        let pool = db.pool();
        let shutdown = CancellationToken::new();

        let dict_id = insert_meta(pool, "all-entries").await;
        for i in 0..5_i64 {
            insert_entry(pool, dict_id, "word", i).await;
        }

        let deleted = delete_entries_for_dict(pool, dict_id, &shutdown)
            .await
            .expect("delete should succeed");

        assert_eq!(deleted, (5, true));
        assert_eq!(count_entries(pool, dict_id).await, 0);
    }

    #[tokio::test]
    async fn delete_entries_keeps_a_finished_batch_when_cancelled() {
        let db = setup_db().await;
        let pool = db.pool();
        let dict_id = insert_meta(pool, "partial").await;
        let total = BATCH_SIZE as i64 + 1;
        for i in 0..total {
            insert_entry(pool, dict_id, "word", i).await;
        }

        let shutdown = CancellationToken::new();
        shutdown.cancel();
        let deleted = delete_entries_for_dict(pool, dict_id, &shutdown)
            .await
            .expect("delete should succeed");

        assert_eq!(deleted, (BATCH_SIZE as u64, false));
        assert_eq!(count_entries(pool, dict_id).await, 1);
    }

    #[tokio::test]
    async fn test_delete_entries_for_dict_only_removes_target_dict() {
        let db = setup_db().await;
        let pool = db.pool();
        let shutdown = CancellationToken::new();

        let dict_a = insert_meta(pool, "dict-a").await;
        let dict_b = insert_meta(pool, "dict-b").await;

        insert_entry(pool, dict_a, "apple", 0).await;
        insert_entry(pool, dict_b, "banana", 0).await;
        insert_entry(pool, dict_b, "cherry", 0).await;

        let deleted = delete_entries_for_dict(pool, dict_a, &shutdown)
            .await
            .expect("delete should succeed");

        assert_eq!(deleted, (1, true));
        assert_eq!(count_entries(pool, dict_a).await, 0);
        assert_eq!(count_entries(pool, dict_b).await, 2);
    }

    #[tokio::test]
    async fn cancelled_purge_leaves_indexes_intact() {
        let db = setup_db().await;
        let pool = db.pool();
        let dict_id = insert_meta(pool, "keep-me").await;
        insert_entry(pool, dict_id, "word", 0).await;

        let shutdown = CancellationToken::new();
        shutdown.cancel();
        let deleted_any = purge_stale_dictionary_indexes(pool, &[], &shutdown)
            .await
            .expect("purge should succeed");

        assert!(!deleted_any, "a cancelled purge must not delete anything");
        let remaining = sqlx::query!("SELECT fingerprint, dict_id FROM dictionary_index_meta")
            .fetch_all(pool)
            .await
            .expect("count meta");
        assert_eq!(
            remaining.len(),
            1,
            "the meta row must survive a cancelled purge"
        );
        assert_eq!(count_entries(pool, dict_id).await, 1);
    }

    async fn write_large_index_file(path: &std::path::Path, lines: usize) {
        let mut content = String::new();
        for i in 0..lines {
            content.push_str(&format!("word{i}\tA\tA\n"));
        }
        tokio::fs::write(path, content).await.expect("write index");
    }

    /// Indexing a file whose shutdown token is already cancelled must show the
    /// pinned notification, close it, and leave the dictionary incomplete.
    ///
    /// The completion state is what separates this from a full indexing run:
    /// `PinnedProgress::drop` closes the notification on every exit path.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn index_file_closes_pinned_notification_on_cooperative_cancel() {
        let dir = tempfile::tempdir().expect("tempdir");
        let dict_dir = dir.path().join(DICTIONARIES_DIRNAME);
        tokio::fs::create_dir_all(&dict_dir)
            .await
            .expect("dict dir");
        let index_path = dict_dir.join("test.index");
        write_large_index_file(&index_path, BATCH_SIZE + 1).await;

        let db = setup_db().await;
        let task = DictionaryIndexTask::new(
            db.pool().clone(),
            dir.path().to_path_buf(),
            Inhibitor::noop(),
        );
        let (hub, mut rx) = crate::view::hub_channel();
        let shutdown = CancellationToken::new();
        shutdown.cancel();
        let shutdown_for_task = shutdown.clone();

        let fp = index_path.fingerprint().await.expect("fingerprint");
        let fingerprint = fp.to_string();

        let index_path_for_task = index_path.clone();
        let handle = tokio::spawn(async move {
            task.index_file(&index_path_for_task, fp, &hub, &shutdown_for_task)
                .await;
        });

        let notif_id = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let msg = rx.recv().await.expect("hub closed before ShowPinned");
                if let Event::Notification(NotificationEvent::ShowPinned(id, _)) = msg.event {
                    break id;
                }
            }
        })
        .await
        .expect("index_file did not show the pinned notification");

        tokio::time::timeout(Duration::from_secs(5), handle)
            .await
            .expect("index_file did not stop after cancellation")
            .expect("index_file task panicked");

        let mut saw_close = false;
        while let Ok(msg) = rx.try_recv() {
            if matches!(msg.event, Event::Close(n) if n == notif_id) {
                saw_close = true;
            }
        }
        assert!(
            saw_close,
            "cooperative cancel must close the pinned notification id"
        );

        let meta = sqlx::query!(
            r#"SELECT dict_id, total_lines, indexed_lines, completed
                   FROM dictionary_index_meta
                   WHERE fingerprint = ?"#,
            fingerprint,
        )
        .fetch_one(db.pool())
        .await
        .expect("read dictionary completion state");
        assert_eq!(
            meta.completed, 0,
            "cooperative cancel must not mark the dictionary completed"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn recording_files_waits_for_another_writer() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = DictionaryDb::open(dir.path().join(DictionaryDb::FILENAME))
            .await
            .expect("dictionary database");
        let task = DictionaryIndexTask::new(
            db.pool().clone(),
            dir.path().to_path_buf(),
            Inhibitor::noop(),
        );
        let writer = db
            .pool()
            .begin_with("BEGIN IMMEDIATE")
            .await
            .expect("hold the write lock");

        let recording = tokio::spawn(async move {
            task.record_files(&[(std::path::PathBuf::from("/one.index"), None)])
                .await
        });
        tokio::time::sleep(Duration::from_millis(200)).await;
        writer.rollback().await.expect("release the write lock");

        let changed = recording.await.expect("recording task");
        assert!(changed.expect("recording waits for the lock"));
    }

    /// Runs the whole task, then loads the dictionaries it recorded.
    async fn index_and_load(data_dir: &std::path::Path, pool: &sqlx::SqlitePool) -> Vec<String> {
        let (hub, _rx) = crate::view::hub_channel();
        DictionaryIndexTask::new(pool.clone(), data_dir.to_path_buf(), Inhibitor::noop())
            .run(&hub, &CancellationToken::new())
            .await;
        let root = data_dir.join(DICTIONARIES_DIRNAME);
        let loaded = crate::dictionary::load_dictionaries(&root, pool).await;
        loaded.by_id.keys().map(ToString::to_string).collect()
    }

    fn write_dictionary(root: &std::path::Path, name: &str, word: &str) {
        std::fs::create_dir_all(root).expect("dictionaries dir");
        std::fs::write(
            root.join(format!("{name}.index")),
            format!("{word}\tA\tE\n"),
        )
        .expect("write index");
        std::fs::write(root.join(format!("{name}.dict")), "body").expect("write content");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn recorded_files_follow_the_folder() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join(DICTIONARIES_DIRNAME);
        write_dictionary(&root, "one", "word");
        write_dictionary(&root, "same", "word");
        write_dictionary(&root, "other", "other");
        let db = setup_db().await;

        assert_eq!(
            index_and_load(dir.path(), db.pool()).await,
            ["manual:one", "manual:other", "manual:same"],
            "files with the same index are separate dictionaries"
        );

        std::fs::remove_file(root.join("one.index")).expect("remove index");
        std::fs::rename(root.join("other.index"), root.join("moved.index")).expect("move index");
        std::fs::rename(root.join("other.dict"), root.join("moved.dict")).expect("move content");
        assert_eq!(
            index_and_load(dir.path(), db.pool()).await,
            ["manual:moved", "manual:same"]
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn changed_file_waits_until_it_is_indexed_again() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path().join(DICTIONARIES_DIRNAME);
        write_dictionary(&root, "one", "word");
        let db = setup_db().await;
        assert_eq!(index_and_load(dir.path(), db.pool()).await, ["manual:one"]);

        write_dictionary(&root, "one", "changed");
        let loaded = crate::dictionary::load_dictionaries(&root, db.pool()).await;
        assert!(loaded.by_id.is_empty(), "stored positions no longer fit");
        assert_eq!(loaded.ids().len(), 1, "it is reported as waiting");

        assert_eq!(index_and_load(dir.path(), db.pool()).await, ["manual:one"]);
    }
}
