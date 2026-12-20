pub mod conversion;
pub mod models;

use crate::db::Database;
use crate::db::types::{FileSize, OptionalUuid7, UnixTimestamp, Uuid7};
use crate::document::SimpleTocEntry;
use crate::document::file_extension::{FileExtension, OptionalFileExtension};
use crate::geom::Point;
use crate::helpers::Fp;
use crate::library::book_status::BookStatus;
use crate::metadata::{
    CroppingMargins, FileInfo, Info, ReaderInfo, ScrollMode, SortMethod, TextAlign, ZoomMode,
    alphabetic_author, alphabetic_title, cmp_series, natural_cmp, sorter,
};
use anyhow::Error;
use conversion::{
    extract_authors, info_to_book_row, reader_info_to_reading_state_row, rows_to_toc_entries,
};
use models::TocEntryRow;
use rustc_hash::{FxHashMap, FxHashSet};
use sqlx::AssertSqlSafe;
use sqlx::sqlite::SqlitePool;
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

pub use models::{BookHandle, PathUpdate};

/// The seven writes of an import flush, applied in one transaction.
pub(crate) struct ImportFlush<'a> {
    pub thumbnails_to_delete: &'a [Fp],
    pub books_to_insert: &'a [(Fp, &'a Info)],
    pub books_to_update: &'a [(Fp, &'a Info)],
    pub books_to_link: &'a [(Fp, &'a Info)],
    pub path_updates: &'a [PathUpdate],
    pub books_to_delete: &'a [Fp],
    /// Recompute sort ranks after the book writes in this flush.
    ///
    /// Callers set this from purged fingerprints plus the insert, update,
    /// link, path, and delete batches. Thumbnail-only cleanup leaves it false.
    pub sort_keys_dirty: bool,
}

/// Gap between adjacent sort ranks assigned by [`Db::compute_sort_keys`].
///
/// Ranks are stored as multiples of this value (1 000, 2 000, 3 000, …) so
/// that a single newly-added book can be placed at the midpoint between its
/// two neighbours without touching any other row. See [`Db::insert_sort_rank`].
const SORT_RANK_STRIDE: i64 = 1_000;

/// Computes the rank to assign to a new book being inserted at position `pos`
/// in a list of existing ranks (which may be `None` for books whose ranks have
/// not yet been computed).
///
/// Returns `None` when the gap between the two neighbours has been fully
/// exhausted (they differ by ≤ 1), signalling that a full recompute is needed.
fn midpoint_rank(existing_ranks: &[Option<i64>], pos: usize) -> Option<i64> {
    let left = if pos == 0 {
        None
    } else {
        existing_ranks.get(pos - 1).copied().flatten()
    };
    let right = existing_ranks.get(pos).copied().flatten();

    match (left, right) {
        (None, None) => Some(SORT_RANK_STRIDE),
        (None, Some(r)) => {
            if r <= 1 {
                None
            } else {
                Some(r / 2)
            }
        }
        (Some(l), None) => Some(l + SORT_RANK_STRIDE),
        (Some(l), Some(r)) => {
            let mid = (l + r) / 2;
            if mid <= l { None } else { Some(mid) }
        }
    }
}

/// Builds the UPDATE that writes one sort-rank column.
///
/// SQLx cannot parameterize column identifiers, so the name is interpolated.
/// `col` is only ever a value from the fixed `methods` list in
/// [`Db::compute_sort_keys_on`].
fn sort_key_update_sql(col: &str) -> String {
    format!("UPDATE library_books SET {col} = ? WHERE library_id = ? AND book_fingerprint = ?")
}

/// Lightweight row fetched by [`Db::fetch_title_sort_rows`] for binary search.
#[derive(sqlx::FromRow)]
struct TitleSortRow {
    title: String,
    language: String,
    file_path: String,
    sort_title: Option<i64>,
}

impl TitleSortRow {
    fn sort_key(&self) -> Cow<'_, str> {
        let title = alphabetic_title(&self.title, &self.language);
        if title.is_empty() {
            Path::new(&self.file_path)
                .file_stem()
                .map(|stem| stem.to_string_lossy())
                .unwrap_or_default()
        } else {
            Cow::Borrowed(title)
        }
    }
}

/// Lightweight row fetched by [`Db::fetch_author_sort_rows`] for binary search.
#[derive(sqlx::FromRow)]
struct AuthorSortRow {
    authors: Option<String>,
    sort_author: Option<i64>,
}

/// Lightweight row fetched by [`Db::fetch_filepath_sort_rows`] for binary search.
#[derive(sqlx::FromRow)]
struct FilePathSortRow {
    file_path: String,
    sort_filepath: Option<i64>,
}

/// Lightweight row fetched by [`Db::fetch_filename_sort_rows`] for binary search.
#[derive(sqlx::FromRow)]
struct FileNameSortRow {
    file_path: String,
    sort_filename: Option<i64>,
}

impl FileNameSortRow {
    fn sort_key(&self) -> Cow<'_, str> {
        Path::new(&self.file_path)
            .file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default()
    }
}

/// Lightweight row fetched by [`Db::fetch_series_sort_rows`] for binary search.
#[derive(sqlx::FromRow)]
struct SeriesSortRow {
    series: String,
    number: String,
    sort_series: Option<i64>,
}

impl SeriesSortRow {
    fn ranks_need_refresh(rows: &[Self]) -> bool {
        rows.iter().any(|row| row.sort_series.is_none())
            || !rows.is_sorted_by(|a, b| {
                cmp_series((&a.series, &a.number), (&b.series, &b.number)).is_le()
            })
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
struct StoredBookRow {
    fingerprint: Fp,
    title: String,
    subtitle: String,
    year: String,
    language: String,
    publisher: String,
    series: String,
    edition: String,
    volume: String,
    number: String,
    identifier: String,
    file_path: String,
    absolute_path: String,
    file_kind: OptionalFileExtension,
    file_size: i64,
    added_at: UnixTimestamp,
    opened: Option<UnixTimestamp>,
    current_page: Option<i64>,
    pages_count: Option<i64>,
    finished: Option<i64>,
    dithered: Option<i64>,
    zoom_mode: Option<String>,
    scroll_mode: Option<String>,
    page_offset_x: Option<i64>,
    page_offset_y: Option<i64>,
    rotation: Option<i64>,
    cropping_margins_json: Option<String>,
    margin_width: Option<i64>,
    screen_margin_width: Option<i64>,
    font_family: Option<String>,
    font_size: Option<f64>,
    text_align: Option<String>,
    line_height: Option<f64>,
    contrast_exponent: Option<f64>,
    contrast_gray: Option<f64>,
    page_names_json: Option<String>,
    bookmarks_json: Option<String>,
    annotations_json: Option<String>,
    authors: Option<String>,
    categories: Option<String>,
}

#[derive(Clone)]
pub struct Db {
    pool: SqlitePool,
}

impl Db {
    pub fn new(database: &Database) -> Self {
        Self::from_pool(database.pool())
    }

    pub(super) fn from_pool(pool: &SqlitePool) -> Self {
        Self { pool: pool.clone() }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(path = %path, name = %name)))]
    pub async fn register_library(&self, path: &str, name: &str) -> Result<i64, Error> {
        tracing::debug!(path = %path, name = %name, "registering library");

        let now = UnixTimestamp::now();

        let result = sqlx::query!(
            r#"
                        INSERT INTO libraries (path, name, created_at)
                        VALUES (?, ?, ?)
                        "#,
            path,
            name,
            now
        )
        .execute(&self.pool)
        .await?;

        let library_id = result.last_insert_rowid();
        tracing::info!(library_id, path = %path, name = %name, "library registered");
        Ok(library_id)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(path = %path)))]
    pub async fn get_library_by_path(&self, path: &str) -> Result<Option<i64>, Error> {
        tracing::debug!(path = %path, "looking up library by path");

        let id = sqlx::query_scalar!(r#"SELECT id FROM libraries WHERE path = ?"#, path)
            .fetch_optional(&self.pool)
            .await?;

        Ok(id)
    }

    #[inline]
    fn parse_zoom_mode(json: Option<&String>) -> Option<ZoomMode> {
        match json {
            Some(s) => match serde_json::from_str(s) {
                Ok(v) => Some(v),
                Err(e) => {
                    tracing::warn!(error = %e, "failed to parse zoom_mode JSON field");
                    None
                }
            },
            None => None,
        }
    }

    #[inline]
    fn parse_scroll_mode(json: Option<&String>) -> Option<ScrollMode> {
        match json {
            Some(s) => match serde_json::from_str(s) {
                Ok(v) => Some(v),
                Err(e) => {
                    tracing::warn!(error = %e, "failed to parse scroll_mode JSON field");
                    None
                }
            },
            None => None,
        }
    }

    #[inline]
    fn parse_text_align(json: Option<&String>) -> Option<TextAlign> {
        match json {
            Some(s) => match serde_json::from_str(s) {
                Ok(v) => Some(v),
                Err(e) => {
                    tracing::warn!(error = %e, "failed to parse text_align JSON field");
                    None
                }
            },
            None => None,
        }
    }

    #[inline]
    fn parse_cropping_margins(json: Option<&String>) -> Option<CroppingMargins> {
        match json {
            Some(s) => match serde_json::from_str(s) {
                Ok(v) => Some(v),
                Err(e) => {
                    tracing::warn!(error = %e, "failed to parse cropping_margins JSON field");
                    None
                }
            },
            None => None,
        }
    }

    #[inline]
    fn parse_page_names(json: Option<&String>) -> BTreeMap<usize, String> {
        match json {
            Some(s) => match serde_json::from_str(s) {
                Ok(v) => v,
                Err(e) => {
                    tracing::warn!(error = %e, "failed to parse page_names JSON field");
                    BTreeMap::default()
                }
            },
            None => BTreeMap::default(),
        }
    }

    #[inline]
    fn parse_bookmarks(json: Option<&String>) -> BTreeSet<usize> {
        match json {
            Some(s) => match serde_json::from_str(s) {
                Ok(v) => v,
                Err(e) => {
                    tracing::warn!(error = %e, "failed to parse bookmarks JSON field");
                    BTreeSet::default()
                }
            },
            None => BTreeSet::default(),
        }
    }

    #[inline]
    fn parse_annotations(json: Option<&String>) -> Vec<crate::metadata::Annotation> {
        match json {
            Some(s) => match serde_json::from_str(s) {
                Ok(v) => v,
                Err(e) => {
                    tracing::warn!(error = %e, "failed to parse annotations JSON field");
                    Vec::new()
                }
            },
            None => Vec::new(),
        }
    }

    #[inline]
    fn parse_page_offset(x: Option<i64>, y: Option<i64>) -> Option<Point> {
        match (x, y) {
            (Some(x_val), Some(y_val)) => Some(Point::new(x_val as i32, y_val as i32)),
            _ => None,
        }
    }

    #[inline]
    fn extract_authors(authors: Option<String>) -> String {
        authors
            .map(|s| s.split(',').collect::<Vec<_>>().join(", "))
            .unwrap_or_default()
    }

    #[inline]
    fn extract_categories(categories: Option<String>) -> BTreeSet<String> {
        categories
            .unwrap_or_default()
            .split(',')
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect()
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(conn)))]
    async fn fetch_toc_entries_for_book(
        conn: &mut sqlx::SqliteConnection,
        library_id: i64,
        fingerprint: &str,
    ) -> Result<Vec<TocEntryRow>, Error> {
        let rows = sqlx::query_as!(
            TocEntryRow,
            r#"
            SELECT
                te.book_fingerprint,
                te.id                as "id: Uuid7",
                te.parent_id         as "parent_id!: OptionalUuid7",
                te.position,
                te.title,
                te.location_kind,
                te.location_exact,
                te.location_uri
            FROM toc_entries te
            INNER JOIN library_books lb ON lb.book_fingerprint = te.book_fingerprint
            WHERE lb.library_id = ? AND te.book_fingerprint = ?
            ORDER BY te.id ASC
            "#,
            library_id,
            fingerprint,
        )
        .fetch_all(&mut *conn)
        .await?;

        Ok(rows)
    }

    fn stored_book_row_to_info(
        row: StoredBookRow,
        toc: Option<Vec<SimpleTocEntry>>,
    ) -> Result<Info, Error> {
        let fp = row.fingerprint;

        let mut info = Info {
            title: row.title,
            subtitle: row.subtitle,
            author: Self::extract_authors(row.authors),
            year: row.year,
            language: row.language,
            publisher: row.publisher,
            series: row.series,
            edition: row.edition,
            volume: row.volume,
            number: row.number,
            identifier: row.identifier,
            categories: Self::extract_categories(row.categories),
            file: FileInfo {
                path: PathBuf::from(&row.file_path),
                absolute_path: PathBuf::from(&row.absolute_path),
                kind: row.file_kind.into(),
                size: row.file_size as u64,
                mtime: None,
            },
            reader: None,
            reader_info: None,
            toc,
            added: row.added_at.into(),
            fp: Some(fp),
        };

        if let Some(opened_ts) = row.opened {
            let reader_info = ReaderInfo {
                opened: opened_ts.into(),
                current_page: row.current_page.unwrap_or(0) as usize,
                pages_count: row.pages_count.unwrap_or(0) as usize,
                finished: row.finished.unwrap_or(0) == 1,
                dithered: row.dithered.unwrap_or(0) == 1,
                zoom_mode: Self::parse_zoom_mode(row.zoom_mode.as_ref()),
                scroll_mode: Self::parse_scroll_mode(row.scroll_mode.as_ref()),
                page_offset: Self::parse_page_offset(row.page_offset_x, row.page_offset_y),
                rotation: row.rotation.map(|rotation| rotation as i8),
                cropping_margins: Self::parse_cropping_margins(row.cropping_margins_json.as_ref()),
                margin_width: row.margin_width.map(|margin| margin as i32),
                screen_margin_width: row.screen_margin_width.map(|margin| margin as i32),
                font_family: row.font_family,
                font_size: row.font_size.map(|size| size as f32),
                text_align: Self::parse_text_align(row.text_align.as_ref()),
                line_height: row.line_height.map(|height| height as f32),
                contrast_exponent: row.contrast_exponent.map(|contrast| contrast as f32),
                contrast_gray: row.contrast_gray.map(|contrast| contrast as f32),
                page_names: Self::parse_page_names(row.page_names_json.as_ref()),
                bookmarks: Self::parse_bookmarks(row.bookmarks_json.as_ref()),
                annotations: Self::parse_annotations(row.annotations_json.as_ref()),
            };
            info.reader = Some(reader_info.clone());
            info.reader_info = Some(reader_info);
        }

        Ok(info)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(conn, entries), fields(book_fingerprint = %book_fingerprint, parent_id = ?parent_id)))]
    async fn insert_toc_entries(
        conn: &mut sqlx::SqliteConnection,
        book_fingerprint: &str,
        entries: &[SimpleTocEntry],
        parent_id: Option<Uuid7>,
    ) -> Result<(), Error> {
        for (position, entry) in entries.iter().enumerate() {
            let (title, location, children) = match entry {
                SimpleTocEntry::Leaf(t, loc) => (t.as_str(), loc, [].as_slice()),
                SimpleTocEntry::Container(t, loc, ch) => (t.as_str(), loc, ch.as_slice()),
            };

            let (location_kind, location_exact, location_uri) =
                conversion::encode_location(location);
            let pos = position as i64;
            let id = Uuid7::now();
            let parent_id_str = parent_id.as_ref().map(|p| p.to_string());

            sqlx::query!(
                r#"
                INSERT INTO toc_entries (id, book_fingerprint, parent_id, position, title, location_kind, location_exact, location_uri)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?)
                "#,
                id,
                book_fingerprint,
                parent_id_str,
                pos,
                title,
                location_kind,
                location_exact,
                location_uri,
            )
            .execute(&mut *conn)
            .await?;

            if !children.is_empty() {
                Box::pin(Self::insert_toc_entries(
                    conn,
                    book_fingerprint,
                    children,
                    Some(id),
                ))
                .await?;
            }
        }

        Ok(())
    }

    async fn fetch_all_toc_entries(
        conn: &mut sqlx::SqliteConnection,
        library_id: i64,
    ) -> Result<HashMap<String, Vec<TocEntryRow>>, Error> {
        let toc_rows: Vec<TocEntryRow> = sqlx::query_as!(
            TocEntryRow,
            r#"
            SELECT
                te.book_fingerprint,
                te.id                as "id: Uuid7",
                te.parent_id         as "parent_id!: OptionalUuid7",
                te.position,
                te.title,
                te.location_kind,
                te.location_exact,
                te.location_uri
            FROM toc_entries te
            INNER JOIN library_books lb ON lb.book_fingerprint = te.book_fingerprint
            WHERE lb.library_id = ?
            ORDER BY te.book_fingerprint, te.id ASC
            "#,
            library_id
        )
        .fetch_all(&mut *conn)
        .await?;

        let mut map: HashMap<String, Vec<TocEntryRow>> = HashMap::new();

        for row in toc_rows {
            map.entry(row.book_fingerprint.clone())
                .or_default()
                .push(row);
        }

        Ok(map)
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), fields(library_id))
    )]
    pub async fn get_all_books(&self, library_id: i64) -> Result<Vec<Info>, Error> {
        tracing::debug!(library_id, "fetching all books from database");

        let mut conn = self.pool.acquire().await?;
        Self::get_all_books_on(&mut conn, library_id).await
    }

    async fn get_all_books_on(
        conn: &mut sqlx::SqliteConnection,
        library_id: i64,
    ) -> Result<Vec<Info>, Error> {
        let book_rows = sqlx::query!(
            r#"
                SELECT
                    fingerprint as "fingerprint: Fp",
                    title,
                    subtitle,
                    year,
                    language,
                    publisher,
                    series,
                    edition,
                    volume,
                    number,
                    identifier,
                    file_path,
                    absolute_path,
                    file_kind              AS "file_kind!: OptionalFileExtension",
                    file_size,
                    added_at              as "added_at: UnixTimestamp",
                    opened                as "opened?: UnixTimestamp",
                    current_page          as "current_page?: i64",
                    pages_count           as "pages_count?: i64",
                    finished              as "finished?: i64",
                    dithered              as "dithered?: i64",
                    zoom_mode             as "zoom_mode?: String",
                    scroll_mode           as "scroll_mode?: String",
                    page_offset_x         as "page_offset_x?: i64",
                    page_offset_y         as "page_offset_y?: i64",
                    rotation              as "rotation?: i64",
                    cropping_margins_json as "cropping_margins_json?: String",
                    margin_width          as "margin_width?: i64",
                    screen_margin_width   as "screen_margin_width?: i64",
                    font_family           as "font_family?: String",
                    font_size             as "font_size?: f64",
                    text_align            as "text_align?: String",
                    line_height           as "line_height?: f64",
                    contrast_exponent     as "contrast_exponent?: f64",
                    contrast_gray         as "contrast_gray?: f64",
                    page_names_json       as "page_names_json?: String",
                    bookmarks_json        as "bookmarks_json?: String",
                    annotations_json      as "annotations_json?: String",
                    authors               as "authors?: String",
                    categories            as "categories?: String"
                FROM library_books_full_info
                WHERE library_id = ?
                  AND status = 'active'
                  AND file_path != ''
                ORDER BY added_at DESC
                "#,
            library_id
        )
        .fetch_all(&mut *conn)
        .await?;

        let mut toc_by_fingerprint = Self::fetch_all_toc_entries(conn, library_id).await?;

        let mut result = Vec::new();

        for row in book_rows {
            let fp = row.fingerprint;

            let toc = toc_by_fingerprint
                .remove(&fp.to_string())
                .map(|rows| rows_to_toc_entries(&rows))
                .transpose()?;

            let mut info = Info {
                title: row.title,
                subtitle: row.subtitle,
                author: Self::extract_authors(row.authors),
                year: row.year,
                language: row.language,
                publisher: row.publisher,
                series: row.series,
                edition: row.edition,
                volume: row.volume,
                number: row.number,
                identifier: row.identifier,
                categories: Self::extract_categories(row.categories),
                file: FileInfo {
                    path: PathBuf::from(&row.file_path),
                    absolute_path: PathBuf::from(&row.absolute_path),
                    kind: row.file_kind.into(),
                    size: row.file_size as u64,
                    mtime: None,
                },
                reader: None,
                reader_info: None,
                toc,
                added: row.added_at.into(),
                fp: Some(fp),
            };
            if let Some(opened_ts) = row.opened {
                let reader_info = ReaderInfo {
                    opened: opened_ts.into(),
                    current_page: row.current_page.unwrap_or(0) as usize,
                    pages_count: row.pages_count.unwrap_or(0) as usize,
                    finished: row.finished.unwrap_or(0) == 1,
                    dithered: row.dithered.unwrap_or(0) == 1,
                    zoom_mode: Self::parse_zoom_mode(row.zoom_mode.as_ref()),
                    scroll_mode: Self::parse_scroll_mode(row.scroll_mode.as_ref()),
                    page_offset: Self::parse_page_offset(row.page_offset_x, row.page_offset_y),
                    rotation: row.rotation.map(|r| r as i8),
                    cropping_margins: Self::parse_cropping_margins(
                        row.cropping_margins_json.as_ref(),
                    ),
                    margin_width: row.margin_width.map(|m| m as i32),
                    screen_margin_width: row.screen_margin_width.map(|m| m as i32),
                    font_family: row.font_family.clone(),
                    font_size: row.font_size.map(|f| f as f32),
                    text_align: Self::parse_text_align(row.text_align.as_ref()),
                    line_height: row.line_height.map(|l| l as f32),
                    contrast_exponent: row.contrast_exponent.map(|c| c as f32),
                    contrast_gray: row.contrast_gray.map(|c| c as f32),
                    page_names: Self::parse_page_names(row.page_names_json.as_ref()),
                    bookmarks: Self::parse_bookmarks(row.bookmarks_json.as_ref()),
                    annotations: Self::parse_annotations(row.annotations_json.as_ref()),
                };
                info.reader = Some(reader_info.clone());
                info.reader_info = Some(reader_info);
            }

            result.push(info);
        }

        tracing::debug!(library_id, count = result.len(), "fetched all books");
        Ok(result)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, path), fields(library_id, path = %path.display())))]
    pub async fn get_book_by_path(
        &self,
        library_id: i64,
        path: &Path,
    ) -> Result<Option<Info>, Error> {
        let path = path.to_string_lossy().into_owned();

        let row = sqlx::query_as!(
            StoredBookRow,
            r#"
                SELECT
                    fingerprint as "fingerprint: Fp",
                    title,
                    subtitle,
                    year,
                    language,
                    publisher,
                    series,
                    edition,
                    volume,
                    number,
                    identifier,
                    file_path,
                    absolute_path,
                    file_kind              AS "file_kind!: OptionalFileExtension",
                    file_size,
                    added_at              as "added_at: UnixTimestamp",
                    opened                as "opened?: UnixTimestamp",
                    current_page          as "current_page?: i64",
                    pages_count           as "pages_count?: i64",
                    finished              as "finished?: i64",
                    dithered              as "dithered?: i64",
                    zoom_mode             as "zoom_mode?: String",
                    scroll_mode           as "scroll_mode?: String",
                    page_offset_x         as "page_offset_x?: i64",
                    page_offset_y         as "page_offset_y?: i64",
                    rotation              as "rotation?: i64",
                    cropping_margins_json as "cropping_margins_json?: String",
                    margin_width          as "margin_width?: i64",
                    screen_margin_width   as "screen_margin_width?: i64",
                    font_family           as "font_family?: String",
                    font_size             as "font_size?: f64",
                    text_align            as "text_align?: String",
                    line_height           as "line_height?: f64",
                    contrast_exponent     as "contrast_exponent?: f64",
                    contrast_gray         as "contrast_gray?: f64",
                    page_names_json       as "page_names_json?: String",
                    bookmarks_json        as "bookmarks_json?: String",
                    annotations_json      as "annotations_json?: String",
                    authors               as "authors?: String",
                    categories            as "categories?: String"
                FROM library_books_full_info
                WHERE library_id = ? AND file_path = ?
                  AND status = 'active'
                LIMIT 1
                "#,
            library_id,
            path,
        )
        .fetch_optional(&self.pool)
        .await?;

        let Some(row) = row else {
            return Ok(None);
        };

        let mut conn = self.pool.acquire().await?;
        let toc_rows =
            Self::fetch_toc_entries_for_book(&mut conn, library_id, &row.fingerprint.to_string())
                .await?;
        let toc = (!toc_rows.is_empty())
            .then(|| rows_to_toc_entries(&toc_rows))
            .transpose()?;

        Self::stored_book_row_to_info(row, toc).map(Some)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(library_id, fp = %fp)))]
    pub async fn get_book_by_fingerprint(
        &self,
        library_id: i64,
        fp: Fp,
    ) -> Result<Option<Info>, Error> {
        let fingerprint = fp.to_string();

        let row = sqlx::query_as!(
            StoredBookRow,
            r#"
                SELECT
                    fingerprint as "fingerprint: Fp",
                    title,
                    subtitle,
                    year,
                    language,
                    publisher,
                    series,
                    edition,
                    volume,
                    number,
                    identifier,
                    file_path,
                    absolute_path,
                    file_kind              AS "file_kind!: OptionalFileExtension",
                    file_size,
                    added_at              as "added_at: UnixTimestamp",
                    opened                as "opened?: UnixTimestamp",
                    current_page          as "current_page?: i64",
                    pages_count           as "pages_count?: i64",
                    finished              as "finished?: i64",
                    dithered              as "dithered?: i64",
                    zoom_mode             as "zoom_mode?: String",
                    scroll_mode           as "scroll_mode?: String",
                    page_offset_x         as "page_offset_x?: i64",
                    page_offset_y         as "page_offset_y?: i64",
                    rotation              as "rotation?: i64",
                    cropping_margins_json as "cropping_margins_json?: String",
                    margin_width          as "margin_width?: i64",
                    screen_margin_width   as "screen_margin_width?: i64",
                    font_family           as "font_family?: String",
                    font_size             as "font_size?: f64",
                    text_align            as "text_align?: String",
                    line_height           as "line_height?: f64",
                    contrast_exponent     as "contrast_exponent?: f64",
                    contrast_gray         as "contrast_gray?: f64",
                    page_names_json       as "page_names_json?: String",
                    bookmarks_json        as "bookmarks_json?: String",
                    annotations_json      as "annotations_json?: String",
                    authors               as "authors?: String",
                    categories            as "categories?: String"
                FROM library_books_full_info
                WHERE library_id = ? AND fingerprint = ?
                  AND status = 'active'
                LIMIT 1
                "#,
            library_id,
            fingerprint,
        )
        .fetch_optional(&self.pool)
        .await?;

        let Some(row) = row else {
            return Ok(None);
        };

        let mut conn = self.pool.acquire().await?;
        let toc_rows =
            Self::fetch_toc_entries_for_book(&mut conn, library_id, &row.fingerprint.to_string())
                .await?;
        let toc = (!toc_rows.is_empty())
            .then(|| rows_to_toc_entries(&toc_rows))
            .transpose()?;

        Self::stored_book_row_to_info(row, toc).map(Some)
    }

    /// Fetches complete `Info` for multiple fingerprints in a single library using one
    /// pooled connection. Missing fingerprints are silently skipped.
    ///
    /// Reads `library_books_full_info` without a status filter so import
    /// relocation can copy metadata for `pending_discovery` stubs before the
    /// old fingerprint is removed. Shelf queries must filter `status = 'active'`.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, fps), fields(library_id, count = fps.len())))]
    pub async fn batch_get_books_by_fingerprints(
        &self,
        library_id: i64,
        fps: &[Fp],
    ) -> Result<FxHashMap<Fp, Info>, Error> {
        if fps.is_empty() {
            return Ok(FxHashMap::default());
        }

        tracing::debug!(
            library_id,
            count = fps.len(),
            "batch fetching books by fingerprints"
        );

        let mut result = FxHashMap::default();
        let mut conn = self.pool.acquire().await?;

        for fp in fps {
            let fingerprint = fp.to_string();

            let row = sqlx::query_as!(
                StoredBookRow,
                r#"
                    SELECT
                        fingerprint as "fingerprint: Fp",
                        title,
                        subtitle,
                        year,
                        language,
                        publisher,
                        series,
                        edition,
                        volume,
                        number,
                        identifier,
                        file_path,
                        absolute_path,
                        file_kind              AS "file_kind!: OptionalFileExtension",
                        file_size,
                        added_at              as "added_at: UnixTimestamp",
                        opened                as "opened?: UnixTimestamp",
                        current_page          as "current_page?: i64",
                        pages_count           as "pages_count?: i64",
                        finished              as "finished?: i64",
                        dithered              as "dithered?: i64",
                        zoom_mode             as "zoom_mode?: String",
                        scroll_mode           as "scroll_mode?: String",
                        page_offset_x         as "page_offset_x?: i64",
                        page_offset_y         as "page_offset_y?: i64",
                        rotation              as "rotation?: i64",
                        cropping_margins_json as "cropping_margins_json?: String",
                        margin_width          as "margin_width?: i64",
                        screen_margin_width   as "screen_margin_width?: i64",
                        font_family           as "font_family?: String",
                        font_size             as "font_size?: f64",
                        text_align            as "text_align?: String",
                        line_height           as "line_height?: f64",
                        contrast_exponent     as "contrast_exponent?: f64",
                        contrast_gray         as "contrast_gray?: f64",
                        page_names_json       as "page_names_json?: String",
                        bookmarks_json        as "bookmarks_json?: String",
                        annotations_json      as "annotations_json?: String",
                        authors               as "authors?: String",
                        categories            as "categories?: String"
                    FROM library_books_full_info
                    WHERE library_id = ? AND fingerprint = ?
                    LIMIT 1
                    "#,
                library_id,
                fingerprint,
            )
            .fetch_optional(&mut *conn)
            .await?;

            let Some(row) = row else {
                continue;
            };

            let toc_rows = Self::fetch_toc_entries_for_book(
                &mut conn,
                library_id,
                &row.fingerprint.to_string(),
            )
            .await?;
            let toc = (!toc_rows.is_empty())
                .then(|| rows_to_toc_entries(&toc_rows))
                .transpose()?;

            match Self::stored_book_row_to_info(row, toc) {
                Ok(info) => {
                    result.insert(*fp, info);
                }
                Err(error) => {
                    tracing::warn!(
                        fingerprint = %fp,
                        error = %error,
                        "skipping book row during batch fingerprint lookup"
                    );
                }
            }
        }

        Ok(result)
    }

    /// Counts shelf-visible books so empty-library and trash UI match `get_all_books`.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), fields(library_id))
    )]
    pub async fn count_books(&self, library_id: i64) -> Result<usize, Error> {
        let count: i64 = sqlx::query_scalar!(
            r#"
                SELECT COUNT(*) AS "count!: i64"
                FROM library_books lb
                INNER JOIN books b ON b.fingerprint = lb.book_fingerprint
                WHERE lb.library_id = ?
                  AND b.status = 'active'
                  AND lb.file_path != ''
                "#,
            library_id,
        )
        .fetch_one(&self.pool)
        .await?;

        Ok(count as usize)
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, prefix), fields(library_id))
    )]
    pub async fn list_books_under_prefix(
        &self,
        library_id: i64,
        prefix: &Path,
    ) -> Result<Vec<Info>, Error> {
        let prefix =
            (!prefix.as_os_str().is_empty()).then(|| prefix.to_string_lossy().into_owned());

        let rows: Vec<StoredBookRow> = sqlx::query_as!(
            StoredBookRow,
            r#"
                SELECT
                    fingerprint as "fingerprint: Fp",
                    title,
                    subtitle,
                    year,
                    language,
                    publisher,
                    series,
                    edition,
                    volume,
                    number,
                    identifier,
                    file_path,
                    absolute_path,
                    file_kind              AS "file_kind!: OptionalFileExtension",
                    file_size,
                    added_at              as "added_at: UnixTimestamp",
                    opened                as "opened?: UnixTimestamp",
                    current_page          as "current_page?: i64",
                    pages_count           as "pages_count?: i64",
                    finished              as "finished?: i64",
                    dithered              as "dithered?: i64",
                    zoom_mode             as "zoom_mode?: String",
                    scroll_mode           as "scroll_mode?: String",
                    page_offset_x         as "page_offset_x?: i64",
                    page_offset_y         as "page_offset_y?: i64",
                    rotation              as "rotation?: i64",
                    cropping_margins_json as "cropping_margins_json?: String",
                    margin_width          as "margin_width?: i64",
                    screen_margin_width   as "screen_margin_width?: i64",
                    font_family           as "font_family?: String",
                    font_size             as "font_size?: f64",
                    text_align            as "text_align?: String",
                    line_height           as "line_height?: f64",
                    contrast_exponent     as "contrast_exponent?: f64",
                    contrast_gray         as "contrast_gray?: f64",
                    page_names_json       as "page_names_json?: String",
                    bookmarks_json        as "bookmarks_json?: String",
                    annotations_json      as "annotations_json?: String",
                    authors               as "authors?: String",
                    categories            as "categories?: String"
                FROM library_books_full_info
                WHERE library_id = ?1
                  AND status = 'active'
                  AND file_path != ''
                  AND (?2 IS NULL OR file_path = ?2 OR file_path LIKE (?2 || '/%'))
                "#,
            library_id,
            prefix,
        )
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter()
            .map(|row| Self::stored_book_row_to_info(row, None))
            .collect()
    }

    pub async fn most_recently_opened_reading_book(
        &self,
        library_id: i64,
    ) -> Result<Option<Info>, Error> {
        let row: Option<StoredBookRow> = sqlx::query_as!(
            StoredBookRow,
            r#"
                SELECT
                    fingerprint as "fingerprint: Fp",
                    title,
                    subtitle,
                    year,
                    language,
                    publisher,
                    series,
                    edition,
                    volume,
                    number,
                    identifier,
                    file_path,
                    absolute_path,
                    file_kind              AS "file_kind!: OptionalFileExtension",
                    file_size,
                    added_at              as "added_at: UnixTimestamp",
                    opened                as "opened?: UnixTimestamp",
                    current_page          as "current_page?: i64",
                    pages_count           as "pages_count?: i64",
                    finished              as "finished?: i64",
                    dithered              as "dithered?: i64",
                    zoom_mode             as "zoom_mode?: String",
                    scroll_mode           as "scroll_mode?: String",
                    page_offset_x         as "page_offset_x?: i64",
                    page_offset_y         as "page_offset_y?: i64",
                    rotation              as "rotation?: i64",
                    cropping_margins_json as "cropping_margins_json?: String",
                    margin_width          as "margin_width?: i64",
                    screen_margin_width   as "screen_margin_width?: i64",
                    font_family           as "font_family?: String",
                    font_size             as "font_size?: f64",
                    text_align            as "text_align?: String",
                    line_height           as "line_height?: f64",
                    contrast_exponent     as "contrast_exponent?: f64",
                    contrast_gray         as "contrast_gray?: f64",
                    page_names_json       as "page_names_json?: String",
                    bookmarks_json        as "bookmarks_json?: String",
                    annotations_json      as "annotations_json?: String",
                    authors               as "authors?: String",
                    categories            as "categories?: String"
                FROM library_books_full_info
                WHERE library_id = ?1
                  AND status = 'active'
                  AND finished = 0
                  AND opened IS NOT NULL
                ORDER BY opened DESC
                LIMIT 1
                "#,
            library_id,
        )
        .fetch_optional(&self.pool)
        .await?;

        row.map(|r| Self::stored_book_row_to_info(r, None))
            .transpose()
    }

    /// Recomputes sort ranks for all books in a library and writes them to the
    /// five pre-computed sort columns (`sort_title`, `sort_author`,
    /// `sort_filepath`, `sort_filename`, `sort_series`).
    ///
    /// # Sparse rank scheme
    ///
    /// Ranks are stored as **multiples of 1000** rather than consecutive
    /// integers (1 → 1 000, 2 → 2 000, …). The gaps allow a single newly
    /// added book to be inserted cheaply via [`Self::insert_sort_rank`]:
    /// instead of shifting every book above the insertion point, the new book
    /// is assigned the midpoint between its two neighbours — a single UPDATE.
    ///
    /// A full recompute is only needed after bulk changes (i.e. after
    /// `import()`). It also restores uniform gaps whenever they have been
    /// partially exhausted by many consecutive single-book insertions.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub async fn compute_sort_keys(&self, library_id: i64) -> Result<(), Error> {
        let mut tx = self.pool.begin().await?;
        Self::compute_sort_keys_on(&mut tx, library_id).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn compute_sort_keys_on(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        library_id: i64,
    ) -> Result<(), Error> {
        let books = Self::get_all_books_on(tx, library_id).await?;
        if books.is_empty() {
            return Ok(());
        }

        let methods: &[(SortMethod, &str)] = &[
            (SortMethod::Title, "sort_title"),
            (SortMethod::Author, "sort_author"),
            (SortMethod::FilePath, "sort_filepath"),
            (SortMethod::FileName, "sort_filename"),
            (SortMethod::Series, "sort_series"),
        ];

        for (method, col) in methods {
            let mut order: Vec<usize> = (0..books.len()).collect();
            order.sort_by(|left, right| sorter(*method)(&books[*left], &books[*right]));

            let sql = sort_key_update_sql(col);
            for (rank, index) in order.iter().enumerate() {
                let info = &books[*index];
                let fp = info.fp.map(|f| f.to_string()).unwrap_or_default();
                let rank = (rank as i64 + 1) * SORT_RANK_STRIDE;
                sqlx::query(AssertSqlSafe(sql.as_str()))
                    .bind(rank)
                    .bind(library_id)
                    .bind(&fp)
                    .execute(&mut **tx)
                    .await?;
            }
        }

        Ok(())
    }

    /// Inserts sort ranks for a single newly-added book without recomputing
    /// ranks for the entire library.
    ///
    /// # How it works
    ///
    /// Because [`Self::compute_sort_keys`] stores ranks as multiples of
    /// [`SORT_RANK_STRIDE`] (1 000), there is always a gap between adjacent
    /// books. For each sort column this method:
    ///
    /// 1. Fetches only the two lightweight fields needed to compare the new
    ///    book's sort key — e.g. `(book_fingerprint, title, sort_title)` for
    ///    the title column — ordered by the existing rank. No full `Info` load
    ///    is required.
    /// 2. Binary-searches the sorted list to find the insertion position using
    ///    the same comparator as `sorter(method)`.
    /// 3. Assigns the midpoint between the two neighbouring ranks to the new
    ///    book (e.g. between rank 3 000 and 4 000 → 3 500).
    ///
    /// If any column has exhausted its gaps (two neighbours whose ranks differ
    /// by at most 1), it falls back to a full [`Self::compute_sort_keys`]
    /// recompute to restore uniform gaps for that library.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, info)))]
    pub async fn insert_sort_rank(
        &self,
        library_id: i64,
        fp: Fp,
        info: &Info,
    ) -> Result<(), Error> {
        let fp_str = fp.to_string();
        let needs_full_recompute = self.try_insert_sort_rank(library_id, &fp_str, info).await?;

        if needs_full_recompute {
            tracing::debug!(
                library_id,
                "no valid insertion rank, falling back to full recompute"
            );
            self.compute_sort_keys(library_id).await?;
        }

        Ok(())
    }

    /// Attempts to insert sort ranks for a single book by midpoint assignment.
    ///
    /// Returns `true` if a rank cannot be inserted into an existing ordered
    /// gap, `false` if all ranks were assigned successfully.
    async fn try_insert_sort_rank(
        &self,
        library_id: i64,
        fp_str: &str,
        info: &Info,
    ) -> Result<bool, Error> {
        let title_rank = self.resolve_title_rank(library_id, fp_str, info).await?;
        let author_rank = self.resolve_author_rank(library_id, fp_str, info).await?;
        let filepath_rank = self.resolve_filepath_rank(library_id, fp_str, info).await?;
        let filename_rank = self.resolve_filename_rank(library_id, fp_str, info).await?;
        let series_rank = self.resolve_series_rank(library_id, fp_str, info).await?;

        if [
            title_rank,
            author_rank,
            filepath_rank,
            filename_rank,
            series_rank,
        ]
        .iter()
        .any(|r| r.is_none())
        {
            return Ok(true);
        }

        let mut tx = self.pool.begin().await?;

        sqlx::query!(
            "UPDATE library_books SET sort_title = ? WHERE library_id = ? AND book_fingerprint = ?",
            title_rank,
            library_id,
            fp_str
        )
        .execute(&mut *tx)
        .await?;

        sqlx::query!(
                "UPDATE library_books SET sort_author = ? WHERE library_id = ? AND book_fingerprint = ?",
                author_rank, library_id, fp_str
            )
            .execute(&mut *tx)
            .await?;

        sqlx::query!(
                "UPDATE library_books SET sort_filepath = ? WHERE library_id = ? AND book_fingerprint = ?",
                filepath_rank, library_id, fp_str
            )
            .execute(&mut *tx)
            .await?;

        sqlx::query!(
                "UPDATE library_books SET sort_filename = ? WHERE library_id = ? AND book_fingerprint = ?",
                filename_rank, library_id, fp_str
            )
            .execute(&mut *tx)
            .await?;

        sqlx::query!(
                "UPDATE library_books SET sort_series = ? WHERE library_id = ? AND book_fingerprint = ?",
                series_rank, library_id, fp_str
            )
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;
        Ok(false)
    }

    async fn resolve_title_rank(
        &self,
        library_id: i64,
        fp_str: &str,
        info: &Info,
    ) -> Result<Option<i64>, Error> {
        let key = {
            let t = info.alphabetic_title();
            if t.is_empty() {
                info.file_stem().unwrap_or_default()
            } else {
                t.to_string()
            }
        };
        let rows = self.fetch_title_sort_rows(library_id, fp_str).await?;
        let pos = rows.partition_point(|row| natural_cmp(&row.sort_key(), &key).is_lt());
        Ok(midpoint_rank(
            &rows.iter().map(|r| r.sort_title).collect::<Vec<_>>(),
            pos,
        ))
    }

    async fn resolve_author_rank(
        &self,
        library_id: i64,
        fp_str: &str,
        info: &Info,
    ) -> Result<Option<i64>, Error> {
        let key = info.alphabetic_author().to_string();
        let rows = self.fetch_author_sort_rows(library_id, fp_str).await?;
        let pos = rows.partition_point(|row| {
            alphabetic_author(row.authors.as_deref().unwrap_or_default()) < key.as_str()
        });
        Ok(midpoint_rank(
            &rows.iter().map(|r| r.sort_author).collect::<Vec<_>>(),
            pos,
        ))
    }

    async fn resolve_filepath_rank(
        &self,
        library_id: i64,
        fp_str: &str,
        info: &Info,
    ) -> Result<Option<i64>, Error> {
        let key = info.file.path.to_string_lossy().into_owned();
        let rows = self.fetch_filepath_sort_rows(library_id, fp_str).await?;
        let pos = rows.partition_point(|row| {
            matches!(natural_cmp(&row.file_path, &key), std::cmp::Ordering::Less)
        });
        Ok(midpoint_rank(
            &rows.iter().map(|r| r.sort_filepath).collect::<Vec<_>>(),
            pos,
        ))
    }

    async fn resolve_filename_rank(
        &self,
        library_id: i64,
        fp_str: &str,
        info: &Info,
    ) -> Result<Option<i64>, Error> {
        let key = info
            .file
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let rows = self.fetch_filename_sort_rows(library_id, fp_str).await?;
        let pos = rows.partition_point(|row| natural_cmp(&row.sort_key(), &key).is_lt());
        Ok(midpoint_rank(
            &rows.iter().map(|r| r.sort_filename).collect::<Vec<_>>(),
            pos,
        ))
    }

    async fn resolve_series_rank(
        &self,
        library_id: i64,
        fp_str: &str,
        info: &Info,
    ) -> Result<Option<i64>, Error> {
        let rows = self.fetch_series_sort_rows(library_id, fp_str).await?;
        let pos = rows.partition_point(|row| {
            cmp_series((&row.series, &row.number), (&info.series, &info.number)).is_lt()
        });
        Ok(midpoint_rank(
            &rows.iter().map(|r| r.sort_series).collect::<Vec<_>>(),
            pos,
        ))
    }

    pub(super) async fn series_ranks_need_refresh(&self, library_id: i64) -> Result<bool, Error> {
        let rows = self.fetch_series_sort_rows(library_id, "").await?;
        Ok(SeriesSortRow::ranks_need_refresh(&rows))
    }

    pub(super) async fn natural_ranks_need_refresh(&self, library_id: i64) -> Result<bool, Error> {
        let titles = self.fetch_title_sort_rows(library_id, "").await?;
        if !titles.is_sorted_by(|a, b| natural_cmp(&a.sort_key(), &b.sort_key()).is_le()) {
            return Ok(true);
        }
        let paths = self.fetch_filepath_sort_rows(library_id, "").await?;
        if !paths.is_sorted_by(|a, b| natural_cmp(&a.file_path, &b.file_path).is_le()) {
            return Ok(true);
        }
        let names = self.fetch_filename_sort_rows(library_id, "").await?;
        Ok(!names.is_sorted_by(|a, b| natural_cmp(&a.sort_key(), &b.sort_key()).is_le()))
    }

    async fn fetch_title_sort_rows(
        &self,
        library_id: i64,
        fp_str: &str,
    ) -> Result<Vec<TitleSortRow>, Error> {
        sqlx::query_as!(
            TitleSortRow,
            r#"
                SELECT title, language, file_path, sort_title as "sort_title?: i64"
                FROM library_books_full_info
                WHERE library_id = ? AND fingerprint != ?
                  AND status = 'active'
                ORDER BY sort_title ASC NULLS LAST
                "#,
            library_id,
            fp_str,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(Into::into)
    }

    async fn fetch_author_sort_rows(
        &self,
        library_id: i64,
        fp_str: &str,
    ) -> Result<Vec<AuthorSortRow>, Error> {
        sqlx::query_as!(
            AuthorSortRow,
            r#"
                SELECT authors as "authors?: String", sort_author as "sort_author?: i64"
                FROM library_books_full_info
                WHERE library_id = ? AND fingerprint != ?
                  AND status = 'active'
                ORDER BY sort_author ASC NULLS LAST
                "#,
            library_id,
            fp_str,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(Into::into)
    }

    async fn fetch_filepath_sort_rows(
        &self,
        library_id: i64,
        fp_str: &str,
    ) -> Result<Vec<FilePathSortRow>, Error> {
        sqlx::query_as!(
            FilePathSortRow,
            r#"
                SELECT file_path, sort_filepath as "sort_filepath?: i64"
                FROM library_books_full_info
                WHERE library_id = ? AND fingerprint != ?
                  AND status = 'active'
                ORDER BY sort_filepath ASC NULLS LAST
                "#,
            library_id,
            fp_str,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(Into::into)
    }

    async fn fetch_filename_sort_rows(
        &self,
        library_id: i64,
        fp_str: &str,
    ) -> Result<Vec<FileNameSortRow>, Error> {
        sqlx::query_as!(
            FileNameSortRow,
            r#"
                SELECT file_path, sort_filename as "sort_filename?: i64"
                FROM library_books_full_info
                WHERE library_id = ? AND fingerprint != ?
                  AND status = 'active'
                ORDER BY sort_filename ASC NULLS LAST
                "#,
            library_id,
            fp_str,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(Into::into)
    }

    async fn fetch_series_sort_rows(
        &self,
        library_id: i64,
        fp_str: &str,
    ) -> Result<Vec<SeriesSortRow>, Error> {
        sqlx::query_as!(
            SeriesSortRow,
            r#"
                SELECT series, number, sort_series as "sort_series?: i64"
                FROM library_books_full_info
                WHERE library_id = ? AND fingerprint != ?
                  AND status = 'active'
                ORDER BY sort_series ASC NULLS LAST
                "#,
            library_id,
            fp_str,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(Into::into)
    }

    /// Returns a page of books under `prefix`, sorted by `sort_method`, along
    /// with the total number of matching books.
    ///
    /// Shelf-visible listings exclude rows whose `file_path` is empty (see also
    /// [`get_all_books`](Self::get_all_books) and [`count_books`](Self::count_books)).
    ///
    /// Uses untyped `sqlx::query_as` so the `ORDER BY` column can be selected
    /// dynamically.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self)))]
    pub async fn page_books(
        &self,
        library_id: i64,
        prefix: &Path,
        sort_method: SortMethod,
        reverse: bool,
        limit: i64,
        offset: i64,
    ) -> Result<(Vec<Info>, i64), Error> {
        let prefix_str =
            (!prefix.as_os_str().is_empty()).then(|| prefix.to_string_lossy().into_owned());

        let dir = if reverse { "DESC" } else { "ASC" };
        let order_expr = match sort_method {
            SortMethod::Title => format!("sort_title {dir}"),
            SortMethod::Author => format!("sort_author {dir}"),
            SortMethod::FilePath => format!("sort_filepath {dir}"),
            SortMethod::FileName => format!("sort_filename {dir}"),
            SortMethod::Series => format!("sort_series {dir}"),
            // Status: Finished(0) < New(1) < Reading(2), tiebreak by most-recently used.
            // The COALESCE falls back to added_at for New books that have no opened timestamp.
            SortMethod::Status => format!(
                "CASE WHEN finished = 1 THEN 0 WHEN finished = 0 THEN 2 ELSE 1 END {dir}, \
                 COALESCE(opened, added_at) {dir}"
            ),
            // Progress: Finished(0) < New(1) < Reading(progress fraction 0→1).
            SortMethod::Progress => format!(
                "CASE WHEN finished = 1 THEN 0 WHEN finished IS NULL THEN 1 ELSE 2 END {dir}, \
                 CASE WHEN finished = 0 \
                      THEN CAST(current_page AS REAL) / CAST(NULLIF(pages_count, 0) AS REAL) \
                      ELSE NULL END {dir}"
            ),
            SortMethod::Opened => format!("opened {dir}"),
            SortMethod::Added => format!("added_at {dir}"),
            SortMethod::Year => format!("year {dir}"),
            SortMethod::Size => format!("file_size {dir}"),
            SortMethod::Kind => format!("file_kind {dir}"),
            SortMethod::Pages => format!("pages_count {dir}"),
        };

        let data_sql = format!(
            r#"
            SELECT
                fingerprint,
                title,
                subtitle,
                year,
                language,
                publisher,
                series,
                edition,
                volume,
                number,
                identifier,
                file_path,
                absolute_path,
                file_kind,
                file_size,
                added_at,
                opened,
                current_page,
                pages_count,
                finished,
                dithered,
                zoom_mode,
                scroll_mode,
                page_offset_x,
                page_offset_y,
                rotation,
                cropping_margins_json,
                margin_width,
                screen_margin_width,
                font_family,
                font_size,
                text_align,
                line_height,
                contrast_exponent,
                contrast_gray,
                page_names_json,
                bookmarks_json,
                annotations_json,
                authors,
                categories
            FROM library_books_full_info
            WHERE library_id = ?
              AND status = 'active'
              AND file_path != ''
              AND (? IS NULL OR file_path = ? OR file_path LIKE (? || '/%'))
            ORDER BY {order_expr}
            LIMIT ? OFFSET ?
            "#
        );

        let total: i64 = sqlx::query_scalar!(
            r#"
                SELECT COUNT(*)
                FROM library_books_full_info
                WHERE library_id = ?
                  AND status = 'active'
                  AND file_path != ''
                  AND (? IS NULL OR file_path = ? OR file_path LIKE (? || '/%'))
                "#,
            library_id,
            prefix_str,
            prefix_str,
            prefix_str,
        )
        .fetch_one(&self.pool)
        .await?;

        let rows: Vec<StoredBookRow> = sqlx::query_as(AssertSqlSafe(data_sql.as_str()))
            .bind(library_id)
            .bind(&prefix_str)
            .bind(&prefix_str)
            .bind(&prefix_str)
            .bind(limit)
            .bind(offset)
            .fetch_all(&self.pool)
            .await?;

        let books: Result<Vec<Info>, Error> = rows
            .into_iter()
            .map(|row| Self::stored_book_row_to_info(row, None))
            .collect();

        Ok((books?, total))
    }

    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, prefix), fields(library_id))
    )]
    pub async fn list_directories_under_prefix(
        &self,
        library_id: i64,
        prefix: &Path,
    ) -> Result<BTreeSet<PathBuf>, Error> {
        let prefix =
            (!prefix.as_os_str().is_empty()).then(|| prefix.to_string_lossy().into_owned());

        let children: Vec<String> = match prefix.as_deref() {
                Some(prefix) => {
                    sqlx::query_scalar!(
                        r#"
                        SELECT DISTINCT
                            substr(
                                substr(lb.file_path, length(?2) + 2),
                                1,
                                instr(substr(lb.file_path, length(?2) + 2), '/') - 1
                            ) AS "child!: String"
                        FROM library_books lb
                        INNER JOIN books b ON b.fingerprint = lb.book_fingerprint
                        WHERE lb.library_id = ?1
                          AND b.status = 'active'
                          AND lb.file_path LIKE (?2 || '/%/%')
                        "#,
                        library_id,
                        prefix,
                    )
                    .fetch_all(&self.pool)
                    .await?
                }
                None => {
                    sqlx::query_scalar!(
                        r#"
                        SELECT DISTINCT
                            substr(lb.file_path, 1, instr(lb.file_path, '/') - 1) AS "child!: String"
                        FROM library_books lb
                        INNER JOIN books b ON b.fingerprint = lb.book_fingerprint
                        WHERE lb.library_id = ?1
                          AND b.status = 'active'
                          AND lb.file_path LIKE '%/%'
                        "#,
                        library_id,
                    )
                    .fetch_all(&self.pool)
                    .await?
                }
            };

        Ok(children
            .into_iter()
            .map(|child| PathBuf::from(&child))
            .collect())
    }

    /// Returns the lifecycle status for a fingerprint, if a `books` row exists.
    pub(crate) async fn book_status(&self, fp: Fp) -> Result<Option<BookStatus>, Error> {
        let fp_str = fp.to_string();
        sqlx::query_scalar!(
            r#"
                SELECT status AS "status: BookStatus"
                FROM books
                WHERE fingerprint = ?
                "#,
            fp_str,
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(Into::into)
    }

    /// Status of every row in `books`, including those not linked to a given library.
    pub(crate) async fn all_book_statuses(&self) -> Result<FxHashMap<Fp, BookStatus>, Error> {
        let rows = sqlx::query!(
            r#"
                SELECT fingerprint AS "fingerprint!: Fp",
                       status AS "status!: BookStatus"
                FROM books
                "#,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|row| (row.fingerprint, row.status))
            .collect())
    }

    async fn insert_books_row(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        book_row: &models::BookRow,
        status: BookStatus,
    ) -> Result<(), Error> {
        sqlx::query!(
            r#"
            INSERT INTO books (
                fingerprint, title, subtitle, year, language, publisher,
                series, edition, volume, number, identifier,
                file_kind, file_size, added_at, status
            ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
            book_row.fingerprint,
            book_row.title,
            book_row.subtitle,
            book_row.year,
            book_row.language,
            book_row.publisher,
            book_row.series,
            book_row.edition,
            book_row.volume,
            book_row.number,
            book_row.identifier,
            book_row.file_kind,
            book_row.file_size,
            book_row.added_at,
            status,
        )
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    /// Inserts a `library_books` membership or refreshes its path and scan cache.
    ///
    /// Matches `PRIMARY KEY (library_id, book_fingerprint)`. `added_to_library_at`
    /// is written only when the row is new.
    async fn upsert_library_book(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        library_id: i64,
        fp_str: &str,
        book_row: &models::BookRow,
        info: &Info,
    ) -> Result<(), Error> {
        let file_size = info.file.size as i64;
        sqlx::query!(
            r#"
            INSERT INTO library_books (
                library_id, book_fingerprint, added_to_library_at,
                file_path, absolute_path, mtime, file_size
            )
            VALUES (?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(library_id, book_fingerprint) DO UPDATE SET
                file_path = excluded.file_path,
                absolute_path = excluded.absolute_path,
                mtime = excluded.mtime,
                file_size = excluded.file_size
            "#,
            library_id,
            fp_str,
            book_row.added_at,
            book_row.file_path,
            book_row.absolute_path,
            info.file.mtime,
            file_size,
        )
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    /// Links an existing `books` row into a library and upserts author/category
    /// (and optional reading-state) side tables. Does not modify `books`.
    async fn attach_book_to_library(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        library_id: i64,
        fp: Fp,
        info: &Info,
        book_row: &models::BookRow,
    ) -> Result<(), Error> {
        let fp_str = book_row.fingerprint.as_str();
        Self::upsert_library_book(tx, library_id, fp_str, book_row, info).await?;

        let authors = extract_authors(&info.author);
        for (position, author_name) in authors.iter().enumerate() {
            sqlx::query!(
                r#"INSERT OR IGNORE INTO authors (name) VALUES (?)"#,
                author_name
            )
            .execute(&mut **tx)
            .await?;

            let author_id: i64 =
                sqlx::query_scalar!(r#"SELECT id FROM authors WHERE name = ?"#, author_name)
                    .fetch_one(&mut **tx)
                    .await?;

            let pos = position as i64;
            sqlx::query!(
                r#"
                INSERT OR IGNORE INTO book_authors (book_fingerprint, author_id, position)
                VALUES (?, ?, ?)
                "#,
                fp_str,
                author_id,
                pos
            )
            .execute(&mut **tx)
            .await?;
        }

        for category_name in &info.categories {
            sqlx::query!(
                r#"INSERT OR IGNORE INTO categories (name) VALUES (?)"#,
                category_name
            )
            .execute(&mut **tx)
            .await?;

            let category_id: i64 =
                sqlx::query_scalar!(r#"SELECT id FROM categories WHERE name = ?"#, category_name)
                    .fetch_one(&mut **tx)
                    .await?;

            sqlx::query!(
                r#"
                INSERT OR IGNORE INTO book_categories (book_fingerprint, category_id)
                VALUES (?, ?)
                "#,
                fp_str,
                category_id
            )
            .execute(&mut **tx)
            .await?;
        }

        if let Some(reader_info) = &info.reader_info {
            let rs_row = reader_info_to_reading_state_row(fp, reader_info);

            sqlx::query!(
                r#"
                INSERT OR IGNORE INTO reading_states (
                    fingerprint, opened, current_page, pages_count, finished, dithered,
                    zoom_mode, scroll_mode, page_offset_x, page_offset_y, rotation,
                    cropping_margins_json, margin_width, screen_margin_width,
                    font_family, font_size, text_align, line_height,
                    contrast_exponent, contrast_gray,
                    page_names_json, bookmarks_json, annotations_json
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                "#,
                rs_row.fingerprint,
                rs_row.opened,
                rs_row.current_page,
                rs_row.pages_count,
                rs_row.finished,
                rs_row.dithered,
                rs_row.zoom_mode,
                rs_row.scroll_mode,
                rs_row.page_offset_x,
                rs_row.page_offset_y,
                rs_row.rotation,
                rs_row.cropping_margins_json,
                rs_row.margin_width,
                rs_row.screen_margin_width,
                rs_row.font_family,
                rs_row.font_size,
                rs_row.text_align,
                rs_row.line_height,
                rs_row.contrast_exponent,
                rs_row.contrast_gray,
                rs_row.page_names_json,
                rs_row.bookmarks_json,
                rs_row.annotations_json,
            )
            .execute(&mut **tx)
            .await?;
        }

        Ok(())
    }

    /// Inserts, activates, or links a book into `library_id` based on existing status.
    ///
    /// - missing → [`Self::insert_book`]
    /// - pending → [`Self::update_book`] with [`BookStatus::Active`]
    /// - active → [`Self::link_book_to_library`]
    pub(crate) async fn ensure_active_book_in_library(
        &self,
        library_id: i64,
        fp: Fp,
        info: &Info,
    ) -> Result<(), Error> {
        match self.book_status(fp).await? {
            None => self.insert_book(library_id, fp, info).await,
            Some(BookStatus::PendingDiscovery) => {
                self.update_book(library_id, fp, info, BookStatus::Active)
                    .await
            }
            Some(BookStatus::Active) => self.link_book_to_library(library_id, fp, info).await,
        }
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, info), fields(fp = %fp, library_id)))]
    pub async fn insert_book(&self, library_id: i64, fp: Fp, info: &Info) -> Result<(), Error> {
        tracing::debug!(fp = %fp, library_id, "inserting book into database");

        let mut tx = self.pool.begin().await?;

        let book_row = info_to_book_row(fp, info)?;
        Self::insert_books_row(&mut tx, &book_row, BookStatus::Active).await?;
        Self::attach_book_to_library(&mut tx, library_id, fp, info, &book_row).await?;

        tx.commit().await?;

        tracing::debug!(fp = %fp, "book insert complete");
        Ok(())
    }

    /// Links an already-active book into a library without rewriting `books`.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, info), fields(fp = %fp, library_id)))]
    pub(crate) async fn link_book_to_library(
        &self,
        library_id: i64,
        fp: Fp,
        info: &Info,
    ) -> Result<(), Error> {
        tracing::debug!(fp = %fp, library_id, "linking book into library");

        let mut tx = self.pool.begin().await?;
        Self::link_book_to_library_on(&mut tx, library_id, fp, info).await?;
        tx.commit().await?;
        tracing::debug!(fp = %fp, "book link complete");
        Ok(())
    }

    async fn link_book_to_library_on(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        library_id: i64,
        fp: Fp,
        info: &Info,
    ) -> Result<(), Error> {
        let book_row = info_to_book_row(fp, info)?;
        Self::attach_book_to_library(tx, library_id, fp, info, &book_row).await
    }

    /// Rewrites the stored metadata for one book and its library-specific path fields.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, info), fields(fp = %fp, library_id, status = %status)))]
    pub(crate) async fn update_book(
        &self,
        library_id: i64,
        fp: Fp,
        info: &Info,
        status: BookStatus,
    ) -> Result<(), Error> {
        tracing::debug!(fp = %fp, library_id, status = %status, "updating book in database");
        let fp_str = fp.to_string();

        let mut tx = self.pool.begin().await?;

        let book_row = info_to_book_row(fp, info)?;

        sqlx::query!(
            r#"
                UPDATE books SET
                    title = ?, subtitle = ?, year = ?, language = ?, publisher = ?,
                    series = ?, edition = ?, volume = ?, number = ?, identifier = ?,
                    file_kind = ?, file_size = ?, added_at = ?, status = ?
                WHERE fingerprint = ?
                "#,
            book_row.title,
            book_row.subtitle,
            book_row.year,
            book_row.language,
            book_row.publisher,
            book_row.series,
            book_row.edition,
            book_row.volume,
            book_row.number,
            book_row.identifier,
            book_row.file_kind,
            book_row.file_size,
            book_row.added_at,
            status,
            fp_str,
        )
        .execute(&mut *tx)
        .await?;

        Self::upsert_library_book(&mut tx, library_id, &fp_str, &book_row, info).await?;

        sqlx::query!(
            r#"DELETE FROM book_authors WHERE book_fingerprint = ?"#,
            fp_str
        )
        .execute(&mut *tx)
        .await?;

        let authors = extract_authors(&info.author);
        for (position, author_name) in authors.iter().enumerate() {
            sqlx::query!(
                r#"INSERT OR IGNORE INTO authors (name) VALUES (?)"#,
                author_name
            )
            .execute(&mut *tx)
            .await?;

            let author_id: i64 =
                sqlx::query_scalar!(r#"SELECT id FROM authors WHERE name = ?"#, author_name)
                    .fetch_one(&mut *tx)
                    .await?;

            let pos = position as i64;
            sqlx::query!(
                r#"
                INSERT OR IGNORE INTO book_authors (book_fingerprint, author_id, position)
                VALUES (?, ?, ?)
                "#,
                fp_str,
                author_id,
                pos
            )
            .execute(&mut *tx)
            .await?;
        }

        sqlx::query!(
            r#"DELETE FROM book_categories WHERE book_fingerprint = ?"#,
            fp_str
        )
        .execute(&mut *tx)
        .await?;

        for category_name in &info.categories {
            sqlx::query!(
                r#"INSERT OR IGNORE INTO categories (name) VALUES (?)"#,
                category_name
            )
            .execute(&mut *tx)
            .await?;

            let category_id: i64 =
                sqlx::query_scalar!(r#"SELECT id FROM categories WHERE name = ?"#, category_name)
                    .fetch_one(&mut *tx)
                    .await?;

            sqlx::query!(
                r#"
                INSERT OR IGNORE INTO book_categories (book_fingerprint, category_id)
                VALUES (?, ?)
                "#,
                fp_str,
                category_id
            )
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;

        tracing::debug!(fp = %fp, "book update complete");
        Ok(())
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(fp = %fp)))]
    pub async fn delete_reading_state(&self, fp: Fp) -> Result<(), Error> {
        tracing::debug!(fp = %fp, "deleting reading state from database");

        let fp_str = fp.to_string();

        sqlx::query!(
            r#"DELETE FROM reading_states WHERE fingerprint = ?"#,
            fp_str
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(fp = %fp, library_id)))]
    pub async fn delete_book(&self, library_id: i64, fp: Fp) -> Result<(), Error> {
        tracing::debug!(fp = %fp, library_id, "deleting book from library");

        let fp_str = fp.to_string();
        let mut tx = self.pool.begin().await?;

        sqlx::query!(
            r#"DELETE FROM library_books WHERE library_id = ? AND book_fingerprint = ?"#,
            library_id,
            fp_str
        )
        .execute(&mut *tx)
        .await?;

        let remaining: i64 = sqlx::query_scalar!(
            r#"SELECT COUNT(*) FROM library_books WHERE book_fingerprint = ?"#,
            fp_str
        )
        .fetch_one(&mut *tx)
        .await?;

        if remaining == 0 {
            tracing::debug!(fp = %fp, "book not in any library, deleting completely");
            sqlx::query!(r#"DELETE FROM books WHERE fingerprint = ?"#, fp_str)
                .execute(&mut *tx)
                .await?;
        }

        tx.commit().await?;

        tracing::debug!(fp = %fp, library_id, "book delete complete");
        Ok(())
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(fp = %fp)))]
    pub async fn get_thumbnail(&self, fp: Fp) -> Result<Option<Vec<u8>>, Error> {
        tracing::debug!(fp = %fp, "fetching thumbnail from database");
        let fp_str = fp.to_string();

        sqlx::query_scalar!(
            "SELECT thumbnail_data FROM thumbnails WHERE fingerprint = ?",
            fp_str
        )
        .fetch_optional(&self.pool)
        .await
        .map_err(Error::from)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(library_id, path = %path.display())))]
    pub async fn get_thumbnail_by_path(
        &self,
        library_id: i64,
        path: &Path,
    ) -> Result<Option<Vec<u8>>, Error> {
        let path = path.to_string_lossy().into_owned();
        tracing::debug!(library_id, path, "fetching thumbnail by path from database");

        sqlx::query_scalar!(
                "SELECT t.thumbnail_data FROM library_books lb INNER JOIN thumbnails t ON lb.book_fingerprint = t.fingerprint WHERE lb.library_id = ? AND lb.file_path = ?",
                library_id,
                path
            )
            .fetch_optional(&self.pool)
            .await
            .map_err(Error::from)
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, data), fields(fp = %fp, size = data.len())))]
    pub async fn save_thumbnail(&self, fp: Fp, data: &[u8]) -> Result<(), Error> {
        tracing::debug!(fp = %fp, size = data.len(), "saving thumbnail to database");
        let fp_str = fp.to_string();

        sqlx::query!(
            r#"
                INSERT INTO thumbnails (fingerprint, thumbnail_data)
                VALUES (?, ?)
                ON CONFLICT(fingerprint) DO UPDATE SET
                    thumbnail_data = excluded.thumbnail_data
                "#,
            fp_str,
            data,
        )
        .execute(&self.pool)
        .await?;

        tracing::debug!(fp = %fp, "thumbnail save complete");
        Ok(())
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(fp = %fp)))]
    pub async fn delete_thumbnail(&self, fp: Fp) -> Result<(), Error> {
        tracing::debug!(fp = %fp, "deleting thumbnail from database");
        let fp_str = fp.to_string();

        sqlx::query!("DELETE FROM thumbnails WHERE fingerprint = ?", fp_str)
            .execute(&self.pool)
            .await?;

        tracing::debug!(fp = %fp, "thumbnail delete complete");
        Ok(())
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, fps), fields(count = fps.len())))]
    pub async fn batch_delete_thumbnails(&self, fps: &[Fp]) -> Result<(), Error> {
        if fps.is_empty() {
            return Ok(());
        }

        tracing::debug!(count = fps.len(), "batch deleting thumbnails from database");

        let mut tx = self.pool.begin().await?;
        batch_delete_thumbnails_on(&mut tx, fps).await?;
        tx.commit().await?;
        Ok(())
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(from = %from_fp, to = %to_fp)))]
    pub async fn move_thumbnail(&self, from_fp: Fp, to_fp: Fp) -> Result<(), Error> {
        tracing::debug!(from = %from_fp, to = %to_fp, "moving thumbnail in database");
        let from_fp_str = from_fp.to_string();
        let to_fp_str = to_fp.to_string();

        sqlx::query!(
            r#"
                UPDATE thumbnails
                SET fingerprint = ?
                WHERE fingerprint = ?
                "#,
            to_fp_str,
            from_fp_str
        )
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, moves), fields(count = moves.len())))]
    pub async fn batch_move_thumbnails(&self, moves: &[(Fp, Fp)]) -> Result<(), Error> {
        if moves.is_empty() {
            return Ok(());
        }

        tracing::debug!(count = moves.len(), "batch moving thumbnails in database");

        let mut tx = self.pool.begin().await?;

        for (from_fp, to_fp) in moves {
            let from_str = from_fp.to_string();
            let to_str = to_fp.to_string();

            sqlx::query!(
                r#"UPDATE thumbnails SET fingerprint = ? WHERE fingerprint = ?"#,
                to_str,
                from_str
            )
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Ok(())
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, reader_info), fields(fp = %fp)))]
    pub async fn save_reading_state(&self, fp: Fp, reader_info: &ReaderInfo) -> Result<(), Error> {
        tracing::debug!(fp = %fp, "saving reading state to database");

        let rs_row = reader_info_to_reading_state_row(fp, reader_info);

        sqlx::query!(
            r#"
                INSERT INTO reading_states (
                    fingerprint, opened, current_page, pages_count, finished, dithered,
                    zoom_mode, scroll_mode, page_offset_x, page_offset_y, rotation,
                    cropping_margins_json, margin_width, screen_margin_width,
                    font_family, font_size, text_align, line_height,
                    contrast_exponent, contrast_gray,
                    page_names_json, bookmarks_json, annotations_json
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                ON CONFLICT(fingerprint) DO UPDATE SET
                    opened = excluded.opened,
                    current_page = excluded.current_page,
                    pages_count = excluded.pages_count,
                    finished = excluded.finished,
                    dithered = excluded.dithered,
                    zoom_mode = excluded.zoom_mode,
                    scroll_mode = excluded.scroll_mode,
                    page_offset_x = excluded.page_offset_x,
                    page_offset_y = excluded.page_offset_y,
                    rotation = excluded.rotation,
                    cropping_margins_json = excluded.cropping_margins_json,
                    margin_width = excluded.margin_width,
                    screen_margin_width = excluded.screen_margin_width,
                    font_family = excluded.font_family,
                    font_size = excluded.font_size,
                    text_align = excluded.text_align,
                    line_height = excluded.line_height,
                    contrast_exponent = excluded.contrast_exponent,
                    contrast_gray = excluded.contrast_gray,
                    page_names_json = excluded.page_names_json,
                    bookmarks_json = excluded.bookmarks_json,
                    annotations_json = excluded.annotations_json
                "#,
            rs_row.fingerprint,
            rs_row.opened,
            rs_row.current_page,
            rs_row.pages_count,
            rs_row.finished,
            rs_row.dithered,
            rs_row.zoom_mode,
            rs_row.scroll_mode,
            rs_row.page_offset_x,
            rs_row.page_offset_y,
            rs_row.rotation,
            rs_row.cropping_margins_json,
            rs_row.margin_width,
            rs_row.screen_margin_width,
            rs_row.font_family,
            rs_row.font_size,
            rs_row.text_align,
            rs_row.line_height,
            rs_row.contrast_exponent,
            rs_row.contrast_gray,
            rs_row.page_names_json,
            rs_row.bookmarks_json,
            rs_row.annotations_json,
        )
        .execute(&self.pool)
        .await?;

        tracing::debug!(fp = %fp, "reading state save complete");
        Ok(())
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, toc), fields(fp = %fp, entry_count = toc.len())))]
    pub async fn save_toc(&self, fp: Fp, toc: &[SimpleTocEntry]) -> Result<(), Error> {
        if toc.is_empty() {
            return Ok(());
        }

        tracing::debug!(fp = %fp, entry_count = toc.len(), "saving TOC to database");
        let fp_str = fp.to_string();

        let mut tx = self.pool.begin().await?;

        sqlx::query!("DELETE FROM toc_entries WHERE book_fingerprint = ?", fp_str)
            .execute(&mut *tx)
            .await?;

        Self::insert_toc_entries(&mut tx, &fp_str, toc, None).await?;

        tx.commit().await?;

        tracing::debug!(fp = %fp, "TOC save complete");
        Ok(())
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, books), fields(library_id, count = books.len())))]
    pub async fn batch_insert_books(
        &self,
        library_id: i64,
        books: &[(Fp, &Info)],
    ) -> Result<(), Error> {
        if books.is_empty() {
            return Ok(());
        }

        tracing::debug!(library_id, count = books.len(), "batch inserting books");

        let mut tx = self.pool.begin().await?;
        Self::batch_insert_books_on(&mut tx, library_id, books).await?;
        tx.commit().await?;

        tracing::debug!(count = books.len(), "batch insert complete");
        Ok(())
    }

    async fn batch_insert_books_on(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        library_id: i64,
        books: &[(Fp, &Info)],
    ) -> Result<(), Error> {
        for (fp, info) in books {
            let fp_str = fp.to_string();
            let book_row = info_to_book_row(*fp, info)?;
            Self::insert_books_row(tx, &book_row, BookStatus::Active).await?;
            Self::attach_book_to_library(tx, library_id, *fp, info, &book_row).await?;

            if let Some(ref toc) = info.toc {
                sqlx::query!("DELETE FROM toc_entries WHERE book_fingerprint = ?", fp_str)
                    .execute(&mut **tx)
                    .await?;
                Self::insert_toc_entries(tx, &fp_str, toc, None).await?;
            }
        }
        Ok(())
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, books), fields(library_id, count = books.len(), status = %status)))]
    pub(crate) async fn batch_update_books(
        &self,
        library_id: i64,
        books: &[(Fp, &Info)],
        status: BookStatus,
    ) -> Result<(), Error> {
        if books.is_empty() {
            return Ok(());
        }

        tracing::debug!(library_id, count = books.len(), status = %status, "batch updating books");

        let mut tx = self.pool.begin().await?;
        Self::batch_update_books_on(&mut tx, library_id, books, status).await?;
        tx.commit().await?;

        tracing::debug!(count = books.len(), "batch update complete");
        Ok(())
    }

    async fn batch_update_books_on(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        library_id: i64,
        books: &[(Fp, &Info)],
        status: BookStatus,
    ) -> Result<(), Error> {
        for (fp, info) in books {
            let fp_str = fp.to_string();

            let book_row = info_to_book_row(*fp, info)?;

            sqlx::query!(
                r#"
                UPDATE books SET
                    title = ?, subtitle = ?, year = ?, language = ?, publisher = ?,
                    series = ?, edition = ?, volume = ?, number = ?, identifier = ?,
                    file_kind = ?, file_size = ?, added_at = ?, status = ?
                WHERE fingerprint = ?
                "#,
                book_row.title,
                book_row.subtitle,
                book_row.year,
                book_row.language,
                book_row.publisher,
                book_row.series,
                book_row.edition,
                book_row.volume,
                book_row.number,
                book_row.identifier,
                book_row.file_kind,
                book_row.file_size,
                book_row.added_at,
                status,
                fp_str,
            )
            .execute(&mut **tx)
            .await?;

            Self::upsert_library_book(tx, library_id, &fp_str, &book_row, info).await?;

            sqlx::query!(
                r#"DELETE FROM book_authors WHERE book_fingerprint = ?"#,
                fp_str
            )
            .execute(&mut **tx)
            .await?;

            let authors = extract_authors(&info.author);
            for (position, author_name) in authors.iter().enumerate() {
                sqlx::query!(
                    r#"INSERT OR IGNORE INTO authors (name) VALUES (?)"#,
                    author_name
                )
                .execute(&mut **tx)
                .await?;

                let author_id: i64 =
                    sqlx::query_scalar!(r#"SELECT id FROM authors WHERE name = ?"#, author_name)
                        .fetch_one(&mut **tx)
                        .await?;

                let pos = position as i64;
                sqlx::query!(
                    r#"
                        INSERT INTO book_authors (book_fingerprint, author_id, position)
                        VALUES (?, ?, ?)
                        "#,
                    fp_str,
                    author_id,
                    pos
                )
                .execute(&mut **tx)
                .await?;
            }

            sqlx::query!(
                r#"DELETE FROM book_categories WHERE book_fingerprint = ?"#,
                fp_str
            )
            .execute(&mut **tx)
            .await?;

            for category_name in &info.categories {
                sqlx::query!(
                    r#"INSERT OR IGNORE INTO categories (name) VALUES (?)"#,
                    category_name
                )
                .execute(&mut **tx)
                .await?;

                let category_id: i64 = sqlx::query_scalar!(
                    r#"SELECT id FROM categories WHERE name = ?"#,
                    category_name
                )
                .fetch_one(&mut **tx)
                .await?;

                sqlx::query!(
                    r#"
                        INSERT INTO book_categories (book_fingerprint, category_id)
                        VALUES (?, ?)
                        "#,
                    fp_str,
                    category_id
                )
                .execute(&mut **tx)
                .await?;
            }

            if let Some(ref toc) = info.toc {
                sqlx::query!("DELETE FROM toc_entries WHERE book_fingerprint = ?", fp_str)
                    .execute(&mut **tx)
                    .await?;
                Self::insert_toc_entries(tx, &fp_str, toc, None).await?;
            } else {
                sqlx::query!("DELETE FROM toc_entries WHERE book_fingerprint = ?", fp_str)
                    .execute(&mut **tx)
                    .await?;
            }
        }

        Ok(())
    }

    /// Returns handles for every book currently linked to a library.
    ///
    /// Each [`BookHandle`] carries the fingerprint, the relative path stored
    /// in the database, the absolute path used to compute it, and the
    /// optional `mtime`/`file_size` snapshot used by the incremental import.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), fields(library_id))
    )]
    pub async fn list_book_handles(&self, library_id: i64) -> Result<Vec<BookHandle>, Error> {
        let rows = sqlx::query!(
            r#"
                SELECT lb.book_fingerprint AS "fingerprint!: Fp",
                       lb.file_path        AS "file_path!: String",
                       lb.absolute_path    AS "absolute_path!: String",
                       lb.mtime            AS "mtime?: UnixTimestamp",
                       lb.file_size        AS "file_size?: FileSize",
                       b.status            AS "status!: BookStatus"
                FROM library_books lb
                INNER JOIN books b ON b.fingerprint = lb.book_fingerprint
                WHERE lb.library_id = ?
                "#,
            library_id,
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|row| BookHandle {
                fp: row.fingerprint,
                relat: PathBuf::from(row.file_path),
                abs: PathBuf::from(row.absolute_path),
                mtime: row.mtime,
                file_size: row.file_size,
                status: row.status,
            })
            .collect())
    }

    /// Returns `(fingerprint, path)` pairs for every book that does not have a thumbnail cached.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self), fields(library_id))
    )]
    pub async fn books_without_thumbnails(
        &self,
        library_id: i64,
    ) -> Result<Vec<(Fp, PathBuf)>, Error> {
        let rows = sqlx::query!(
            r#"
                SELECT lb.book_fingerprint AS "fingerprint!: Fp",
                       lb.file_path        AS "file_path!: String"
                FROM library_books lb
                LEFT JOIN thumbnails t ON lb.book_fingerprint = t.fingerprint
                WHERE lb.library_id = ? AND t.fingerprint IS NULL
                "#,
            library_id,
        )
        .fetch_all(&self.pool)
        .await?;

        rows.into_iter()
            .map(|row| Ok((row.fingerprint, PathBuf::from(row.file_path))))
            .collect()
    }

    /// Updates both the relative and absolute path of a book in a single transaction.
    /// No-op if the book is not found in the library.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self), fields(library_id, fp = %fp)))]
    pub async fn update_book_path(
        &self,
        library_id: i64,
        fp: Fp,
        rel_path: &Path,
        abs_path: &Path,
    ) -> Result<(), Error> {
        let fp_str = fp.to_string();
        let rel_str = rel_path.to_string_lossy().into_owned();
        let abs_str = abs_path.to_string_lossy().into_owned();

        let mut tx = self.pool.begin().await?;

        sqlx::query!(
                r#"UPDATE library_books SET file_path = ?, absolute_path = ? WHERE library_id = ? AND book_fingerprint = ?"#,
                rel_str,
                abs_str,
                library_id,
                fp_str,
            )
            .execute(&mut *tx)
            .await?;

        tx.commit().await?;
        Ok(())
    }

    /// Updates relative and absolute paths for multiple books in a single transaction,
    /// with one combined UPDATE per entry. Used by `import()` after directory scanning
    /// to record the final locations of books that were moved or renamed on disk.
    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, updates), fields(library_id, count = updates.len())))]
    pub async fn batch_update_book_paths(
        &self,
        library_id: i64,
        updates: &[PathUpdate],
    ) -> Result<(), Error> {
        if updates.is_empty() {
            return Ok(());
        }

        tracing::debug!(
            library_id,
            count = updates.len(),
            "batch updating book paths in library"
        );

        let mut tx = self.pool.begin().await?;
        Self::batch_update_book_paths_on(&mut tx, library_id, updates).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn batch_update_book_paths_on(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        library_id: i64,
        updates: &[PathUpdate],
    ) -> Result<(), Error> {
        for update in updates {
            let fp_str = update.fp.to_string();
            let rel_str = update.relat.to_string_lossy().into_owned();
            let abs_str = update.abs.to_string_lossy().into_owned();

            sqlx::query!(
                r#"UPDATE library_books
                       SET file_path = ?, absolute_path = ?, mtime = ?, file_size = ?
                       WHERE library_id = ? AND book_fingerprint = ?"#,
                rel_str,
                abs_str,
                update.mtime,
                update.file_size,
                library_id,
                fp_str,
            )
            .execute(&mut **tx)
            .await?;
        }
        Ok(())
    }

    #[cfg_attr(feature = "tracing", tracing::instrument(skip(self, fps), fields(library_id, count = fps.len())))]
    pub async fn batch_delete_books(&self, library_id: i64, fps: &[Fp]) -> Result<(), Error> {
        if fps.is_empty() {
            return Ok(());
        }

        tracing::debug!(
            library_id,
            count = fps.len(),
            "batch deleting books from library"
        );

        let mut tx = self.pool.begin().await?;
        Self::batch_delete_books_on(&mut tx, library_id, fps).await?;
        tx.commit().await?;

        tracing::debug!(count = fps.len(), "batch delete complete");
        Ok(())
    }

    async fn batch_delete_books_on(
        tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
        library_id: i64,
        fps: &[Fp],
    ) -> Result<(), Error> {
        for fp in fps {
            let fp_str = fp.to_string();

            sqlx::query!(
                r#"DELETE FROM library_books WHERE library_id = ? AND book_fingerprint = ?"#,
                library_id,
                fp_str
            )
            .execute(&mut **tx)
            .await?;

            let ref_count: i64 = sqlx::query_scalar!(
                r#"SELECT COUNT(*) FROM library_books WHERE book_fingerprint = ?"#,
                fp_str
            )
            .fetch_one(&mut **tx)
            .await?;

            if ref_count == 0 {
                sqlx::query!(r#"DELETE FROM books WHERE fingerprint = ?"#, fp_str)
                    .execute(&mut **tx)
                    .await?;
                tracing::debug!(fp = %fp, "book removed from database (no more library references)");
            } else {
                tracing::debug!(fp = %fp, ref_count, "book kept in database (still referenced by other libraries)");
            }
        }
        Ok(())
    }

    /// Deletes all `library_books` rows for this library whose `file_kind` is not in
    /// `allowed_kinds`, cleans up orphaned `books` rows, and returns the fingerprints
    /// of removed entries so callers can purge thumbnails.
    ///
    /// Called at the start of every import so that books whose kind was later removed
    /// from `allowed_kinds` do not persist in the database.
    #[cfg_attr(
        feature = "tracing",
        tracing::instrument(skip(self, allowed_kinds), fields(library_id))
    )]
    pub async fn delete_books_with_disallowed_kinds(
        &self,
        library_id: i64,
        allowed_kinds: &FxHashSet<FileExtension>,
    ) -> Result<Vec<Fp>, Error> {
        let mut tx = self.pool.begin().await?;
        let (purged, _) =
            delete_books_with_disallowed_kinds_on(&mut tx, library_id, allowed_kinds).await?;
        tx.commit().await?;
        tracing::debug!(count = purged.len(), "disallowed kind cleanup complete");
        Ok(purged)
    }

    /// Removes books whose kinds are no longer allowed and their thumbnails in
    /// one transaction.
    pub async fn purge_disallowed_books_and_thumbnails(
        &self,
        library_id: i64,
        allowed_kinds: &FxHashSet<FileExtension>,
    ) -> Result<Vec<Fp>, Error> {
        let mut tx = self.pool.begin().await?;
        let (purged, orphaned) =
            delete_books_with_disallowed_kinds_on(&mut tx, library_id, allowed_kinds).await?;

        #[cfg(test)]
        if purge_fail_point::should_fail() {
            tx.rollback().await?;
            return Err(anyhow::anyhow!(
                "injected failure after disallowed book purge"
            ));
        }

        batch_delete_thumbnails_on(&mut tx, &orphaned).await?;
        tx.commit().await?;
        tracing::debug!(
            count = purged.len(),
            "disallowed kind and thumbnail cleanup complete"
        );
        Ok(purged)
    }

    pub(crate) async fn flush_import_scan(
        &self,
        library_id: i64,
        flush: ImportFlush<'_>,
    ) -> Result<(), Error> {
        let mut tx = self.pool.begin().await?;
        batch_delete_thumbnails_on(&mut tx, flush.thumbnails_to_delete).await?;

        #[cfg(test)]
        if flush_fail_point::should_fail(flush_fail_point::Point::AfterThumbnails) {
            tx.rollback().await?;
            return Err(anyhow::anyhow!(
                "injected failure after import thumbnail delete"
            ));
        }

        Self::batch_insert_books_on(&mut tx, library_id, flush.books_to_insert).await?;
        Self::batch_update_books_on(
            &mut tx,
            library_id,
            flush.books_to_update,
            BookStatus::Active,
        )
        .await?;
        for (fp, info) in flush.books_to_link {
            Self::link_book_to_library_on(&mut tx, library_id, *fp, info).await?;
        }
        Self::batch_update_book_paths_on(&mut tx, library_id, flush.path_updates).await?;
        Self::batch_delete_books_on(&mut tx, library_id, flush.books_to_delete).await?;

        if flush.sort_keys_dirty {
            #[cfg(test)]
            if flush_fail_point::should_fail(flush_fail_point::Point::BeforeSortKeys) {
                tx.rollback().await?;
                return Err(anyhow::anyhow!(
                    "injected failure before import sort-key compute"
                ));
            }

            Self::compute_sort_keys_on(&mut tx, library_id).await?;
        }
        tx.commit().await?;
        Ok(())
    }
}

// TODO: this runs three queries per book inside the write transaction. A bulk
// DELETE with a chunked `IN (…)` list would let SQL do the ref-count.
async fn delete_books_with_disallowed_kinds_on(
    conn: &mut sqlx::SqliteConnection,
    library_id: i64,
    allowed_kinds: &FxHashSet<FileExtension>,
) -> Result<(Vec<Fp>, Vec<Fp>), Error> {
    let rows = sqlx::query!(
        r#"
                SELECT
                    lb.book_fingerprint AS "fingerprint!: Fp",
                    b.file_kind AS "file_kind!: OptionalFileExtension"
                FROM library_books lb
                INNER JOIN books b ON b.fingerprint = lb.book_fingerprint
                WHERE lb.library_id = ?
                  AND b.status = 'active'
                "#,
        library_id,
    )
    .fetch_all(&mut *conn)
    .await?;

    let mut purged: Vec<Fp> = Vec::new();
    let mut orphaned: Vec<Fp> = Vec::new();

    for row in rows {
        let kind = row.file_kind.0;
        if kind.is_some_and(|k| allowed_kinds.contains(&k)) {
            continue;
        }

        sqlx::query!(
            r#"DELETE FROM library_books WHERE library_id = ? AND book_fingerprint = ?"#,
            library_id,
            row.fingerprint,
        )
        .execute(&mut *conn)
        .await?;

        let ref_count: i64 = sqlx::query_scalar!(
            r#"SELECT COUNT(*) FROM library_books WHERE book_fingerprint = ?"#,
            row.fingerprint,
        )
        .fetch_one(&mut *conn)
        .await?;

        if ref_count == 0 {
            sqlx::query!(
                r#"DELETE FROM books WHERE fingerprint = ?"#,
                row.fingerprint,
            )
            .execute(&mut *conn)
            .await?;
            orphaned.push(row.fingerprint);
        }

        tracing::info!(
            fp = %row.fingerprint,
            kind = ?kind,
            "removed disallowed book from library"
        );
        purged.push(row.fingerprint);
    }

    Ok((purged, orphaned))
}

async fn batch_delete_thumbnails_on(
    conn: &mut sqlx::SqliteConnection,
    fps: &[Fp],
) -> Result<(), Error> {
    for fp in fps {
        let fp_str = fp.to_string();
        sqlx::query!("DELETE FROM thumbnails WHERE fingerprint = ?", fp_str)
            .execute(&mut *conn)
            .await?;
    }

    Ok(())
}

#[cfg(test)]
mod purge_fail_point {
    use std::cell::Cell;

    thread_local! {
        static FAIL_AFTER_BOOKS: Cell<bool> = const { Cell::new(false) };
    }

    pub struct Guard;

    impl Drop for Guard {
        fn drop(&mut self) {
            FAIL_AFTER_BOOKS.with(|c| c.set(false));
        }
    }

    pub fn arm() -> Guard {
        FAIL_AFTER_BOOKS.with(|c| c.set(true));
        Guard
    }

    pub fn should_fail() -> bool {
        FAIL_AFTER_BOOKS.with(Cell::get)
    }
}

#[cfg(test)]
mod flush_fail_point {
    use std::cell::Cell;

    #[derive(Clone, Copy, PartialEq, Eq)]
    pub enum Point {
        AfterThumbnails,
        BeforeSortKeys,
    }

    thread_local! {
        static POINT: Cell<Option<Point>> = const { Cell::new(None) };
    }

    pub struct Guard;

    impl Drop for Guard {
        fn drop(&mut self) {
            POINT.with(|c| c.set(None));
        }
    }

    pub fn arm(point: Point) -> Guard {
        POINT.with(|c| c.set(Some(point)));
        Guard
    }

    pub fn should_fail(point: Point) -> bool {
        POINT.with(|c| c.get() == Some(point))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Database;
    use crate::library::book_status::BookStatus;
    use crate::metadata::ReaderInfo;
    use chrono::{Datelike, Local, NaiveDateTime};
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};
    use std::str::FromStr;

    async fn create_test_db() -> (Database, Db) {
        let mut db = Database::new(":memory:")
            .await
            .expect("failed to create in-memory database");
        db.init_for_test(0).await.expect("failed to run migrations");
        let libdb = Db::new(&db);
        (db, libdb)
    }

    async fn register_test_library(libdb: &Db, path: &str, name: &str) -> i64 {
        libdb
            .register_library(path, name)
            .await
            .expect("failed to register library")
    }

    async fn set_test_series_rank(libdb: &Db, id: i64, fp: Fp, rank: i64) {
        let fp_str = fp.to_string();
        sqlx::query!(
            "UPDATE library_books SET sort_series = ? WHERE library_id = ? AND book_fingerprint = ?",
            rank, id, fp_str
        )
        .execute(&libdb.pool)
        .await
        .unwrap();
    }

    fn make_info(path: &str, title: &str, author: &str) -> Info {
        Info {
            title: title.to_string(),
            author: author.to_string(),
            file: FileInfo {
                path: PathBuf::from(path),
                kind: Some(FileExtension::Epub),
                size: 1024,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// A timestamp in the current month. The month is captured once per test
    /// binary, so the day offsets stay ordered and the fixtures do not carry a
    /// stale year.
    fn timestamp(day: u32) -> NaiveDateTime {
        static MONTH: std::sync::LazyLock<(i32, u32)> = std::sync::LazyLock::new(|| {
            let today = Local::now().date_naive();
            (today.year(), today.month())
        });
        let (year, month) = *MONTH;
        chrono::NaiveDate::from_ymd_opt(year, month, day)
            .expect("fixture day exists in the current month")
            .and_hms_opt(0, 0, 0)
            .expect("midnight is a valid time")
    }

    /// Unfinished reading state whose `opened` timestamp is `opened`.
    fn unfinished_state_opened_at(opened: NaiveDateTime) -> ReaderInfo {
        ReaderInfo {
            opened,
            current_page: 10,
            pages_count: 200,
            ..Default::default()
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn midpoint_rank_both_none_returns_stride() {
        assert_eq!(midpoint_rank(&[None, None], 0), Some(SORT_RANK_STRIDE));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn midpoint_rank_empty_slice_returns_stride() {
        assert_eq!(midpoint_rank(&[], 0), Some(SORT_RANK_STRIDE));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn midpoint_rank_left_none_right_some_bisects() {
        assert_eq!(midpoint_rank(&[Some(10)], 0), Some(5));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn midpoint_rank_left_none_right_some_exactly_one_returns_none() {
        assert_eq!(midpoint_rank(&[Some(1)], 0), None);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn midpoint_rank_left_none_right_some_zero_returns_none() {
        assert_eq!(midpoint_rank(&[Some(0)], 0), None);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn midpoint_rank_left_some_right_none_adds_stride() {
        assert_eq!(midpoint_rank(&[Some(5)], 1), Some(5 + SORT_RANK_STRIDE));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn midpoint_rank_left_some_right_some_bisects() {
        assert_eq!(midpoint_rank(&[Some(2), Some(10)], 1), Some(6));
    }

    /// `pos = 1`, left `Some(5)`, right `Some(6)` → midpoint `5` is not greater
    /// than the left rank.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn midpoint_rank_adjacent_values_returns_none() {
        assert_eq!(midpoint_rank(&[Some(5), Some(6)], 1), None);
    }

    /// Equal neighbours leave no rank above the left value.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn midpoint_rank_equal_values_returns_none() {
        assert_eq!(midpoint_rank(&[Some(5), Some(5)], 1), None);
    }

    /// The empty slot at `pos - 1` is skipped, leaving left `None` and right
    /// `Some(20)`, so the rank bisects towards zero.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn midpoint_rank_none_slots_ignored_on_left_side() {
        assert_eq!(midpoint_rank(&[None, Some(20)], 1), Some(10));
    }

    /// A position past the end leaves right `None` and takes the last rank as
    /// the left neighbour.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn midpoint_rank_pos_beyond_slice_uses_last_as_left() {
        let ranks = vec![Some(500i64)];
        assert_eq!(midpoint_rank(&ranks, 1), Some(500 + SORT_RANK_STRIDE));
    }

    #[tokio::test]
    async fn test_insert_and_get_book() {
        let (_db, libdb) = create_test_db().await;
        let fp = Fp::from_u64(1);

        let info = Info {
            title: "Test Book".to_string(),
            subtitle: "A Test".to_string(),
            author: "John Doe, Jane Smith".to_string(),
            year: "2024".to_string(),
            language: "en".to_string(),
            publisher: "Test Press".to_string(),
            series: "Test Series".to_string(),
            number: "1".to_string(),
            categories: vec!["Fiction".to_string(), "Science".to_string()]
                .into_iter()
                .collect(),
            file: FileInfo {
                path: PathBuf::from("/tmp/test.pdf"),
                kind: Some(FileExtension::Pdf),
                size: 1024,
                ..Default::default()
            },
            added: Local::now().naive_local(),
            ..Default::default()
        };

        let library_id = register_test_library(&libdb, "/tmp/test_library", "Test Library").await;
        libdb
            .insert_book(library_id, fp, &info)
            .await
            .expect("failed to insert book");

        let books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        let retrieved_info = books.iter().find(|info| info.fp == Some(fp)).cloned();
        assert!(retrieved_info.is_some(), "book should exist in database");

        let retrieved_info = retrieved_info.unwrap();
        assert_eq!(retrieved_info.title, "Test Book");
        assert_eq!(retrieved_info.subtitle, "A Test");
        assert_eq!(retrieved_info.author, "John Doe, Jane Smith");
        assert_eq!(retrieved_info.year, "2024");
        assert_eq!(retrieved_info.language, "en");
        assert_eq!(retrieved_info.publisher, "Test Press");
        assert_eq!(retrieved_info.series, "Test Series");
        assert_eq!(retrieved_info.number, "1");
        assert_eq!(retrieved_info.file.path, PathBuf::from("/tmp/test.pdf"));
        assert_eq!(retrieved_info.file.kind, Some(FileExtension::Pdf));
        assert_eq!(retrieved_info.file.size, 1024);
    }

    #[tokio::test]
    async fn test_insert_book_with_reading_state() {
        let (_db, libdb) = create_test_db().await;
        let fp = Fp::from_u64(2);

        let reader_info = ReaderInfo {
            current_page: 42,
            pages_count: 100,
            ..Default::default()
        };
        let info = Info {
            title: "Book with Reading State".to_string(),
            author: "Test Author".to_string(),
            file: FileInfo {
                path: PathBuf::from("/tmp/test2.pdf"),
                kind: Some(FileExtension::Pdf),
                size: 2048,
                ..Default::default()
            },
            reader_info: Some(reader_info.clone()),
            ..Default::default()
        };

        let library_id =
            register_test_library(&libdb, "/tmp/test_library2", "Test Library 2").await;
        libdb
            .insert_book(library_id, fp, &info)
            .await
            .expect("failed to insert book");

        let books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        let retrieved = books
            .iter()
            .find(|info| info.fp == Some(fp))
            .cloned()
            .unwrap();
        assert_eq!(retrieved.title, "Book with Reading State");

        assert!(
            retrieved.reader_info.is_some(),
            "reading state should exist"
        );
        let retrieved_reader = retrieved.reader_info.unwrap();
        assert_eq!(retrieved_reader.current_page, 42);
        assert_eq!(retrieved_reader.pages_count, 100);
        assert!(!retrieved_reader.finished);
    }

    #[tokio::test]
    async fn test_delete_book() {
        let (_db, libdb) = create_test_db().await;
        let fp = Fp::from_u64(3);

        let info = Info {
            title: "Book to Delete".to_string(),
            author: "Delete Author".to_string(),
            file: FileInfo {
                path: PathBuf::from("/tmp/delete.pdf"),
                kind: Some(FileExtension::Pdf),
                size: 512,
                ..Default::default()
            },
            ..Default::default()
        };

        let library_id =
            register_test_library(&libdb, "/tmp/test_library3", "Test Library 3").await;
        libdb
            .insert_book(library_id, fp, &info)
            .await
            .expect("failed to insert book");

        let books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        assert!(
            books.iter().any(|info| info.fp == Some(fp)),
            "book should exist before delete"
        );

        libdb
            .delete_book(library_id, fp)
            .await
            .expect("failed to delete book");

        let books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        assert!(
            !books.iter().any(|info| info.fp == Some(fp)),
            "book should not exist after delete"
        );
    }

    #[tokio::test]
    async fn test_multiple_books() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library4", "Test Library 4").await;

        for i in 1..=5 {
            let fp = Fp::from_u64(i as u64);
            let info = Info {
                title: format!("Book {}", i),
                author: format!("Author {}", i),
                file: FileInfo {
                    path: PathBuf::from(format!("/tmp/book{}.pdf", i)),
                    kind: Some(FileExtension::Pdf),
                    size: (i * 100) as u64,
                    ..Default::default()
                },
                ..Default::default()
            };

            libdb
                .insert_book(library_id, fp, &info)
                .await
                .expect("failed to insert book");
        }

        let books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        for i in 1..=5 {
            let fp = Fp::from_u64(i as u64);
            let retrieved = books
                .iter()
                .find(|info| info.fp == Some(fp))
                .cloned()
                .unwrap();
            assert_eq!(retrieved.title, format!("Book {}", i));
            assert_eq!(retrieved.author, format!("Author {}", i));
        }
    }

    #[tokio::test]
    async fn test_update_book() {
        let (_db, libdb) = create_test_db().await;
        let fp = Fp::from_u64(4);

        let mut info = Info {
            title: "Original Title".to_string(),
            author: "Original Author".to_string(),
            file: FileInfo {
                path: PathBuf::from("/tmp/update.pdf"),
                kind: Some(FileExtension::Pdf),
                size: 1024,
                ..Default::default()
            },
            ..Default::default()
        };

        let library_id =
            register_test_library(&libdb, "/tmp/test_library5", "Test Library 5").await;
        libdb
            .insert_book(library_id, fp, &info)
            .await
            .expect("failed to insert book");

        info.title = "Updated Title".to_string();
        info.author = "Updated Author".to_string();
        info.year = "2025".to_string();

        libdb
            .update_book(library_id, fp, &info, BookStatus::Active)
            .await
            .expect("failed to update book");

        let books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        let updated = books
            .iter()
            .find(|info| info.fp == Some(fp))
            .cloned()
            .unwrap();
        assert_eq!(updated.title, "Updated Title");
        assert_eq!(updated.author, "Updated Author");
        assert_eq!(updated.year, "2025");
    }

    #[tokio::test]
    async fn test_get_all_books() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library6", "Test Library 6").await;

        for i in 1..=3 {
            let fp = Fp::from_u64(i as u64);
            let info = Info {
                title: format!("Book {}", i),
                author: format!("Author {}", i),
                file: FileInfo {
                    path: PathBuf::from(format!("/tmp/book{}.pdf", i)),
                    kind: Some(FileExtension::Pdf),
                    size: (i * 100) as u64,
                    ..Default::default()
                },
                ..Default::default()
            };

            libdb
                .insert_book(library_id, fp, &info)
                .await
                .expect("failed to insert book");
        }

        let all_books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get all books");
        assert_eq!(all_books.len(), 3);

        let titles: Vec<String> = all_books.iter().map(|info| info.title.clone()).collect();
        assert!(titles.contains(&"Book 1".to_string()));
        assert!(titles.contains(&"Book 2".to_string()));
        assert!(titles.contains(&"Book 3".to_string()));
    }

    #[tokio::test]
    async fn test_get_book_by_path_and_fingerprint() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library_lookup", "Lookup Library").await;
        let fp = Fp::from_str("00000000000000A1").unwrap();

        let mut info = make_info("nested/book.pdf", "Lookup Book", "Lookup Author");
        info.reader_info = Some(ReaderInfo {
            current_page: 7,
            pages_count: 21,
            ..Default::default()
        });

        libdb
            .insert_book(library_id, fp, &info)
            .await
            .expect("failed to insert book");

        let by_path = libdb
            .get_book_by_path(library_id, Path::new("nested/book.pdf"))
            .await
            .expect("failed to get book by path")
            .expect("book should exist by path");
        assert_eq!(by_path.fp, Some(fp));
        assert_eq!(by_path.title, "Lookup Book");
        assert_eq!(by_path.file.path, PathBuf::from("nested/book.pdf"));
        assert_eq!(by_path.reader_info.unwrap().current_page, 7);

        let by_fp = libdb
            .get_book_by_fingerprint(library_id, fp)
            .await
            .expect("failed to get book by fingerprint")
            .expect("book should exist by fingerprint");
        assert_eq!(by_fp.fp, Some(fp));
        assert_eq!(by_fp.title, "Lookup Book");
        assert_eq!(by_fp.file.path, PathBuf::from("nested/book.pdf"));

        assert!(
            libdb
                .get_book_by_path(library_id, Path::new("missing.pdf"))
                .await
                .expect("lookup should succeed")
                .is_none()
        );
        assert!(
            libdb
                .get_book_by_fingerprint(library_id, Fp::from_str("00000000000000FF").unwrap())
                .await
                .expect("lookup should succeed")
                .is_none()
        );
    }

    #[tokio::test]
    async fn test_batch_get_books_by_fingerprints() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library_batch_lookup", "Batch Lookup").await;

        let fp1 = Fp::from_str("00000000000000B1").unwrap();
        let fp2 = Fp::from_str("00000000000000B2").unwrap();
        let missing = Fp::from_str("00000000000000BF").unwrap();

        libdb
            .insert_book(
                library_id,
                fp1,
                &make_info("a/book1.pdf", "Book 1", "Author 1"),
            )
            .await
            .expect("failed to insert first book");
        libdb
            .insert_book(
                library_id,
                fp2,
                &make_info("b/book2.pdf", "Book 2", "Author 2"),
            )
            .await
            .expect("failed to insert second book");

        let books = libdb
            .batch_get_books_by_fingerprints(library_id, &[fp1, missing, fp2])
            .await
            .expect("failed to batch get books");

        assert_eq!(books.len(), 2);
        assert_eq!(books.get(&fp1).expect("missing fp1").title, "Book 1");
        assert_eq!(books.get(&fp2).expect("missing fp2").title, "Book 2");
        assert!(!books.contains_key(&missing));

        let empty = libdb
            .batch_get_books_by_fingerprints(library_id, &[])
            .await
            .expect("empty batch should succeed");
        assert!(empty.is_empty());
    }

    #[tokio::test]
    async fn test_count_books() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library_count", "Count Library").await;

        assert_eq!(
            libdb.count_books(library_id).await.expect("count failed"),
            0
        );

        let fp1 = Fp::from_str("00000000000000C1").unwrap();
        let fp2 = Fp::from_str("00000000000000C2").unwrap();

        libdb
            .insert_book(
                library_id,
                fp1,
                &make_info("count/one.pdf", "One", "Author"),
            )
            .await
            .expect("failed to insert first book");
        libdb
            .insert_book(
                library_id,
                fp2,
                &make_info("count/two.pdf", "Two", "Author"),
            )
            .await
            .expect("failed to insert second book");

        assert_eq!(
            libdb.count_books(library_id).await.expect("count failed"),
            2
        );
    }

    #[tokio::test]
    async fn test_list_books_under_prefix() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library_prefix_books", "Prefix Books").await;

        let fp1 = Fp::from_str("00000000000000D1").unwrap();
        let fp2 = Fp::from_str("00000000000000D2").unwrap();
        let fp3 = Fp::from_str("00000000000000D3").unwrap();

        libdb
            .insert_book(
                library_id,
                fp1,
                &make_info("dir1/book1.pdf", "Book 1", "Author 1"),
            )
            .await
            .expect("failed to insert book 1");
        libdb
            .insert_book(
                library_id,
                fp2,
                &make_info("dir1/sub/book2.pdf", "Book 2", "Author 2"),
            )
            .await
            .expect("failed to insert book 2");
        libdb
            .insert_book(
                library_id,
                fp3,
                &make_info("dir2/book3.pdf", "Book 3", "Author 3"),
            )
            .await
            .expect("failed to insert book 3");

        let root_books = libdb
            .list_books_under_prefix(library_id, Path::new(""))
            .await
            .expect("root listing failed");
        assert_eq!(root_books.len(), 3);

        let dir1_books = libdb
            .list_books_under_prefix(library_id, Path::new("dir1"))
            .await
            .expect("dir1 listing failed");
        let dir1_paths: BTreeSet<PathBuf> =
            dir1_books.into_iter().map(|info| info.file.path).collect();
        assert_eq!(
            dir1_paths,
            BTreeSet::from([
                PathBuf::from("dir1/book1.pdf"),
                PathBuf::from("dir1/sub/book2.pdf"),
            ])
        );

        let exact_book = libdb
            .list_books_under_prefix(library_id, Path::new("dir2/book3.pdf"))
            .await
            .expect("exact listing failed");
        assert_eq!(exact_book.len(), 1);
        assert_eq!(exact_book[0].fp, Some(fp3));
    }

    #[tokio::test]
    async fn test_list_directories_under_prefix() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library_prefix_dirs", "Prefix Dirs").await;

        libdb
            .insert_book(
                library_id,
                Fp::from_str("00000000000000E1").unwrap(),
                &make_info("dir1/book1.pdf", "Book 1", "Author 1"),
            )
            .await
            .expect("failed to insert book 1");
        libdb
            .insert_book(
                library_id,
                Fp::from_str("00000000000000E2").unwrap(),
                &make_info("dir1/sub/book2.pdf", "Book 2", "Author 2"),
            )
            .await
            .expect("failed to insert book 2");
        libdb
            .insert_book(
                library_id,
                Fp::from_str("00000000000000E3").unwrap(),
                &make_info("dir2/book3.pdf", "Book 3", "Author 3"),
            )
            .await
            .expect("failed to insert book 3");

        let root_dirs = libdb
            .list_directories_under_prefix(library_id, Path::new(""))
            .await
            .expect("root dir listing failed");
        assert_eq!(
            root_dirs,
            BTreeSet::from([PathBuf::from("dir1"), PathBuf::from("dir2")])
        );

        let dir1_dirs = libdb
            .list_directories_under_prefix(library_id, Path::new("dir1"))
            .await
            .expect("dir1 dir listing failed");
        assert_eq!(dir1_dirs, BTreeSet::from([PathBuf::from("sub")]));

        let leaf_dirs = libdb
            .list_directories_under_prefix(library_id, Path::new("dir2"))
            .await
            .expect("leaf dir listing failed");
        assert!(leaf_dirs.is_empty());
    }

    #[tokio::test]
    async fn test_reading_state_crud() {
        let (_db, libdb) = create_test_db().await;
        let fp = Fp::from_u64(5);

        let info = Info {
            title: "Book with State".to_string(),
            author: "State Author".to_string(),
            file: FileInfo {
                path: PathBuf::from("/tmp/state.pdf"),
                kind: Some(FileExtension::Pdf),
                size: 1024,
                ..Default::default()
            },
            ..Default::default()
        };

        let library_id =
            register_test_library(&libdb, "/tmp/test_library7", "Test Library 7").await;
        libdb
            .insert_book(library_id, fp, &info)
            .await
            .expect("failed to insert book");

        let mut reader_info = ReaderInfo {
            current_page: 50,
            pages_count: 200,
            ..Default::default()
        };

        libdb
            .save_reading_state(fp, &reader_info)
            .await
            .expect("failed to save reading state");

        let books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        let retrieved = books
            .iter()
            .find(|info| info.fp == Some(fp))
            .cloned()
            .unwrap();
        let retrieved_reader = retrieved.reader_info.unwrap();

        assert_eq!(retrieved_reader.current_page, 50);
        assert_eq!(retrieved_reader.pages_count, 200);
        assert!(!retrieved_reader.finished);
        reader_info.current_page = 100;
        reader_info.finished = true;

        libdb
            .save_reading_state(fp, &reader_info)
            .await
            .expect("failed to update reading state");

        let books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        let updated = books
            .iter()
            .find(|info| info.fp == Some(fp))
            .cloned()
            .unwrap();
        let updated_reader = updated.reader_info.unwrap();

        assert_eq!(updated_reader.current_page, 100);
        assert!(updated_reader.finished);
    }

    #[tokio::test]
    async fn test_batch_insert_books() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library8", "Test Library 8").await;

        let mut books = Vec::new();
        for i in 1..=5 {
            let fp = Fp::from_u64((i + 100) as u64);
            let info = Info {
                title: format!("Batch Book {}", i),
                author: format!("Batch Author {}, Co-Author {}", i, i + 1),
                year: format!("{}", 2020 + i),
                file: FileInfo {
                    path: PathBuf::from(format!("/tmp/batch{}.pdf", i)),
                    kind: Some(FileExtension::Pdf),
                    size: (i * 100) as u64,
                    ..Default::default()
                },
                ..Default::default()
            };
            books.push((fp, info));
        }

        let book_refs: Vec<(Fp, &Info)> = books.iter().map(|(fp, info)| (*fp, info)).collect();

        libdb
            .batch_insert_books(library_id, &book_refs)
            .await
            .expect("failed to batch insert books");

        let all_books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        for (fp, info) in &books {
            let retrieved = all_books
                .iter()
                .find(|info| info.fp == Some(*fp))
                .cloned()
                .expect("book should exist");
            assert_eq!(retrieved.title, info.title);
            assert_eq!(retrieved.author, info.author);
            assert_eq!(retrieved.year, info.year);
        }

        let all_books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get all books");
        assert_eq!(all_books.len(), 5);
    }

    #[tokio::test]
    async fn test_batch_update_books() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library9", "Test Library 9").await;

        let mut books = Vec::new();
        for i in 1..=3 {
            let fp = Fp::from_u64((i + 200) as u64);
            let mut info = Info {
                title: format!("Original Book {}", i),
                author: format!("Original Author {}", i),
                file: FileInfo {
                    path: PathBuf::from(format!("/tmp/update{}.pdf", i)),
                    kind: Some(FileExtension::Pdf),
                    size: (i * 100) as u64,
                    ..Default::default()
                },
                ..Default::default()
            };
            libdb
                .insert_book(library_id, fp, &info)
                .await
                .expect("failed to insert book");

            info.title = format!("Updated Book {}", i);
            info.author = format!("Updated Author {}", i);
            books.push((fp, info));
        }

        let book_refs: Vec<(Fp, &Info)> = books.iter().map(|(fp, info)| (*fp, info)).collect();

        libdb
            .batch_update_books(library_id, &book_refs, BookStatus::Active)
            .await
            .expect("failed to batch update books");

        let all_books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        for (fp, info) in &books {
            let retrieved = all_books
                .iter()
                .find(|info| info.fp == Some(*fp))
                .cloned()
                .expect("book should exist");
            assert_eq!(retrieved.title, info.title);
            assert_eq!(retrieved.author, info.author);
        }
    }

    #[tokio::test]
    async fn test_delete_reading_state() {
        let (_db, libdb) = create_test_db().await;
        let fp = Fp::from_str("0000000000000006").unwrap();

        let info = Info {
            title: "Book".to_string(),
            author: "Author".to_string(),
            file: FileInfo {
                path: PathBuf::from("/tmp/book.pdf"),
                kind: Some(FileExtension::Pdf),
                size: 100,
                ..Default::default()
            },
            reader_info: Some(ReaderInfo {
                current_page: 10,
                pages_count: 50,
                ..Default::default()
            }),
            ..Default::default()
        };

        let library_id =
            register_test_library(&libdb, "/tmp/test_library10", "Test Library 10").await;
        libdb
            .insert_book(library_id, fp, &info)
            .await
            .expect("failed to insert book");

        let books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        let retrieved = books
            .iter()
            .find(|info| info.fp == Some(fp))
            .cloned()
            .unwrap();
        assert!(retrieved.reader_info.is_some());

        libdb
            .delete_reading_state(fp)
            .await
            .expect("failed to delete reading state");

        let books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        let retrieved = books
            .iter()
            .find(|info| info.fp == Some(fp))
            .cloned()
            .unwrap();
        assert!(retrieved.reader_info.is_none());
    }

    #[tokio::test]
    async fn test_thumbnail_crud() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library_thumbnails", "Thumbnail Library")
                .await;
        let fp = Fp::from_str("0000000000000007").unwrap();
        let data = vec![1, 2, 3, 4, 5];

        libdb
            .insert_book(
                library_id,
                fp,
                &make_info("thumbs/book.pdf", "Thumb Book", "Thumb Author"),
            )
            .await
            .expect("failed to insert book");

        let thumbnail = libdb
            .get_thumbnail(fp)
            .await
            .expect("failed to get thumbnail");
        assert!(thumbnail.is_none());

        libdb
            .save_thumbnail(fp, &data)
            .await
            .expect("failed to save thumbnail");

        let thumbnail = libdb
            .get_thumbnail(fp)
            .await
            .expect("failed to get thumbnail");
        assert_eq!(thumbnail, Some(data.clone()));

        libdb
            .delete_thumbnail(fp)
            .await
            .expect("failed to delete thumbnail");

        let thumbnail = libdb
            .get_thumbnail(fp)
            .await
            .expect("failed to get thumbnail");
        assert!(thumbnail.is_none());
    }

    #[tokio::test]
    async fn test_books_without_thumbnails() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(
            &libdb,
            "/tmp/test_library_thumbnails_missing",
            "Missing Thumbs Library",
        )
        .await;
        let fp1 = Fp::from_str("0000000000000008").unwrap();
        let fp2 = Fp::from_str("0000000000000009").unwrap();

        libdb
            .insert_book(
                library_id,
                fp1,
                &make_info("thumbs/book1.epub", "Thumb Book 1", "Thumb Author 1"),
            )
            .await
            .expect("failed to insert book 1");

        libdb
            .insert_book(
                library_id,
                fp2,
                &make_info("thumbs/book2.epub", "Thumb Book 2", "Thumb Author 2"),
            )
            .await
            .expect("failed to insert book 2");

        let missing = libdb.books_without_thumbnails(library_id).await.unwrap();
        assert_eq!(missing.len(), 2);
        assert!(missing.contains(&(fp1, PathBuf::from("thumbs/book1.epub"))));
        assert!(missing.contains(&(fp2, PathBuf::from("thumbs/book2.epub"))));

        libdb.save_thumbnail(fp1, &[1, 2, 3]).await.unwrap();

        let missing = libdb.books_without_thumbnails(library_id).await.unwrap();
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0], (fp2, PathBuf::from("thumbs/book2.epub")));

        libdb.save_thumbnail(fp2, &[4, 5, 6]).await.unwrap();

        let missing = libdb.books_without_thumbnails(library_id).await.unwrap();
        assert!(missing.is_empty());
    }

    #[tokio::test]
    async fn test_batch_delete_thumbnails() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(
            &libdb,
            "/tmp/test_library_batch_delete_thumbnails",
            "Batch Delete Thumbnails",
        )
        .await;
        let fp1 = Fp::from_str("00000000000000F1").unwrap();
        let fp2 = Fp::from_str("00000000000000F2").unwrap();
        let fp3 = Fp::from_str("00000000000000F3").unwrap();

        libdb
            .insert_book(
                library_id,
                fp1,
                &make_info("thumbs/one.pdf", "One", "Author One"),
            )
            .await
            .expect("failed to insert first book");
        libdb
            .insert_book(
                library_id,
                fp2,
                &make_info("thumbs/two.pdf", "Two", "Author Two"),
            )
            .await
            .expect("failed to insert second book");

        libdb
            .save_thumbnail(fp1, &[1, 2, 3])
            .await
            .expect("failed to save thumbnail 1");
        libdb
            .save_thumbnail(fp2, &[4, 5, 6])
            .await
            .expect("failed to save thumbnail 2");

        libdb
            .batch_delete_thumbnails(&[fp1, fp3])
            .await
            .expect("failed to batch delete thumbnails");

        assert!(
            libdb
                .get_thumbnail(fp1)
                .await
                .expect("failed to get thumbnail 1")
                .is_none()
        );
        assert_eq!(
            libdb
                .get_thumbnail(fp2)
                .await
                .expect("failed to get thumbnail 2"),
            Some(vec![4, 5, 6])
        );
    }

    #[tokio::test]
    async fn test_move_thumbnail() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library_move_thumbnail", "Move Thumbnail")
                .await;
        let from_fp = Fp::from_str("0000000000000008").unwrap();
        let to_fp = Fp::from_str("0000000000000009").unwrap();
        let data = vec![9, 8, 7, 6];

        libdb
            .insert_book(
                library_id,
                from_fp,
                &make_info("thumbs/from.pdf", "From Book", "From Author"),
            )
            .await
            .expect("failed to insert source book");
        libdb
            .insert_book(
                library_id,
                to_fp,
                &make_info("thumbs/to.pdf", "To Book", "To Author"),
            )
            .await
            .expect("failed to insert destination book");

        libdb
            .save_thumbnail(from_fp, &data)
            .await
            .expect("failed to save thumbnail");

        libdb
            .move_thumbnail(from_fp, to_fp)
            .await
            .expect("failed to move thumbnail");

        let old_thumbnail = libdb
            .get_thumbnail(from_fp)
            .await
            .expect("failed to get old thumbnail");
        assert!(old_thumbnail.is_none());

        let new_thumbnail = libdb
            .get_thumbnail(to_fp)
            .await
            .expect("failed to get new thumbnail");
        assert_eq!(new_thumbnail, Some(data));
    }

    #[tokio::test]
    async fn test_batch_move_thumbnails() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(
            &libdb,
            "/tmp/test_library_batch_move_thumbnails",
            "Batch Move Thumbnails",
        )
        .await;
        let from_fp1 = Fp::from_str("0000000000000101").unwrap();
        let to_fp1 = Fp::from_str("0000000000000102").unwrap();
        let from_fp2 = Fp::from_str("0000000000000103").unwrap();
        let to_fp2 = Fp::from_str("0000000000000104").unwrap();

        libdb
            .insert_book(
                library_id,
                from_fp1,
                &make_info("thumbs/from1.pdf", "From 1", "Author 1"),
            )
            .await
            .expect("failed to insert source book 1");
        libdb
            .insert_book(
                library_id,
                to_fp1,
                &make_info("thumbs/to1.pdf", "To 1", "Author 1"),
            )
            .await
            .expect("failed to insert destination book 1");
        libdb
            .insert_book(
                library_id,
                from_fp2,
                &make_info("thumbs/from2.pdf", "From 2", "Author 2"),
            )
            .await
            .expect("failed to insert source book 2");
        libdb
            .insert_book(
                library_id,
                to_fp2,
                &make_info("thumbs/to2.pdf", "To 2", "Author 2"),
            )
            .await
            .expect("failed to insert destination book 2");

        libdb
            .save_thumbnail(from_fp1, &[1, 1, 1])
            .await
            .expect("failed to save thumbnail 1");
        libdb
            .save_thumbnail(from_fp2, &[2, 2, 2])
            .await
            .expect("failed to save thumbnail 2");

        libdb
            .batch_move_thumbnails(&[(from_fp1, to_fp1), (from_fp2, to_fp2)])
            .await
            .expect("failed to batch move thumbnails");

        assert!(
            libdb
                .get_thumbnail(from_fp1)
                .await
                .expect("failed to get old thumbnail 1")
                .is_none()
        );
        assert!(
            libdb
                .get_thumbnail(from_fp2)
                .await
                .expect("failed to get old thumbnail 2")
                .is_none()
        );
        assert_eq!(
            libdb
                .get_thumbnail(to_fp1)
                .await
                .expect("failed to get new thumbnail 1"),
            Some(vec![1, 1, 1])
        );
        assert_eq!(
            libdb
                .get_thumbnail(to_fp2)
                .await
                .expect("failed to get new thumbnail 2"),
            Some(vec![2, 2, 2])
        );
    }

    #[tokio::test]
    async fn test_list_book_handles_and_update_book_path() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library_handles", "Handles").await;

        let fp = Fp::from_str("0000000000000111").unwrap();
        libdb
            .insert_book(library_id, fp, &make_info("old/path.pdf", "Book", "Author"))
            .await
            .expect("failed to insert book");

        let handles = libdb
            .list_book_handles(library_id)
            .await
            .expect("failed to list handles");
        assert_eq!(handles.len(), 1);
        assert_eq!(handles[0].fp, fp);
        assert_eq!(handles[0].relat, PathBuf::from("old/path.pdf"));
        assert_eq!(handles[0].abs, PathBuf::from(""));

        libdb
            .update_book_path(
                library_id,
                fp,
                Path::new("new/path.pdf"),
                Path::new("/abs/new/path.pdf"),
            )
            .await
            .expect("failed to update book path");

        let updated = libdb
            .get_book_by_fingerprint(library_id, fp)
            .await
            .expect("failed to get updated book")
            .expect("book should exist");
        assert_eq!(updated.file.path, PathBuf::from("new/path.pdf"));
        assert_eq!(
            updated.file.absolute_path,
            PathBuf::from("/abs/new/path.pdf")
        );

        let handles = libdb
            .list_book_handles(library_id)
            .await
            .expect("failed to list handles after update");
        assert_eq!(handles.len(), 1);
        assert_eq!(handles[0].fp, fp);
        assert_eq!(handles[0].relat, PathBuf::from("new/path.pdf"));
        assert_eq!(handles[0].abs, PathBuf::from("/abs/new/path.pdf"));
    }

    #[tokio::test]
    async fn test_batch_update_book_paths() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library_batch_paths", "Batch Paths").await;

        let fp1 = Fp::from_str("0000000000000121").unwrap();
        let fp2 = Fp::from_str("0000000000000122").unwrap();

        libdb
            .insert_book(library_id, fp1, &make_info("old/one.pdf", "One", "Author"))
            .await
            .expect("failed to insert first book");
        libdb
            .insert_book(library_id, fp2, &make_info("old/two.pdf", "Two", "Author"))
            .await
            .expect("failed to insert second book");

        let fp1_mtime = UnixTimestamp::from(1_700_000_001);
        let fp1_size = FileSize::from(111);
        let fp2_mtime = UnixTimestamp::from(1_700_000_002);
        let fp2_size = FileSize::from(222);

        libdb
            .batch_update_book_paths(
                library_id,
                &[
                    PathUpdate {
                        fp: fp1,
                        relat: PathBuf::from("new/one.pdf"),
                        abs: PathBuf::from("/abs/new/one.pdf"),
                        mtime: Some(fp1_mtime),
                        file_size: Some(fp1_size),
                    },
                    PathUpdate {
                        fp: fp2,
                        relat: PathBuf::from("new/two.pdf"),
                        abs: PathBuf::from("/abs/new/two.pdf"),
                        mtime: Some(fp2_mtime),
                        file_size: Some(fp2_size),
                    },
                ],
            )
            .await
            .expect("failed to batch update book paths");

        let updated1 = libdb
            .get_book_by_fingerprint(library_id, fp1)
            .await
            .expect("failed to get first updated book")
            .expect("first book should exist");
        let updated2 = libdb
            .get_book_by_fingerprint(library_id, fp2)
            .await
            .expect("failed to get second updated book")
            .expect("second book should exist");

        assert_eq!(updated1.file.path, PathBuf::from("new/one.pdf"));
        assert_eq!(
            updated1.file.absolute_path,
            PathBuf::from("/abs/new/one.pdf")
        );
        assert_eq!(updated2.file.path, PathBuf::from("new/two.pdf"));
        assert_eq!(
            updated2.file.absolute_path,
            PathBuf::from("/abs/new/two.pdf")
        );

        let handles = libdb
            .list_book_handles(library_id)
            .await
            .expect("failed to list handles");
        let h1 = handles.iter().find(|h| h.fp == fp1).expect("missing fp1");
        let h2 = handles.iter().find(|h| h.fp == fp2).expect("missing fp2");
        assert_eq!(h1.mtime, Some(fp1_mtime));
        assert_eq!(h1.file_size, Some(fp1_size));
        assert_eq!(h2.mtime, Some(fp2_mtime));
        assert_eq!(h2.file_size, Some(fp2_size));
    }

    #[tokio::test]
    async fn test_batch_delete_books() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library11", "Test Library 11").await;

        let mut fps = Vec::new();
        for i in 1..=4 {
            let fp = Fp::from_u64((i + 300) as u64);
            let info = Info {
                title: format!("Delete Book {}", i),
                author: format!("Delete Author {}", i),
                file: FileInfo {
                    path: PathBuf::from(format!("/tmp/delete{}.pdf", i)),
                    kind: Some(FileExtension::Pdf),
                    size: (i * 100) as u64,
                    ..Default::default()
                },
                ..Default::default()
            };
            libdb
                .insert_book(library_id, fp, &info)
                .await
                .expect("failed to insert book");
            fps.push(fp);
        }

        let all_books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        assert_eq!(all_books.len(), 4);

        libdb
            .batch_delete_books(library_id, &fps[0..2])
            .await
            .expect("failed to batch delete books");

        let remaining_books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        assert_eq!(remaining_books.len(), 2);
        assert!(remaining_books.iter().all(|info| {
            let fp = info.fp.expect("book should have fingerprint");
            fp == fps[2] || fp == fps[3]
        }));
    }

    #[tokio::test]
    async fn test_batch_operations_with_empty_input() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library12", "Test Library 12").await;

        let empty_books: Vec<(Fp, &Info)> = Vec::new();
        let empty_fps: Vec<Fp> = Vec::new();

        libdb
            .batch_insert_books(library_id, &empty_books)
            .await
            .expect("empty batch insert should succeed");
        libdb
            .batch_update_books(library_id, &empty_books, BookStatus::Active)
            .await
            .expect("empty batch update should succeed");
        libdb
            .batch_delete_books(library_id, &empty_fps)
            .await
            .expect("empty batch delete should succeed");
    }

    #[tokio::test]
    async fn test_categories_round_trip() {
        let (_db, libdb) = create_test_db().await;
        let fp = Fp::from_u64(0x99);

        let info = Info {
            title: "Categorized Book".to_string(),
            author: "Cat Author".to_string(),
            file: FileInfo {
                path: PathBuf::from("/tmp/cat.pdf"),
                kind: Some(FileExtension::Pdf),
                size: 512,
                ..Default::default()
            },
            categories: ["Fiction", "Science", "History"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            ..Default::default()
        };

        let library_id = libdb
            .register_library("/tmp/test_library_cat", "Cat Library")
            .await
            .expect("failed to register library");
        libdb
            .insert_book(library_id, fp, &info)
            .await
            .expect("failed to insert book");

        let books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        let retrieved = books
            .iter()
            .find(|info| info.fp == Some(fp))
            .cloned()
            .expect("book should exist");

        assert_eq!(retrieved.categories, info.categories);
    }

    #[tokio::test]
    async fn test_categories_updated_on_update_book() {
        let (_db, libdb) = create_test_db().await;
        let fp = Fp::from_u64(0x9A);

        let mut info = Info {
            title: "Updateable Book".to_string(),
            author: "Update Author".to_string(),
            file: FileInfo {
                path: PathBuf::from("/tmp/upd_cat.pdf"),
                kind: Some(FileExtension::Pdf),
                size: 512,
                ..Default::default()
            },
            categories: ["OldCat"].iter().map(|s| s.to_string()).collect(),
            ..Default::default()
        };

        let library_id =
            register_test_library(&libdb, "/tmp/test_library_upd_cat", "Upd Cat Library").await;
        libdb
            .insert_book(library_id, fp, &info)
            .await
            .expect("failed to insert book");

        info.categories = ["NewCat1", "NewCat2"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        libdb
            .update_book(library_id, fp, &info, BookStatus::Active)
            .await
            .expect("failed to update book");

        let books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        let retrieved = books
            .iter()
            .find(|info| info.fp == Some(fp))
            .cloned()
            .expect("book should exist");

        assert_eq!(retrieved.categories, info.categories);
    }

    #[tokio::test]
    async fn most_recently_opened_reading_book_none_when_empty() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/mro_empty", "MRO Empty").await;
        assert!(
            libdb
                .most_recently_opened_reading_book(library_id)
                .await
                .expect("query failed")
                .is_none()
        );
    }

    #[tokio::test]
    async fn most_recently_opened_reading_book_none_when_only_finished() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/mro_finished", "MRO Finished").await;
        let fp = Fp::from_str("AA00000000000001").unwrap();
        let mut info = make_info("mro/finished.pdf", "Finished", "Author");
        info.reader_info = Some(ReaderInfo {
            current_page: 100,
            pages_count: 100,
            finished: true,
            ..Default::default()
        });
        libdb.insert_book(library_id, fp, &info).await.unwrap();

        assert!(
            libdb
                .most_recently_opened_reading_book(library_id)
                .await
                .expect("query failed")
                .is_none()
        );
    }

    #[tokio::test]
    async fn most_recently_opened_reading_book_returns_unfinished() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/mro_unfinished", "MRO Unfinished").await;

        let older_fp = Fp::from_str("AA00000000000002").unwrap();
        let newer_fp = Fp::from_str("AA00000000000003").unwrap();

        libdb
            .insert_book(
                library_id,
                older_fp,
                &make_info("mro/a.pdf", "Older Book", "Author"),
            )
            .await
            .unwrap();
        libdb
            .insert_book(
                library_id,
                newer_fp,
                &make_info("mro/b.pdf", "Newer Book", "Author"),
            )
            .await
            .unwrap();

        libdb
            .save_reading_state(older_fp, &unfinished_state_opened_at(timestamp(1)))
            .await
            .unwrap();
        libdb
            .save_reading_state(newer_fp, &unfinished_state_opened_at(timestamp(5)))
            .await
            .unwrap();

        let book = libdb
            .most_recently_opened_reading_book(library_id)
            .await
            .expect("query failed")
            .expect("an unfinished book should be returned");

        assert_eq!(
            book.fp,
            Some(newer_fp),
            "the most recently opened unfinished book must win"
        );
        assert!(
            !book
                .reader_info
                .expect("reading state should be present")
                .finished,
            "the returned book must be unfinished"
        );
    }

    #[tokio::test]
    async fn most_recently_opened_reading_book_skips_never_opened() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/mro_new", "MRO New").await;

        let fp = Fp::from_str("AA00000000000004").unwrap();
        libdb
            .insert_book(
                library_id,
                fp,
                &make_info("mro/new.pdf", "New Book", "Author"),
            )
            .await
            .unwrap();

        assert!(
            libdb
                .most_recently_opened_reading_book(library_id)
                .await
                .expect("query failed")
                .is_none()
        );
    }

    #[tokio::test]
    async fn compute_sort_keys_empty_library_is_noop() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/sort_empty", "Sort Empty").await;
        libdb
            .compute_sort_keys(library_id)
            .await
            .expect("compute failed");
    }

    /// The books are inserted out of alphabetical order, so a title rank that
    /// merely follows insertion order cannot pass the assertion below.
    #[tokio::test]
    async fn compute_sort_keys_assigns_ranks_to_all_books() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/sort_assign", "Sort Assign").await;

        for (i, title) in ["Charlie", "Alpha", "Bravo"].iter().enumerate() {
            let fp = Fp::from_str(&format!("BB{:014X}", i + 1)).unwrap();
            libdb
                .insert_book(
                    library_id,
                    fp,
                    &make_info(&format!("s/{i}.pdf"), title, "Author"),
                )
                .await
                .unwrap();
        }

        libdb
            .compute_sort_keys(library_id)
            .await
            .expect("compute failed");

        let (books, total) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Title, false, 10, 0)
            .await
            .expect("page_books failed");
        assert_eq!(total, 3);
        assert_eq!(
            books.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(),
            vec!["Alpha", "Bravo", "Charlie"],
            "compute_sort_keys must rank every book by title, not by insertion order"
        );
    }

    #[tokio::test]
    async fn insert_sort_rank_places_new_book_between_neighbours() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/sort_insert", "Sort Insert").await;

        let fp_a = Fp::from_str("CC00000000000001").unwrap();
        let fp_z = Fp::from_str("CC00000000000002").unwrap();
        let info_a = make_info("s/aardvark.pdf", "Aardvark", "Author");
        let info_z = make_info("s/zebra.pdf", "Zebra", "Author");

        libdb.insert_book(library_id, fp_a, &info_a).await.unwrap();
        libdb.insert_book(library_id, fp_z, &info_z).await.unwrap();
        libdb.compute_sort_keys(library_id).await.unwrap();

        let fp_m = Fp::from_str("CC00000000000003").unwrap();
        let info_m = make_info("s/mango.pdf", "Mango", "Author");
        libdb.insert_book(library_id, fp_m, &info_m).await.unwrap();
        libdb
            .insert_sort_rank(library_id, fp_m, &info_m)
            .await
            .unwrap();

        let (books, _) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Title, false, 10, 0)
            .await
            .expect("page_books failed");

        let titles: Vec<&str> = books.iter().map(|b| b.title.as_str()).collect();
        assert_eq!(
            titles,
            vec!["Aardvark", "Mango", "Zebra"],
            "the midpoint rank must place Mango between its neighbours"
        );
    }

    #[tokio::test]
    async fn series_ranks_use_natural_numbers_for_bulk_and_incremental_imports() {
        let (_db, libdb) = create_test_db().await;
        let id = register_test_library(&libdb, "/tmp/series", "Series").await;
        for (idx, series, number) in [
            (1, "B", "1"),
            (2, "A", "10.0"),
            (3, "A", ""),
            (4, "A", "2.0"),
            (5, "A", "Extra 10"),
            (6, "A", "Extra 2"),
        ] {
            let fp = Fp::from_str(&format!("{idx:016X}")).unwrap();
            let mut info = make_info(&format!("{idx}.epub"), "Book", "Author");
            info.series = series.into();
            info.number = number.into();
            libdb.insert_book(id, fp, &info).await.unwrap();
        }
        libdb.compute_sort_keys(id).await.unwrap();
        let fp = Fp::from_str("0000000000000007").unwrap();
        let mut info = make_info("7.epub", "Half volume", "Author");
        info.series = "A".into();
        info.number = "4.5".into();
        libdb.insert_book(id, fp, &info).await.unwrap();
        libdb.insert_sort_rank(id, fp, &info).await.unwrap();

        let (books, total) = libdb
            .page_books(id, Path::new(""), SortMethod::Series, false, 10, 0)
            .await
            .unwrap();
        assert_eq!(total, 7);
        let numbers: Vec<_> = books.iter().map(|book| book.number.as_str()).collect();
        assert_eq!(
            numbers,
            ["", "2.0", "4.5", "10.0", "Extra 2", "Extra 10", "1"]
        );
    }

    #[tokio::test]
    async fn opening_readded_library_migrates_untouched_files_and_keeps_excluded_progress() {
        use crate::helpers::Fingerprint;
        use crate::settings::{LibrarySettings, Settings};

        let (db, libdb) = create_test_db().await;
        let dir = tempfile::tempdir().unwrap();
        let id = register_test_library(&libdb, dir.path().to_str().unwrap(), "Series").await;
        let mut books = Vec::new();
        for (name, kind, number) in [
            ("ten.epub", FileExtension::Epub, "10.0"),
            ("two.pdf", FileExtension::Pdf, "2.0"),
        ] {
            let path = dir.path().join(name);
            tokio::fs::write(&path, number).await.unwrap();
            let fp = path.fingerprint().await.unwrap();
            let stamp = path.stamp().unwrap();
            let mut info = make_info(name, "Book", "Author");
            info.series = "Series".into();
            info.number = number.into();
            info.file.kind = Some(kind);
            info.file.size = number.len() as u64;
            info.file.mtime = stamp.mtime;
            info.file.absolute_path = path.clone();
            libdb.insert_book(id, fp, &info).await.unwrap();
            books.push((fp, path, stamp));
        }
        libdb.compute_sort_keys(id).await.unwrap();
        for (idx, (fp, _, _)) in books.iter().enumerate() {
            set_test_series_rank(&libdb, id, *fp, (idx as i64 + 1) * SORT_RANK_STRIDE).await;
        }
        let excluded_fp = books[1].0;
        libdb
            .save_reading_state(excluded_fp, &unfinished_state_opened_at(timestamp(1)))
            .await
            .unwrap();
        assert!(libdb.series_ranks_need_refresh(id).await.unwrap());

        let migration_id = crate::library::migrations::refresh_series_ranks::MIGRATION_ID;
        let scoped_id = format!("{migration_id}:{id}");
        let runner = db.migration_runner();
        let completed = runner.completed_ids().await.unwrap();
        assert!(completed.iter().any(|key| key == migration_id));
        assert!(!completed.contains(&scoped_id));

        let mut settings = Settings::default();
        settings.import.allowed_kinds.remove(&FileExtension::Pdf);
        settings.import.metadata_kinds.clear();
        settings.libraries = vec![LibrarySettings {
            path: dir.path().to_path_buf(),
            ..Default::default()
        }];
        let library =
            crate::library::Library::open(&settings.libraries[0], &db, &settings, Path::new(""))
                .await
                .unwrap();
        assert_eq!(library.library_id, id);
        assert!(runner.completed_ids().await.unwrap().contains(&scoped_id));

        let (ranked, total) = libdb
            .page_books(id, Path::new(""), SortMethod::Series, false, 10, 0)
            .await
            .unwrap();
        assert_eq!(total, 2);
        let numbers: Vec<_> = ranked.iter().map(|book| book.number.as_str()).collect();
        assert_eq!(numbers, ["2.0", "10.0"]);
        assert_eq!(ranked[0].fp, Some(excluded_fp));
        assert_eq!(ranked[0].reader.as_ref().unwrap().current_page, 10);
        for (fp, path, stamp) in books {
            assert!(path.stamp().unwrap().is_unchanged_from(&stamp));
            assert_eq!(path.fingerprint().await.unwrap(), fp);
        }
    }

    #[tokio::test]
    async fn startup_series_migration_rechecks_ranks_after_a_shared_book_changes() {
        use crate::device::test_device::TestDevice;
        use crate::encryption::Encryption;
        use crate::helpers::Fingerprint;
        use crate::settings::{LibrarySettings, Settings};
        use std::io::Write;

        let (db, libdb) = create_test_db().await;
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let id_a = register_test_library(&libdb, a.path().to_str().unwrap(), "A").await;
        let id_b = register_test_library(&libdb, b.path().to_str().unwrap(), "B").await;
        let archive = {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            zip.start_file("ComicInfo.xml", zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(b"<ComicInfo><Series>Series</Series><Number>3.0</Number></ComicInfo>")
                .unwrap();
            zip.finish().unwrap().into_inner()
        };

        let name = "shared.cbz";
        let mut shared = make_info(name, "Shared", "");
        shared.series = "Series".into();
        shared.number = "1.0".into();
        shared.file.kind = Some(FileExtension::Cbz);
        shared.file.size = archive.len() as u64;
        shared.file.absolute_path = a.path().join(name);
        tokio::fs::write(&shared.file.absolute_path, &archive)
            .await
            .unwrap();
        let fp = shared.file.absolute_path.fingerprint().await.unwrap();
        libdb.insert_book(id_a, fp, &shared).await.unwrap();
        shared.file.absolute_path = b.path().join(name);
        tokio::fs::write(&shared.file.absolute_path, &archive)
            .await
            .unwrap();
        libdb.link_book_to_library(id_b, fp, &shared).await.unwrap();

        for (id, dir, bytes) in [(id_a, &a, b"A"), (id_b, &b, b"B")] {
            let mut other = make_info("other.epub", "Other", "");
            other.series = "Series".into();
            other.number = "2.0".into();
            other.file.absolute_path = dir.path().join(&other.file.path);
            other.file.size = bytes.len() as u64;
            tokio::fs::write(&other.file.absolute_path, bytes)
                .await
                .unwrap();
            let other_fp = other.file.absolute_path.fingerprint().await.unwrap();
            libdb.insert_book(id, other_fp, &other).await.unwrap();
            libdb.compute_sort_keys(id).await.unwrap();
        }
        set_test_series_rank(&libdb, id_b, fp, 3 * SORT_RANK_STRIDE).await;
        assert!(!libdb.series_ranks_need_refresh(id_a).await.unwrap());
        assert!(libdb.series_ranks_need_refresh(id_b).await.unwrap());
        tokio::fs::write(a.path().join("not-imported.epub"), b"unscanned")
            .await
            .unwrap();

        let mut settings = Settings::default();
        settings.import.metadata_kinds = [FileExtension::Cbz].into_iter().collect();
        settings.libraries = [a.path(), b.path()]
            .into_iter()
            .map(|path| LibrarySettings {
                path: path.to_path_buf(),
                ..Default::default()
            })
            .collect();
        sqlx::query("DELETE FROM _cadmus_migrations WHERE id = ?")
            .bind(crate::library::migrations::refresh_series_ranks::MIGRATION_ID)
            .execute(&libdb.pool)
            .await
            .unwrap();
        db.migration_runner()
            .run_all(
                &TestDevice::new(),
                &mut settings,
                &Encryption::development(),
            )
            .await
            .unwrap();

        for id in [id_a, id_b] {
            let rows = libdb.fetch_series_sort_rows(id, "").await.unwrap();
            let numbers: Vec<_> = rows.iter().map(|row| row.number.as_str()).collect();
            assert_eq!(numbers, ["2.0", "3.0"]);
        }
    }

    #[tokio::test]
    async fn startup_migration_imports_only_libraries_with_stale_series_ranks() {
        use crate::device::test_device::TestDevice;
        use crate::encryption::Encryption;
        use crate::helpers::Fingerprint;
        use crate::settings::{LibrarySettings, Settings};

        let (db, libdb) = create_test_db().await;
        let mut settings = Settings::default();
        settings.import.metadata_kinds.clear();
        let mut ids = Vec::new();
        let mut dirs = Vec::new();
        for numbers in [
            ["1.0", "10.0", "2.0"],
            ["1.0", "2.0", "10.0"],
            ["1.0", "2.0", "10.0"],
        ] {
            let dir = tempfile::tempdir().unwrap();
            let id = register_test_library(&libdb, dir.path().to_str().unwrap(), "Series").await;
            let mut fingerprints = Vec::new();
            for (idx, number) in numbers.into_iter().enumerate() {
                let name = format!("{idx}.epub");
                let path = dir.path().join(&name);
                let contents = format!("{}:{number}", ids.len());
                tokio::fs::write(&path, &contents).await.unwrap();
                let fp = path.fingerprint().await.unwrap();
                let title = if ids.len() == 2 {
                    ["9007199254740993", "9007199254740992", "9007199254740994"][idx]
                } else {
                    number
                };
                let mut info = make_info(&name, title, "Author");
                info.file.absolute_path = path;
                info.file.size = contents.len() as u64;
                info.series = "Series".into();
                info.number = number.into();
                libdb.insert_book(id, fp, &info).await.unwrap();
                if number == "2.0" {
                    libdb
                        .save_reading_state(fp, &unfinished_state_opened_at(timestamp(1)))
                        .await
                        .unwrap();
                }
                fingerprints.push(fp);
            }
            libdb.compute_sort_keys(id).await.unwrap();
            for (idx, fp) in fingerprints.iter().enumerate() {
                let rank = (idx as i64 + 1) * 17;
                let fp_str = fp.to_string();
                sqlx::query!(
                    "UPDATE library_books SET sort_series = ? WHERE library_id = ? AND book_fingerprint = ?",
                    rank, id, fp_str
                )
                .execute(&libdb.pool)
                .await
                .unwrap();
                if ids.len() == 2 {
                    let title_rank = Some(rank);
                    sqlx::query!(
                        "UPDATE library_books SET sort_title = ? WHERE library_id = ? AND book_fingerprint = ?",
                        title_rank, id, fp_str
                    )
                    .execute(&libdb.pool)
                    .await
                    .unwrap();
                }
            }
            settings.libraries.push(LibrarySettings {
                path: dir.path().to_path_buf(),
                ..Default::default()
            });
            ids.push(id);
            dirs.push(dir);
        }

        assert!(libdb.series_ranks_need_refresh(ids[0]).await.unwrap());
        assert!(!libdb.series_ranks_need_refresh(ids[1]).await.unwrap());
        assert!(!libdb.series_ranks_need_refresh(ids[2]).await.unwrap());
        assert!(libdb.natural_ranks_need_refresh(ids[2]).await.unwrap());
        tokio::fs::write(dirs[2].path().join("new.epub"), "new")
            .await
            .unwrap();
        sqlx::query("DELETE FROM _cadmus_migrations WHERE id = ?")
            .bind(crate::library::migrations::refresh_series_ranks::MIGRATION_ID)
            .execute(&libdb.pool)
            .await
            .unwrap();
        let runner = db.migration_runner();
        let device = TestDevice::new();
        let encryption = Encryption::development();
        runner
            .run_all(&device, &mut settings, &encryption)
            .await
            .unwrap();

        let (books, _) = libdb
            .page_books(ids[0], Path::new(""), SortMethod::Series, false, 10, 0)
            .await
            .unwrap();
        let numbers: Vec<_> = books.iter().map(|book| book.number.as_str()).collect();
        assert_eq!(numbers, ["1.0", "2.0", "10.0"]);
        assert_eq!(books[1].reader.as_ref().unwrap().current_page, 10);
        let clean = libdb.fetch_series_sort_rows(ids[1], "").await.unwrap();
        assert_eq!(
            clean
                .iter()
                .map(|row| row.sort_series.unwrap())
                .collect::<Vec<_>>(),
            [17, 34, 51]
        );
        let (titles, total) = libdb
            .page_books(ids[2], Path::new(""), SortMethod::Title, false, 10, 0)
            .await
            .unwrap();
        assert_eq!(total, 3);
        assert_eq!(
            titles
                .iter()
                .map(|book| book.title.as_str())
                .collect::<Vec<_>>(),
            ["9007199254740992", "9007199254740993", "9007199254740994"]
        );

        tokio::fs::write(dirs[0].path().join("new.epub"), "new")
            .await
            .unwrap();
        runner
            .run_all(&device, &mut settings, &encryption)
            .await
            .unwrap();
        let (_, total) = libdb
            .page_books(ids[0], Path::new(""), SortMethod::Series, false, 10, 0)
            .await
            .unwrap();
        assert_eq!(total, 3);
    }

    /// Alpha and Beta start as adjacent stride ranks; each inserted `Am*` book
    /// halves the gap between its neighbours until a midpoint no longer fits,
    /// which forces `insert_sort_rank` to fall back to `compute_sort_keys`.
    #[tokio::test]
    async fn insert_sort_rank_falls_back_to_full_recompute_when_gaps_exhausted() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/sort_exhaust", "Sort Exhaust").await;

        let fp_a = Fp::from_str("DD00000000000001").unwrap();
        let fp_b = Fp::from_str("DD00000000000002").unwrap();
        libdb
            .insert_book(library_id, fp_a, &make_info("s/a.pdf", "Alpha", "Author"))
            .await
            .unwrap();
        libdb
            .insert_book(library_id, fp_b, &make_info("s/b.pdf", "Beta", "Author"))
            .await
            .unwrap();
        libdb.compute_sort_keys(library_id).await.unwrap();

        for i in 1u64..=12 {
            let fp = Fp::from_str(&format!("DD{:014X}", i + 10)).unwrap();
            let title = format!("Am{i:012}");
            let info = make_info(&format!("s/am{i}.pdf"), &title, "Author");
            libdb.insert_book(library_id, fp, &info).await.unwrap();
            libdb.insert_sort_rank(library_id, fp, &info).await.unwrap();
        }

        let rows = libdb
            .fetch_title_sort_rows(library_id, "")
            .await
            .expect("fetch title sort rows");
        let titles: Vec<String> = rows.iter().map(|row| row.title.clone()).collect();
        let mut expected = vec!["Alpha".to_string()];
        expected.extend((1..=12).map(|i| format!("Am{i:012}")));
        expected.push("Beta".to_string());
        assert_eq!(
            titles, expected,
            "the fallback must leave every book in title order"
        );

        let beta_rank = rows
            .iter()
            .find(|row| row.title == "Beta")
            .and_then(|row| row.sort_title);
        assert!(
            beta_rank.is_some_and(|rank| rank > 2 * SORT_RANK_STRIDE),
            "Beta's rank must be re-spread by the full recompute; got {beta_rank:?}"
        );
    }

    struct PagingBook {
        path: &'static str,
        title: &'static str,
        author: &'static str,
        year: &'static str,
        kind: &'static str,
        size: u64,
        pages: usize,
        added: NaiveDateTime,
        opened: NaiveDateTime,
    }

    /// Seeds three books whose `added` and `opened` timestamps each order them
    /// differently from both their titles and their insertion order.
    async fn insert_books_for_paging(libdb: &Db, library_id: i64) {
        let books = [
            PagingBook {
                path: "p/a.pdf",
                title: "Alpha",
                author: "Zelda",
                year: "2020",
                kind: "epub",
                size: 500,
                pages: 100,
                added: timestamp(3),
                opened: timestamp(2),
            },
            PagingBook {
                path: "p/b.pdf",
                title: "Beta",
                author: "Alpha",
                year: "2019",
                kind: "pdf",
                size: 300,
                pages: 50,
                added: timestamp(1),
                opened: timestamp(3),
            },
            PagingBook {
                path: "p/c.pdf",
                title: "Gamma",
                author: "Mia",
                year: "2021",
                kind: "epub",
                size: 700,
                pages: 200,
                added: timestamp(2),
                opened: timestamp(1),
            },
        ];
        for (i, book) in books.iter().enumerate() {
            let fp = Fp::from_str(&format!("EE{:014X}", i + 1)).unwrap();
            let mut info = make_info(book.path, book.title, book.author);
            info.year = book.year.to_string();
            info.file.kind = Some(book.kind.parse().unwrap());
            info.file.size = book.size;
            info.added = book.added;
            info.reader_info = Some(ReaderInfo {
                current_page: book.pages / 2,
                pages_count: book.pages,
                opened: book.opened,
                ..Default::default()
            });
            libdb.insert_book(library_id, fp, &info).await.unwrap();
        }
        libdb.compute_sort_keys(library_id).await.unwrap();
    }

    #[tokio::test]
    async fn page_books_excludes_empty_file_path() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/pb_empty_path", "PB Empty Path").await;

        let valid_fp = Fp::from_str("EE00000000000001").unwrap();
        libdb
            .insert_book(
                library_id,
                valid_fp,
                &make_info("valid/book.pdf", "Visible", "Author"),
            )
            .await
            .unwrap();

        let empty_path_fp = Fp::from_str("EE00000000000002").unwrap();
        let mut bad = make_info("", "Ghost", "Author");
        bad.file.path = PathBuf::new();
        libdb
            .insert_book(library_id, empty_path_fp, &bad)
            .await
            .unwrap();

        libdb.compute_sort_keys(library_id).await.unwrap();

        let (books, total) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Title, false, 10, 0)
            .await
            .expect("page_books failed");

        assert_eq!(total, 1);
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].title, "Visible");
    }

    #[tokio::test]
    async fn page_books_sort_by_author() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/pb_author", "PB Author").await;
        insert_books_for_paging(&libdb, library_id).await;

        let (books, total) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Author, false, 10, 0)
            .await
            .unwrap();
        assert_eq!(total, 3);
        assert_eq!(books[0].author, "Alpha");
    }

    #[tokio::test]
    async fn page_books_sort_by_year() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/pb_year", "PB Year").await;
        insert_books_for_paging(&libdb, library_id).await;

        let (books, _) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Year, false, 10, 0)
            .await
            .unwrap();
        assert_eq!(books[0].year, "2019");
    }

    #[tokio::test]
    async fn page_books_sort_by_size() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/pb_size", "PB Size").await;
        insert_books_for_paging(&libdb, library_id).await;

        let (books, _) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Size, false, 10, 0)
            .await
            .unwrap();
        assert_eq!(books[0].file.size, 300);
    }

    #[tokio::test]
    async fn page_books_sort_by_kind() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/pb_kind", "PB Kind").await;
        insert_books_for_paging(&libdb, library_id).await;

        let (books, _) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Kind, false, 10, 0)
            .await
            .unwrap();
        assert_eq!(
            books[0].file.kind,
            Some(FileExtension::Epub),
            "epub sorts before pdf"
        );
    }

    #[tokio::test]
    async fn page_books_sort_by_pages() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/pb_pages", "PB Pages").await;
        insert_books_for_paging(&libdb, library_id).await;

        let (books, _) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Pages, false, 10, 0)
            .await
            .unwrap();
        assert_eq!(books[0].reader_info.as_ref().unwrap().pages_count, 50);
    }

    #[tokio::test]
    async fn page_books_sort_by_opened() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/pb_opened", "PB Opened").await;
        insert_books_for_paging(&libdb, library_id).await;

        let (books, total) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Opened, false, 10, 0)
            .await
            .unwrap();
        assert_eq!(total, 3);
        assert_eq!(
            books.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(),
            vec!["Gamma", "Alpha", "Beta"],
            "Opened sorts by the opened timestamp, oldest first"
        );
    }

    #[tokio::test]
    async fn page_books_sort_by_opened_keeps_books_without_reading_state() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/pb_opened_null", "PB Opened Null").await;

        let fp = Fp::from_str("EE000000000000F0").unwrap();
        libdb
            .insert_book(
                library_id,
                fp,
                &make_info("p/no_state.pdf", "No State", "Author"),
            )
            .await
            .unwrap();

        let (books, total) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Opened, false, 10, 0)
            .await
            .unwrap();
        assert_eq!(total, 1);
        assert_eq!(
            books.len(),
            1,
            "a book with a NULL opened timestamp must still be paged"
        );
    }

    #[tokio::test]
    async fn page_books_sort_by_added() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/pb_added", "PB Added").await;
        insert_books_for_paging(&libdb, library_id).await;

        let (books, _) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Added, false, 10, 0)
            .await
            .unwrap();
        assert_eq!(
            books.iter().map(|b| b.title.as_str()).collect::<Vec<_>>(),
            vec!["Beta", "Gamma", "Alpha"],
            "Added sorts by the added_at timestamp, oldest first"
        );
    }

    #[tokio::test]
    async fn page_books_sort_by_status() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/pb_status", "PB Status").await;

        let fp_new = Fp::from_str("FF00000000000001").unwrap();
        let fp_reading = Fp::from_str("FF00000000000002").unwrap();
        let fp_finished = Fp::from_str("FF00000000000003").unwrap();

        libdb
            .insert_book(library_id, fp_new, &make_info("s/new.pdf", "New", "A"))
            .await
            .unwrap();

        let mut reading = make_info("s/reading.pdf", "Reading", "A");
        reading.reader_info = Some(ReaderInfo {
            current_page: 10,
            pages_count: 100,
            finished: false,
            ..Default::default()
        });
        libdb
            .insert_book(library_id, fp_reading, &reading)
            .await
            .unwrap();

        let mut finished = make_info("s/finished.pdf", "Finished", "A");
        finished.reader_info = Some(ReaderInfo {
            current_page: 100,
            pages_count: 100,
            finished: true,
            ..Default::default()
        });
        libdb
            .insert_book(library_id, fp_finished, &finished)
            .await
            .unwrap();

        let (books, _) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Status, false, 10, 0)
            .await
            .unwrap();
        assert_eq!(books.len(), 3);
        assert_eq!(
            books[0].title, "Finished",
            "Finished sorts first in ascending status order"
        );
    }

    #[tokio::test]
    async fn page_books_sort_by_progress() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/pb_progress", "PB Progress").await;

        let fp_finished = Fp::from_str("FE00000000000001").unwrap();
        let fp_reading = Fp::from_str("FE00000000000002").unwrap();

        let mut finished = make_info("s/fin.pdf", "Finished", "A");
        finished.reader_info = Some(ReaderInfo {
            current_page: 100,
            pages_count: 100,
            finished: true,
            ..Default::default()
        });
        libdb
            .insert_book(library_id, fp_finished, &finished)
            .await
            .unwrap();

        let mut reading = make_info("s/read.pdf", "Reading", "A");
        reading.reader_info = Some(ReaderInfo {
            current_page: 50,
            pages_count: 100,
            finished: false,
            ..Default::default()
        });
        libdb
            .insert_book(library_id, fp_reading, &reading)
            .await
            .unwrap();

        let (books, _) = libdb
            .page_books(
                library_id,
                Path::new(""),
                SortMethod::Progress,
                false,
                10,
                0,
            )
            .await
            .unwrap();
        assert_eq!(books.len(), 2);
        assert_eq!(books[0].title, "Finished");
    }

    #[tokio::test]
    async fn page_books_reverse_order() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/pb_reverse", "PB Reverse").await;
        insert_books_for_paging(&libdb, library_id).await;

        let (asc, _) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Title, false, 10, 0)
            .await
            .unwrap();
        let (desc, _) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Title, true, 10, 0)
            .await
            .unwrap();

        assert_eq!(asc[0].title, desc[desc.len() - 1].title);
        assert_eq!(asc[asc.len() - 1].title, desc[0].title);
    }

    #[tokio::test]
    async fn page_books_pagination_offset() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/pb_pagination", "PB Pagination").await;
        insert_books_for_paging(&libdb, library_id).await;
        libdb.compute_sort_keys(library_id).await.unwrap();

        let (page1, total) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Title, false, 2, 0)
            .await
            .unwrap();
        let (page2, _) = libdb
            .page_books(library_id, Path::new(""), SortMethod::Title, false, 2, 2)
            .await
            .unwrap();

        assert_eq!(total, 3);
        assert_eq!(page1.len(), 2);
        assert_eq!(page2.len(), 1);
        assert_ne!(page1[0].title, page2[0].title);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_zoom_mode_none_returns_none() {
        assert!(Db::parse_zoom_mode(None).is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_zoom_mode_invalid_json_returns_none() {
        assert!(Db::parse_zoom_mode(Some(&"not-valid-json".to_string())).is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_scroll_mode_none_returns_none() {
        assert!(Db::parse_scroll_mode(None).is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_scroll_mode_invalid_json_returns_none() {
        assert!(Db::parse_scroll_mode(Some(&"{{bad}}".to_string())).is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_text_align_none_returns_none() {
        assert!(Db::parse_text_align(None).is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_text_align_invalid_json_returns_none() {
        assert!(Db::parse_text_align(Some(&"???".to_string())).is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_cropping_margins_none_returns_none() {
        assert!(Db::parse_cropping_margins(None).is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_cropping_margins_invalid_json_returns_none() {
        assert!(Db::parse_cropping_margins(Some(&"bad".to_string())).is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_page_names_none_returns_empty_map() {
        assert!(Db::parse_page_names(None).is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_page_names_invalid_json_returns_empty_map() {
        assert!(Db::parse_page_names(Some(&"!".to_string())).is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_bookmarks_none_returns_empty_set() {
        assert!(Db::parse_bookmarks(None).is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_bookmarks_invalid_json_returns_empty_set() {
        assert!(Db::parse_bookmarks(Some(&"!".to_string())).is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_annotations_none_returns_empty_vec() {
        assert!(Db::parse_annotations(None).is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_annotations_invalid_json_returns_empty_vec() {
        assert!(Db::parse_annotations(Some(&"!".to_string())).is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_page_offset_both_some_returns_point() {
        let p = Db::parse_page_offset(Some(3), Some(7));
        assert!(p.is_some());
        let p = p.unwrap();
        assert_eq!(p.x, 3);
        assert_eq!(p.y, 7);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn parse_page_offset_one_none_returns_none() {
        assert!(Db::parse_page_offset(Some(1), None).is_none());
        assert!(Db::parse_page_offset(None, Some(1)).is_none());
        assert!(Db::parse_page_offset(None, None).is_none());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn extract_authors_none_returns_empty_string() {
        assert_eq!(Db::extract_authors(None), "");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn extract_authors_comma_separated_joins_with_space() {
        assert_eq!(
            Db::extract_authors(Some("Alice,Bob,Carol".to_string())),
            "Alice, Bob, Carol"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn extract_categories_none_returns_empty_set() {
        assert!(Db::extract_categories(None).is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn extract_categories_filters_empty_strings() {
        let cats = Db::extract_categories(Some(",Fiction,,Science,".to_string()));
        assert_eq!(cats.len(), 2);
        assert!(cats.contains("Fiction"));
        assert!(cats.contains("Science"));
    }

    #[tokio::test]
    async fn test_batch_insert_with_reading_state() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_library13", "Test Library 13").await;

        let mut books = Vec::new();
        for i in 1..=3 {
            let fp = Fp::from_u64((i + 400) as u64);
            let reader_info = ReaderInfo {
                current_page: i * 10,
                pages_count: i * 100,
                finished: i % 2 == 0,
                ..Default::default()
            };
            let info = Info {
                title: format!("Book with State {}", i),
                author: format!("State Author {}", i),
                file: FileInfo {
                    path: PathBuf::from(format!("/tmp/state{}.pdf", i)),
                    kind: Some(FileExtension::Pdf),
                    size: (i * 100) as u64,
                    ..Default::default()
                },
                reader_info: Some(reader_info),
                ..Default::default()
            };

            books.push((fp, info));
        }

        let book_refs: Vec<(Fp, &Info)> = books.iter().map(|(fp, info)| (*fp, info)).collect();

        libdb
            .batch_insert_books(library_id, &book_refs)
            .await
            .expect("failed to batch insert books with reading state");

        let all_books = libdb
            .get_all_books(library_id)
            .await
            .expect("failed to get books");
        for (fp, info) in &books {
            let retrieved = all_books
                .iter()
                .find(|info| info.fp == Some(*fp))
                .cloned()
                .expect("book should exist");
            assert_eq!(retrieved.title, info.title);

            assert!(
                retrieved.reader_info.is_some(),
                "reading state should exist"
            );
            let retrieved_state = retrieved.reader_info.unwrap();
            let original_state = info.reader_info.as_ref().unwrap();
            assert_eq!(retrieved_state.current_page, original_state.current_page);
            assert_eq!(retrieved_state.pages_count, original_state.pages_count);
            assert_eq!(retrieved_state.finished, original_state.finished);
        }
    }

    #[tokio::test]
    async fn delete_books_with_disallowed_kinds_removes_wrong_kind() {
        use crate::document::file_extension::FileExtension;

        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_disallowed_kinds", "Disallowed Kinds").await;

        let epub_fp = Fp::from_u64(9001);
        let pdf_fp = Fp::from_u64(9002);

        let epub_info = Info {
            title: "Epub Book".to_string(),
            file: FileInfo {
                path: PathBuf::from("book.epub"),
                kind: Some(FileExtension::Epub),
                size: 100,
                ..Default::default()
            },
            ..Default::default()
        };
        let pdf_info = Info {
            title: "Pdf Book".to_string(),
            file: FileInfo {
                path: PathBuf::from("book.pdf"),
                kind: Some(FileExtension::Pdf),
                size: 200,
                ..Default::default()
            },
            ..Default::default()
        };

        libdb
            .batch_insert_books(library_id, &[(epub_fp, &epub_info), (pdf_fp, &pdf_info)])
            .await
            .expect("insert books");

        let mut allowed = FxHashSet::default();
        allowed.insert(FileExtension::Epub);

        let purged = libdb
            .delete_books_with_disallowed_kinds(library_id, &allowed)
            .await
            .expect("purge disallowed");

        assert_eq!(purged, vec![pdf_fp], "only pdf should be purged");

        let handles = libdb.list_book_handles(library_id).await.expect("handles");
        let fps: Vec<Fp> = handles.iter().map(|h| h.fp).collect();

        assert!(fps.contains(&epub_fp), "epub should remain");
        assert!(!fps.contains(&pdf_fp), "pdf should be gone");
    }

    #[tokio::test]
    async fn purge_disallowed_books_and_thumbnails_rolls_back_on_error_after_books() {
        use crate::document::file_extension::FileExtension;

        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(
            &libdb,
            "/tmp/test_disallowed_kinds_atomic",
            "Disallowed Kinds Atomic",
        )
        .await;

        let epub_fp = Fp::from_u64(9011);
        let pdf_fp = Fp::from_u64(9012);

        let epub_info = Info {
            title: "Epub Book".to_string(),
            file: FileInfo {
                path: PathBuf::from("book.epub"),
                kind: Some(FileExtension::Epub),
                size: 100,
                ..Default::default()
            },
            ..Default::default()
        };
        let pdf_info = Info {
            title: "Pdf Book".to_string(),
            file: FileInfo {
                path: PathBuf::from("book.pdf"),
                kind: Some(FileExtension::Pdf),
                size: 200,
                ..Default::default()
            },
            ..Default::default()
        };

        libdb
            .batch_insert_books(library_id, &[(epub_fp, &epub_info), (pdf_fp, &pdf_info)])
            .await
            .expect("insert books");
        libdb
            .save_thumbnail(pdf_fp, b"pdf-thumb")
            .await
            .expect("save thumbnail");

        let mut allowed = FxHashSet::default();
        allowed.insert(FileExtension::Epub);

        let _fail = super::purge_fail_point::arm();
        let err = libdb
            .purge_disallowed_books_and_thumbnails(library_id, &allowed)
            .await
            .expect_err("injected failure should abort the transaction");
        assert!(
            err.to_string().contains("injected failure"),
            "unexpected error: {err}"
        );

        let handles = libdb.list_book_handles(library_id).await.expect("handles");
        let fps: Vec<Fp> = handles.iter().map(|h| h.fp).collect();
        assert!(fps.contains(&epub_fp), "epub should remain");
        assert!(
            fps.contains(&pdf_fp),
            "pdf book should remain after rollback"
        );
        assert_eq!(
            libdb.get_thumbnail(pdf_fp).await.expect("thumbnail"),
            Some(b"pdf-thumb".to_vec()),
            "thumbnail should remain after rollback"
        );
    }

    async fn handle_fps(libdb: &Db, library_id: i64) -> Vec<Fp> {
        let mut fps: Vec<Fp> = libdb
            .list_book_handles(library_id)
            .await
            .expect("handles")
            .into_iter()
            .map(|h| h.fp)
            .collect();
        fps.sort_by_key(|fp| fp.to_string());
        fps
    }

    async fn flush_relocation(
        libdb: &Db,
        library_id: i64,
        old_fp: Fp,
        new_fp: Fp,
        new_info: &Info,
    ) -> Result<(), Error> {
        libdb
            .flush_import_scan(
                library_id,
                super::ImportFlush {
                    thumbnails_to_delete: &[old_fp],
                    books_to_insert: &[(new_fp, new_info)],
                    books_to_update: &[],
                    books_to_link: &[],
                    path_updates: &[],
                    books_to_delete: &[old_fp],
                    sort_keys_dirty: true,
                },
            )
            .await
    }

    #[tokio::test]
    async fn flush_import_scan_keeps_relocated_book_and_thumbnail_on_error_after_delete() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/flush_reloc", "Flush Reloc").await;

        let old_fp = Fp::from_u64(9201);
        let new_fp = Fp::from_u64(9202);
        let old_info = make_info("old.epub", "Old Title", "Author");
        let new_info = make_info("new.epub", "New Title", "Author");

        libdb
            .batch_insert_books(library_id, &[(old_fp, &old_info)])
            .await
            .expect("insert old");
        libdb
            .save_thumbnail(old_fp, b"old-thumb")
            .await
            .expect("save thumbnail");

        let _fail = super::flush_fail_point::arm(super::flush_fail_point::Point::AfterThumbnails);
        let err = flush_relocation(&libdb, library_id, old_fp, new_fp, &new_info)
            .await
            .expect_err("injected failure");
        assert!(err.to_string().contains("injected failure"), "{err}");

        assert_eq!(handle_fps(&libdb, library_id).await, vec![old_fp]);
        assert_eq!(
            libdb.get_thumbnail(old_fp).await.expect("thumbnail"),
            Some(b"old-thumb".to_vec())
        );
        assert!(
            libdb
                .get_thumbnail(new_fp)
                .await
                .expect("new thumb")
                .is_none(),
            "new fingerprint must not exist after rollback"
        );
    }

    #[tokio::test]
    async fn flush_import_scan_keeps_sort_keys_on_error_before_recompute() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/flush_sort", "Flush Sort").await;

        let a = Fp::from_u64(9301);
        let b = Fp::from_u64(9302);
        let c = Fp::from_u64(9303);
        let a_info = make_info("a.epub", "Alpha", "Author");
        let b_info = make_info("b.epub", "Beta", "Author");
        let c_info = make_info("c.epub", "Gamma", "Author");

        libdb
            .batch_insert_books(library_id, &[(a, &a_info), (b, &b_info)])
            .await
            .expect("insert");
        libdb.compute_sort_keys(library_id).await.expect("sort");
        let titles_before: Vec<String> = libdb
            .get_all_books(library_id)
            .await
            .expect("books")
            .into_iter()
            .map(|info| info.title)
            .collect();

        let _fail = super::flush_fail_point::arm(super::flush_fail_point::Point::BeforeSortKeys);
        let err = libdb
            .flush_import_scan(
                library_id,
                super::ImportFlush {
                    thumbnails_to_delete: &[],
                    books_to_insert: &[(c, &c_info)],
                    books_to_update: &[],
                    books_to_link: &[],
                    path_updates: &[],
                    books_to_delete: &[],
                    sort_keys_dirty: true,
                },
            )
            .await
            .expect_err("injected failure");
        assert!(err.to_string().contains("injected failure"), "{err}");

        assert_eq!(handle_fps(&libdb, library_id).await, vec![a, b]);
        let titles_after: Vec<String> = libdb
            .get_all_books(library_id)
            .await
            .expect("books")
            .into_iter()
            .map(|info| info.title)
            .collect();
        assert_eq!(titles_after, titles_before);
    }

    #[tokio::test]
    async fn flush_import_scan_converges_after_interrupted_then_complete_run() {
        let (_db, libdb) = create_test_db().await;
        let library_id = register_test_library(&libdb, "/tmp/flush_conv", "Flush Conv").await;

        let old_fp = Fp::from_u64(9401);
        let new_fp = Fp::from_u64(9402);
        let old_info = make_info("old.epub", "Old Title", "Author");
        let new_info = make_info("new.epub", "New Title", "Author");

        libdb
            .batch_insert_books(library_id, &[(old_fp, &old_info)])
            .await
            .expect("insert old");
        libdb
            .save_thumbnail(old_fp, b"old-thumb")
            .await
            .expect("save thumbnail");

        {
            let (_db2, golden) = create_test_db().await;
            let golden_id =
                register_test_library(&golden, "/tmp/flush_conv_g", "Flush Conv G").await;
            golden
                .batch_insert_books(golden_id, &[(old_fp, &old_info)])
                .await
                .expect("golden insert");
            golden
                .save_thumbnail(old_fp, b"old-thumb")
                .await
                .expect("golden thumb");
            flush_relocation(&golden, golden_id, old_fp, new_fp, &new_info)
                .await
                .expect("golden flush");
            let golden_fps = handle_fps(&golden, golden_id).await;

            {
                let _fail =
                    super::flush_fail_point::arm(super::flush_fail_point::Point::AfterThumbnails);
                flush_relocation(&libdb, library_id, old_fp, new_fp, &new_info)
                    .await
                    .expect_err("interrupted");
            }
            flush_relocation(&libdb, library_id, old_fp, new_fp, &new_info)
                .await
                .expect("retry");

            assert_eq!(handle_fps(&libdb, library_id).await, golden_fps);
            assert_eq!(handle_fps(&libdb, library_id).await, vec![new_fp]);
        }
    }

    #[tokio::test]
    async fn flush_import_scan_skips_sort_keys_when_not_dirty() {
        let (_db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/flush_skip_sort", "Flush Skip Sort").await;

        let a = Fp::from_u64(9501);
        let b = Fp::from_u64(9502);
        let c = Fp::from_u64(9503);
        let a_info = make_info("a.epub", "Alpha", "Author");
        let b_info = make_info("m.epub", "Mike", "Author");
        let c_info = make_info("z.epub", "Zulu", "Author");

        libdb
            .batch_insert_books(library_id, &[(a, &a_info), (b, &b_info), (c, &c_info)])
            .await
            .expect("insert");
        libdb.compute_sort_keys(library_id).await.expect("sort");

        let renamed = make_info("a.epub", "Zeta", "Author");
        libdb
            .flush_import_scan(
                library_id,
                super::ImportFlush {
                    thumbnails_to_delete: &[],
                    books_to_insert: &[],
                    books_to_update: &[(a, &renamed)],
                    books_to_link: &[],
                    path_updates: &[],
                    books_to_delete: &[],
                    sort_keys_dirty: false,
                },
            )
            .await
            .expect("flush");

        let titles: Vec<String> = libdb
            .page_books(library_id, Path::new(""), SortMethod::Title, false, 10, 0)
            .await
            .expect("page")
            .0
            .into_iter()
            .map(|info| info.title)
            .collect();
        assert_eq!(titles, ["Zeta", "Mike", "Zulu"]);

        libdb
            .flush_import_scan(
                library_id,
                super::ImportFlush {
                    thumbnails_to_delete: &[],
                    books_to_insert: &[],
                    books_to_update: &[],
                    books_to_link: &[],
                    path_updates: &[],
                    books_to_delete: &[],
                    sort_keys_dirty: true,
                },
            )
            .await
            .expect("recompute");

        let titles: Vec<String> = libdb
            .page_books(library_id, Path::new(""), SortMethod::Title, false, 10, 0)
            .await
            .expect("page")
            .0
            .into_iter()
            .map(|info| info.title)
            .collect();
        assert_eq!(titles, ["Mike", "Zeta", "Zulu"]);
    }

    #[tokio::test]
    async fn purge_disallowed_books_keeps_thumbnail_when_still_in_another_library() {
        use crate::document::file_extension::FileExtension;

        let (_db, libdb) = create_test_db().await;
        let lib_a = register_test_library(&libdb, "/tmp/purge_shared_a", "Shared A").await;
        let lib_b = register_test_library(&libdb, "/tmp/purge_shared_b", "Shared B").await;

        let pdf_fp = Fp::from_u64(9021);
        let pdf_info = Info {
            title: "Pdf Book".to_string(),
            file: FileInfo {
                path: PathBuf::from("book.pdf"),
                kind: Some(FileExtension::Pdf),
                size: 200,
                ..Default::default()
            },
            ..Default::default()
        };

        libdb
            .batch_insert_books(lib_a, &[(pdf_fp, &pdf_info)])
            .await
            .expect("insert into A");
        libdb
            .link_book_to_library(lib_b, pdf_fp, &pdf_info)
            .await
            .expect("link into B");
        libdb
            .save_thumbnail(pdf_fp, b"pdf-thumb")
            .await
            .expect("save thumbnail");

        let mut allowed = FxHashSet::default();
        allowed.insert(FileExtension::Epub);

        let purged = libdb
            .purge_disallowed_books_and_thumbnails(lib_a, &allowed)
            .await
            .expect("purge A");
        assert_eq!(purged, vec![pdf_fp]);

        let a_fps: Vec<Fp> = libdb
            .list_book_handles(lib_a)
            .await
            .expect("handles A")
            .iter()
            .map(|h| h.fp)
            .collect();
        let b_fps: Vec<Fp> = libdb
            .list_book_handles(lib_b)
            .await
            .expect("handles B")
            .iter()
            .map(|h| h.fp)
            .collect();
        assert!(!a_fps.contains(&pdf_fp), "pdf should leave library A");
        assert!(b_fps.contains(&pdf_fp), "pdf should remain in library B");
        assert_eq!(
            libdb.get_thumbnail(pdf_fp).await.expect("thumbnail"),
            Some(b"pdf-thumb".to_vec()),
            "thumbnail should remain while another library still has the book"
        );
    }

    #[tokio::test]
    async fn pending_stub_survives_disallowed_kind_purge_with_reading_state() {
        let (db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_pending_purge", "Pending Purge").await;

        let stub_fp = Fp::from_u64(9101);
        let fp_str = stub_fp.to_string();
        let now = crate::db::types::UnixTimestamp::now();

        sqlx::query!(
            r#"
                INSERT INTO books (fingerprint, file_kind, file_size, added_at, status)
                VALUES (?, '', 0, ?, ?)
                "#,
            fp_str,
            now,
            BookStatus::PendingDiscovery,
        )
        .execute(db.pool())
        .await
        .expect("insert stub");
        sqlx::query!(
            r#"
                INSERT INTO library_books (library_id, book_fingerprint, added_to_library_at)
                VALUES (?, ?, ?)
                "#,
            library_id,
            fp_str,
            now,
        )
        .execute(db.pool())
        .await
        .expect("link stub");
        sqlx::query!(
            r#"
                INSERT INTO reading_states (
                    fingerprint, opened, current_page, pages_count, finished, dithered
                ) VALUES (?, ?, 3, 10, 0, 0)
                "#,
            fp_str,
            now,
        )
        .execute(db.pool())
        .await
        .expect("insert reading state");

        let mut allowed = FxHashSet::default();
        allowed.insert(FileExtension::Epub);

        let purged = libdb
            .delete_books_with_disallowed_kinds(library_id, &allowed)
            .await
            .expect("purge");

        assert!(purged.is_empty(), "pending stub must not be purged");

        let handles = libdb.list_book_handles(library_id).await.expect("handles");
        assert!(
            handles.iter().any(|h| h.fp == stub_fp),
            "stub handle should remain for import"
        );
        assert_eq!(
            handles.iter().find(|h| h.fp == stub_fp).unwrap().status,
            BookStatus::PendingDiscovery
        );

        let page = sqlx::query_scalar!(
            r#"SELECT current_page AS "current_page!" FROM reading_states WHERE fingerprint = ?"#,
            fp_str,
        )
        .fetch_one(db.pool())
        .await
        .expect("reading state");
        assert_eq!(page, 3);
    }

    #[tokio::test]
    async fn shelf_view_omits_pending_includes_active() {
        let (db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_shelf_status", "Shelf Status").await;

        let active_fp = Fp::from_u64(9201);
        let pending_fp = Fp::from_u64(9202);

        let active_info = Info {
            title: "Active".to_string(),
            file: FileInfo {
                path: PathBuf::from("active.epub"),
                kind: Some(FileExtension::Epub),
                size: 10,
                ..Default::default()
            },
            ..Default::default()
        };
        libdb
            .batch_insert_books(library_id, &[(active_fp, &active_info)])
            .await
            .expect("insert active");

        let pending_str = pending_fp.to_string();
        let now = crate::db::types::UnixTimestamp::now();
        sqlx::query!(
            r#"
                INSERT INTO books (fingerprint, file_kind, file_size, added_at, status)
                VALUES (?, '', 0, ?, ?)
                "#,
            pending_str,
            now,
            BookStatus::PendingDiscovery,
        )
        .execute(db.pool())
        .await
        .expect("insert pending");
        sqlx::query!(
            r#"
                INSERT INTO library_books (library_id, book_fingerprint, added_to_library_at)
                VALUES (?, ?, ?)
                "#,
            library_id,
            pending_str,
            now,
        )
        .execute(db.pool())
        .await
        .expect("link pending");

        let books = libdb.get_all_books(library_id).await.expect("shelf books");
        let titles: Vec<_> = books.iter().map(|b| b.title.as_str()).collect();
        assert!(titles.contains(&"Active"));
        assert_eq!(books.len(), 1, "pending must be hidden from shelf queries");

        let handles = libdb.list_book_handles(library_id).await.expect("handles");
        assert_eq!(handles.len(), 2, "import handles include pending");
    }

    #[tokio::test]
    async fn update_activates_shared_book_but_shelf_requires_membership_file_path() {
        let (db, libdb) = create_test_db().await;
        let library_a = register_test_library(&libdb, "/tmp/test_promote_a", "Lib A").await;
        let library_b = register_test_library(&libdb, "/tmp/test_promote_b", "Lib B").await;

        let fp = Fp::from_u64(9301);
        let fp_str = fp.to_string();
        let now = crate::db::types::UnixTimestamp::now();

        sqlx::query!(
            r#"
                INSERT INTO books (fingerprint, file_kind, file_size, added_at, status)
                VALUES (?, '', 0, ?, ?)
                "#,
            fp_str,
            now,
            BookStatus::PendingDiscovery,
        )
        .execute(db.pool())
        .await
        .expect("insert stub");
        sqlx::query!(
            r#"
                INSERT INTO library_books (library_id, book_fingerprint, added_to_library_at)
                VALUES (?, ?, ?)
                "#,
            library_a,
            fp_str,
            now,
        )
        .execute(db.pool())
        .await
        .expect("link stub to A");

        let info = Info {
            title: "Promoted".to_string(),
            file: FileInfo {
                path: PathBuf::from("promoted.epub"),
                kind: Some(FileExtension::Epub),
                size: 42,
                ..Default::default()
            },
            ..Default::default()
        };

        libdb
            .update_book(library_b, fp, &info, BookStatus::Active)
            .await
            .expect("update into B should activate pending");

        let shelf_a = libdb.get_all_books(library_a).await.expect("shelf A");
        assert!(
            !shelf_a.iter().any(|b| b.title == "Promoted"),
            "library A membership has no file_path; active shared row must not appear on shelf"
        );

        let shelf_b = libdb.get_all_books(library_b).await.expect("shelf B");
        assert!(
            shelf_b.iter().any(|b| b.title == "Promoted"),
            "library B should see the book after update+link"
        );

        let status = sqlx::query_scalar!(
            r#"SELECT status AS "status!: BookStatus" FROM books WHERE fingerprint = ?"#,
            fp_str,
        )
        .fetch_one(db.pool())
        .await
        .expect("status");
        assert_eq!(status, BookStatus::Active);
    }

    #[tokio::test]
    async fn update_and_batch_update_write_mtime_and_file_size_on_existing_membership() {
        let (db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_update_mtime_size", "Update Mtime Size").await;

        let update_fp = Fp::from_u64(9601);
        let batch_fp = Fp::from_u64(9602);
        let now = crate::db::types::UnixTimestamp::now();

        for fp in [update_fp, batch_fp] {
            let fp_str = fp.to_string();
            sqlx::query!(
                r#"
                INSERT INTO books (fingerprint, file_kind, file_size, added_at, status)
                VALUES (?, '', 0, ?, ?)
                "#,
                fp_str,
                now,
                BookStatus::PendingDiscovery,
            )
            .execute(db.pool())
            .await
            .expect("insert stub");

            sqlx::query!(
                r#"
                INSERT INTO library_books (library_id, book_fingerprint, added_to_library_at)
                VALUES (?, ?, ?)
                "#,
                library_id,
                fp_str,
                now,
            )
            .execute(db.pool())
            .await
            .expect("link stub");
        }

        let update_mtime = UnixTimestamp::from(1_700_000_101);
        let batch_mtime = UnixTimestamp::from(1_700_000_102);
        let update_info = Info {
            title: "Updated".to_string(),
            file: FileInfo {
                path: PathBuf::from("updated.epub"),
                absolute_path: PathBuf::from("/tmp/updated.epub"),
                kind: Some(FileExtension::Epub),
                size: 111,
                mtime: Some(update_mtime),
            },
            ..Default::default()
        };
        let batch_info = Info {
            title: "Batched".to_string(),
            file: FileInfo {
                path: PathBuf::from("batched.epub"),
                absolute_path: PathBuf::from("/tmp/batched.epub"),
                kind: Some(FileExtension::Epub),
                size: 222,
                mtime: Some(batch_mtime),
            },
            ..Default::default()
        };

        libdb
            .update_book(library_id, update_fp, &update_info, BookStatus::Active)
            .await
            .expect("update_book");
        libdb
            .batch_update_books(library_id, &[(batch_fp, &batch_info)], BookStatus::Active)
            .await
            .expect("batch_update_books");

        let handles = libdb.list_book_handles(library_id).await.expect("handles");
        let updated = handles.iter().find(|h| h.fp == update_fp).expect("updated");
        assert_eq!(updated.mtime, Some(update_mtime));
        assert_eq!(updated.file_size, Some(FileSize::from(111)));
        assert_eq!(updated.relat, PathBuf::from("updated.epub"));

        let batched = handles.iter().find(|h| h.fp == batch_fp).expect("batched");
        assert_eq!(batched.mtime, Some(batch_mtime));
        assert_eq!(batched.file_size, Some(FileSize::from(222)));
        assert_eq!(batched.relat, PathBuf::from("batched.epub"));
    }

    #[tokio::test]
    async fn batch_get_books_includes_pending_discovery_rows() {
        let (db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_batch_get_pending", "Pending Fetch").await;

        let fp = Fp::from_u64(9401);
        let fp_str = fp.to_string();
        let now = crate::db::types::UnixTimestamp::now();

        sqlx::query!(
            r#"
                INSERT INTO books (fingerprint, title, file_kind, file_size, added_at, status)
                VALUES (?, 'Stub Title', '', 0, ?, ?)
                "#,
            fp_str,
            now,
            BookStatus::PendingDiscovery,
        )
        .execute(db.pool())
        .await
        .expect("insert stub");
        sqlx::query!(
            r#"
                INSERT INTO library_books (
                    library_id, book_fingerprint, added_to_library_at, file_path, absolute_path
                ) VALUES (?, ?, ?, 'stub.epub', '/tmp/stub.epub')
                "#,
            library_id,
            fp_str,
            now,
        )
        .execute(db.pool())
        .await
        .expect("link stub");

        assert!(
            libdb
                .get_all_books(library_id)
                .await
                .expect("shelf")
                .is_empty(),
            "pending stays off shelf queries"
        );

        let fetched = libdb
            .batch_get_books_by_fingerprints(library_id, &[fp])
            .await
            .expect("fetch");
        let info = fetched.get(&fp).expect("pending row must be fetchable");
        assert_eq!(info.title, "Stub Title");
    }

    #[tokio::test]
    async fn count_and_directories_exclude_pending_discovery() {
        let (db, libdb) = create_test_db().await;
        let library_id =
            register_test_library(&libdb, "/tmp/test_count_dirs_pending", "Pending Count Dirs")
                .await;

        let pending_fp = Fp::from_u64(9501);
        let pending_fp_str = pending_fp.to_string();
        let now = crate::db::types::UnixTimestamp::now();

        sqlx::query!(
            r#"
                INSERT INTO books (fingerprint, file_kind, file_size, added_at, status)
                VALUES (?, '', 0, ?, ?)
                "#,
            pending_fp_str,
            now,
            BookStatus::PendingDiscovery,
        )
        .execute(db.pool())
        .await
        .expect("insert pending stub");
        sqlx::query!(
            r#"
                INSERT INTO library_books (
                    library_id, book_fingerprint, added_to_library_at, file_path, absolute_path
                ) VALUES (?, ?, ?, 'pending-only/stub.epub', '/tmp/pending-only/stub.epub')
                "#,
            library_id,
            pending_fp_str,
            now,
        )
        .execute(db.pool())
        .await
        .expect("link pending stub");

        assert_eq!(
            libdb.count_books(library_id).await.expect("count"),
            0,
            "pending stub must not count as a visible book"
        );
        assert!(
            libdb
                .list_directories_under_prefix(library_id, Path::new(""))
                .await
                .expect("dirs")
                .is_empty(),
            "pending-only folder must not appear"
        );

        libdb
            .insert_book(
                library_id,
                Fp::from_u64(9502),
                &make_info("dir1/book.pdf", "Visible", "Author"),
            )
            .await
            .expect("insert active book");

        assert_eq!(libdb.count_books(library_id).await.expect("count"), 1);
        assert_eq!(
            libdb
                .list_directories_under_prefix(library_id, Path::new(""))
                .await
                .expect("dirs"),
            BTreeSet::from([PathBuf::from("dir1")])
        );
    }
}
