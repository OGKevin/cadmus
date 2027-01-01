//! The dictionaries that are loaded now.
//!
//! Loading reads the dictionary database only. The indexing task is the one
//! place that searches the dictionaries folder and records what it finds.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sqlx::SqlitePool;
use tokio::sync::watch;

use super::lookup::LookupProblem;
use super::{
    Dictionary, DictionaryId, IndexState, SourceId, SourceLanguages,
    dictionary_id_from_relative_path,
};
use crate::db::types::{FileSize, UnixTimestamp};
use crate::helpers::FingerprintStamp;

/// A dictionary that is ready for lookups.
#[derive(Clone)]
pub(crate) struct LoadedDictionary {
    pub(super) dictionary: Arc<Dictionary>,
    /// Name from the dictionary file; it can contain the version.
    pub(crate) name: String,
    /// Name shown to the user, different for every loaded dictionary.
    pub(crate) label: String,
    pub(crate) languages: Vec<String>,
}

/// All dictionaries known to the database at one moment.
#[derive(Default)]
pub(crate) struct LoadedDictionaries {
    pub(crate) by_id: BTreeMap<DictionaryId, LoadedDictionary>,
    /// Dictionaries that cannot be used, and why.
    ///
    /// Always disjoint from `by_id`: a usable dictionary wins when two index
    /// files share an ID.
    pub(super) unavailable: BTreeMap<DictionaryId, LookupProblem>,
}

impl LoadedDictionaries {
    /// Returns the IDs of all dictionaries, also of those that cannot be used.
    pub(crate) fn ids(&self) -> Vec<DictionaryId> {
        self.by_id
            .keys()
            .chain(self.unavailable.keys())
            .cloned()
            .collect()
    }

    /// Whether `id` is one of these dictionaries, also one that cannot be used.
    pub(crate) fn contains(&self, id: &DictionaryId) -> bool {
        self.by_id.contains_key(id) || self.unavailable.contains_key(id)
    }

    /// Parses `text` as the ID of one of these dictionaries.
    pub(crate) fn find_id(&self, text: &str) -> Option<DictionaryId> {
        text.parse().ok().filter(|id| self.contains(id))
    }
}

/// Shares one set of loaded dictionaries between tasks. Clones see the same
/// set.
///
/// The set is only ever replaced as a whole, so a reader gets either the old
/// dictionaries or the new ones, never something in between.
#[derive(Clone, Default)]
pub(crate) struct SharedDictionaries(watch::Sender<Arc<LoadedDictionaries>>);

impl SharedDictionaries {
    /// Returns the dictionaries loaded now. The result does not change when
    /// they are replaced.
    pub(crate) fn current(&self) -> Arc<LoadedDictionaries> {
        Arc::clone(&self.0.borrow())
    }

    pub(crate) fn replace(&self, dictionaries: LoadedDictionaries) {
        self.0.send_replace(Arc::new(dictionaries));
    }
}

/// Loads every dictionary that the indexing task recorded below `root`.
///
/// It reads the database only and never searches the folder. The main loop
/// calls it at startup and on `ReloadDictionaries`, which the indexing task
/// sends when the recorded files change and when it starts or finishes a
/// dictionary. A file without an index, or one that changed since it was
/// recorded, counts as waiting for indexing because its stored positions no
/// longer fit. Several index files can share one indexed content, because
/// words are stored once per content.
#[cfg_attr(feature = "tracing", tracing::instrument(skip(pool)))]
pub(crate) async fn load_dictionaries(root: &Path, pool: &SqlitePool) -> LoadedDictionaries {
    let mut loaded = LoadedDictionaries::default();
    let rows = match sqlx::query!(
        r#"SELECT file.index_path, file.dict_id, file.mtime, file.size,
                  meta.completed AS "completed?"
           FROM dictionary_index_file AS file
           LEFT JOIN dictionary_index_meta AS meta ON meta.dict_id = file.dict_id"#,
    )
    .fetch_all(pool)
    .await
    {
        Ok(rows) => rows,
        Err(error) => {
            tracing::error!(error = %error, "failed to read the recorded dictionaries");
            return loaded;
        }
    };
    for row in rows {
        let index = PathBuf::from(row.index_path);
        let Ok(relative) = index.strip_prefix(root) else {
            continue;
        };
        let id = dictionary_id_from_relative_path(relative);
        let (Ok(metadata), Some(content)) = (
            tokio::fs::metadata(&index).await,
            content_path(&index).await,
        ) else {
            continue;
        };
        let recorded = FingerprintStamp {
            mtime: row.mtime.map(UnixTimestamp::from),
            size: FileSize::from(row.size.unwrap_or_default()),
        };
        let unchanged = FingerprintStamp::from_metadata(&metadata).is_unchanged_from(&recorded);
        let (Some(dict_id), Some(completed), true) = (row.dict_id, row.completed, unchanged) else {
            loaded.unavailable.insert(id, LookupProblem::Indexing);
            continue;
        };
        let state = IndexState {
            dict_id,
            completed: completed != 0,
        };
        let dictionary = Dictionary::new(pool, state, content);
        if let Err(error) = dictionary.open().await {
            tracing::warn!(dictionary = %id, error = %error, "failed to open dictionary");
            loaded.unavailable.insert(id, LookupProblem::Unreadable);
            continue;
        }
        let entry = describe(&id, &index, dictionary).await;
        loaded.by_id.insert(id, entry);
    }
    loaded
        .unavailable
        .retain(|id, _| !loaded.by_id.contains_key(id));
    make_labels_distinct(&mut loaded.by_id);
    loaded
}

/// Returns the content file that belongs to an index file.
async fn content_path(index: &Path) -> Option<PathBuf> {
    for extension in ["dict.dz", "dict"] {
        let path = index.with_extension(extension);
        if tokio::fs::try_exists(&path).await.unwrap_or(false) {
            return Some(path);
        }
    }
    None
}

#[cfg_attr(feature = "tracing", tracing::instrument(skip_all, fields(dictionary = %id)))]
async fn describe(id: &DictionaryId, index: &Path, dictionary: Dictionary) -> LoadedDictionary {
    let name = match dictionary.short_name().await {
        Some(name) => name,
        None => index
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default(),
    };
    let (label, languages) = match id {
        DictionaryId::Source { source, key } => (name.clone(), source_languages(*source, key)),
        DictionaryId::Manual { .. } => (
            super::upload::read_manual_label(index)
                .await
                .unwrap_or_else(|| name.clone()),
            Vec::new(),
        ),
    };
    LoadedDictionary {
        dictionary: Arc::new(dictionary),
        name,
        label,
        languages,
    }
}

fn source_languages(source: SourceId, key: &str) -> Vec<String> {
    match (source.info().languages)(key) {
        Some(SourceLanguages::Pair { from, .. }) => vec![from],
        Some(SourceLanguages::Universal { .. }) | None => Vec::new(),
    }
}

fn make_labels_distinct(dictionaries: &mut BTreeMap<DictionaryId, LoadedDictionary>) {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for entry in dictionaries.values() {
        *counts.entry(entry.label.clone()).or_default() += 1;
    }
    let mut used = HashSet::new();
    for (id, entry) in dictionaries {
        if counts.get(&entry.label).is_some_and(|count| *count > 1) {
            let suffix = match id {
                DictionaryId::Source { source, .. } => source.info().name,
                DictionaryId::Manual { path } => path,
            };
            entry.label = format!("{} ({suffix})", entry.label);
        }
        while !used.insert(entry.label.clone()) {
            entry.label = format!("{} ({id})", entry.label);
        }
    }
}
