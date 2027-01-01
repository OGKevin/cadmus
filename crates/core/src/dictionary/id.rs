//! Dictionary IDs and the checks that keep them inside the dictionaries folder.
//!
//! An ID follows from where the files are, relative to the dictionaries folder:
//!
//! ```text
//! dictionaries/
//! ├── reader-dict/                 folder of a source (`SourceInfo::folder`)
//! │   ├── fr/                      reader-dict-monolingual:fr
//! │   │   ├── Reader-Dict-fr.index
//! │   │   └── Reader-Dict-fr.dict.dz
//! │   ├── .fr.partial/             new version while it is unpacked
//! │   └── .fr.replaced/            old version until the new one is recorded
//! ├── reader-dict-paid/            folder of a source (`SourceInfo::folder`)
//! │   └── es-fr/                   reader-dict-paid:es-fr
//! │       ├── Reader-Dict-es-fr.index
//! │       └── Reader-Dict-es-fr.dict.dz
//! ├── manual/                      folder for uploads
//! │   └── my-dutch-words/          manual:manual/my-dutch-words/my-dutch-words
//! │       ├── my-dutch-words.index
//! │       ├── my-dutch-words.dict
//! │       └── my-dutch-words.name  name the user typed
//! ├── .upload-<id>/                upload that is not finished
//! ├── my-words.index               manual:my-words
//! ├── my-words.dict
//! └── work/
//!     ├── legal.index              manual:work/legal
//!     └── legal.dict
//! ```
//!
//! Hidden folders are never listed as dictionaries.

use super::errors::DictionaryError;
use super::source::{SourceId, valid_source_key};

use std::fmt;
use std::path::{Component, Path};
use std::str::FromStr;

/// Identifies an installed or catalogue dictionary.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DictionaryId {
    /// A dictionary offered by a source.
    Source { source: SourceId, key: String },
    /// A dictionary whose files were copied into the dictionaries folder.
    Manual { path: String },
}

impl fmt::Display for DictionaryId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source { source, key } => write!(f, "{source}:{key}"),
            Self::Manual { path } => write!(f, "manual:{path}"),
        }
    }
}

impl FromStr for DictionaryId {
    type Err = DictionaryError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let Some((prefix, key)) = value.split_once(':') else {
            return Err(DictionaryError::NotFound(format!(
                "invalid dictionary id: {value}"
            )));
        };
        if prefix == "manual" {
            if !valid_manual_path(key) {
                return Err(DictionaryError::NotFound(format!(
                    "invalid manual dictionary id: {value}"
                )));
            }
            return Ok(Self::Manual {
                path: key.to_owned(),
            });
        }
        let source = prefix.parse()?;
        if !valid_source_key(key) {
            return Err(DictionaryError::NotFound(format!(
                "invalid dictionary key: {key}"
            )));
        }
        Ok(Self::Source {
            source,
            key: key.to_owned(),
        })
    }
}

/// Derives a dictionary ID from a path relative to the dictionaries folder.
///
/// Only files directly in `<source folder>/<key>/`, where installs put them,
/// belong to a source. Files a user copied into a folder below that, such as
/// `reader-dict/fr/custom/a.index`, are a Manually added dictionary with its
/// own ID.
pub(crate) fn dictionary_id_from_relative_path(relative: &Path) -> DictionaryId {
    let mut without_extension = relative.to_path_buf();
    without_extension.set_extension("");
    let normalized = without_extension.to_string_lossy().into_owned();
    let mut parts = normalized.split('/');
    if let (Some(folder), Some(key), Some(_)) = (parts.next(), parts.next(), parts.next())
        && parts.next().is_none()
        && valid_source_key(key)
        && let Some(source) = SourceId::ALL
            .into_iter()
            .find(|source| source.info().folder == folder)
    {
        return DictionaryId::Source {
            source,
            key: key.to_owned(),
        };
    }
    DictionaryId::Manual { path: normalized }
}

pub(crate) fn valid_manual_path(path: &str) -> bool {
    let path = Path::new(path);
    !path.as_os_str().is_empty()
        && !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
        && !path
            .to_string_lossy()
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == "..")
}

const MAX_UPLOAD_SLUG_BYTES: usize = 128;

/// Derives a safe folder name for an uploaded dictionary from the name the
/// user typed. Never empty, never hidden, and never a source folder. The
/// dictionary files are named after the slug and the name is stored in
/// `<slug>.name` beside them as the label for the e-reader and the overview.
pub(crate) fn upload_slug(name: &str) -> String {
    let mut slug = String::new();
    let mut separator = false;
    for ch in name.trim().chars().flat_map(char::to_lowercase) {
        if ch.is_alphanumeric() {
            if separator && !slug.is_empty() {
                if slug.len() + 1 > MAX_UPLOAD_SLUG_BYTES {
                    break;
                }
                slug.push('-');
            }
            separator = false;
            if slug.len() + ch.len_utf8() > MAX_UPLOAD_SLUG_BYTES {
                break;
            }
            slug.push(ch);
        } else {
            separator = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    let reserved = slug == "manual"
        || slug.starts_with('.')
        || SourceId::ALL
            .into_iter()
            .any(|source| source.info().folder == slug);
    if slug.is_empty() || reserved {
        let digest = blake3::hash(name.trim().as_bytes());
        let hex = digest.to_hex();
        return format!("dict-{}", &hex.as_str()[..8]);
    }
    slug
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictionary_ids_round_trip() {
        let source = DictionaryId::Source {
            source: SourceId::ReaderDictMonolingual,
            key: "fr".to_owned(),
        };
        assert_eq!(source.to_string(), "reader-dict-monolingual:fr");
        assert_eq!(source.to_string().parse::<DictionaryId>().unwrap(), source);

        let manual = DictionaryId::Manual {
            path: "custom/fr".to_owned(),
        };
        assert_eq!(manual.to_string(), "manual:custom/fr");
        assert_eq!(manual.to_string().parse::<DictionaryId>().unwrap(), manual);
    }

    #[test]
    fn nested_backslash_and_direct_pairs_get_distinct_ids() {
        let direct =
            dictionary_id_from_relative_path(Path::new("reader-dict/fr/Reader-Dict-fr.index"));
        assert_eq!(
            direct,
            DictionaryId::Source {
                source: SourceId::ReaderDictMonolingual,
                key: "fr".to_owned(),
            }
        );
        let nested = dictionary_id_from_relative_path(Path::new("reader-dict/fr/custom/a.index"));
        assert_eq!(
            nested,
            DictionaryId::Manual {
                path: "reader-dict/fr/custom/a".to_owned(),
            }
        );
        let backslash = dictionary_id_from_relative_path(Path::new("custom\\fr.index"));
        let slash = dictionary_id_from_relative_path(Path::new("custom/fr.index"));
        assert_eq!(
            backslash,
            DictionaryId::Manual {
                path: "custom\\fr".to_owned(),
            }
        );
        assert_eq!(
            slash,
            DictionaryId::Manual {
                path: "custom/fr".to_owned(),
            }
        );
        assert_ne!(backslash, slash);
    }

    #[test]
    fn upload_slugs_are_safe_and_bounded_in_bytes() {
        assert_eq!(upload_slug("../x"), "x");
        assert_ne!(upload_slug("!!!"), "");
        let source_folder = crate::dictionary::SourceId::ALL[0].info().folder;
        assert_ne!(upload_slug(source_folder), source_folder);
        let long = "অ".repeat(100);
        let slug = upload_slug(&long);
        assert!(!slug.is_empty());
        assert!(slug.len() <= 128);
        assert!(!slug.starts_with('.'));
    }

    #[test]
    fn crafted_ids_are_rejected() {
        assert!(
            "reader-dict-monolingual:../.."
                .parse::<DictionaryId>()
                .is_err()
        );
        assert!(
            "reader-dict-monolingual:en/bad"
                .parse::<DictionaryId>()
                .is_err()
        );
        assert!("manual:../etc/passwd".parse::<DictionaryId>().is_err());
        assert!("manual:/etc/passwd".parse::<DictionaryId>().is_err());
        assert!("reader-dict-monolingual:fr".parse::<DictionaryId>().is_ok());
    }
}
