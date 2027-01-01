//! Shared types for dictionary index readers.

use super::Metadata;

#[derive(Debug, Clone)]
pub struct Entry {
    pub headword: String,
    pub offset: u64,
    pub size: u64,
    pub original: Option<String>,
}

/// Decodes a number from a `.index` file, where offsets and sizes are written
/// in base 64 with the most significant digit first.
///
/// | Characters | Values |
/// |------------|--------|
/// | `A`–`Z`    | 0–25   |
/// | `a`–`z`    | 26–51  |
/// | `0`–`9`    | 52–61  |
/// | `+`        | 62     |
/// | `/`        | 63     |
///
/// Returns `None` if `text` is empty, has another character, or does not fit
/// in a `u64`.
pub(crate) fn decode_number(text: &str) -> Option<u64> {
    if text.is_empty() {
        return None;
    }
    let mut value = 0u64;
    for byte in text.bytes() {
        let digit = match byte {
            b'A'..=b'Z' => u64::from(byte - b'A'),
            b'a'..=b'z' => u64::from(byte - b'a') + 26,
            b'0'..=b'9' => u64::from(byte - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        value = value.checked_mul(64)?.checked_add(digit)?;
    }
    Some(value)
}

/// Applies case and character normalization to a headword.
///
/// Used at index time to normalize stored words and at query time to normalize
/// the lookup term so both sides use identical transformations.
pub(crate) fn apply_transform(
    headword: &str,
    needs_char_filter: bool,
    needs_lowercase: bool,
) -> String {
    let filtered: String = if needs_char_filter {
        headword
            .chars()
            .filter(|c| c.is_alphanumeric() || c.is_whitespace())
            .collect()
    } else {
        headword.to_owned()
    };

    if needs_lowercase {
        filtered.to_lowercase()
    } else {
        filtered
    }
}

fn normalize_internal(entries: &[Entry], metadata: &Metadata) -> Vec<Entry> {
    let needs_char_filter = !metadata.all_chars;
    let needs_lowercase = !metadata.case_sensitive;

    if !needs_char_filter && !needs_lowercase && is_sorted(entries) {
        return entries.to_vec();
    }

    let mut result: Vec<Entry> = entries
        .iter()
        .map(|entry| {
            let transformed = apply_transform(&entry.headword, needs_char_filter, needs_lowercase);
            let original = if transformed != entry.headword {
                Some(entry.headword.clone())
            } else {
                None
            };
            Entry {
                headword: transformed,
                offset: entry.offset,
                size: entry.size,
                original,
            }
        })
        .collect();

    if is_sorted(&result) {
        return result;
    }

    result.sort_by_cached_key(|e| e.headword.clone());
    result
}

fn is_sorted(entries: &[Entry]) -> bool {
    entries.windows(2).all(|w| w[0].headword <= w[1].headword)
}

cfg_select! {
    feature = "bench" => {
        pub fn normalize(entries: &[Entry], metadata: &Metadata) -> Vec<Entry> {
            normalize_internal(entries, metadata)
        }
    }
    _ => {
        /// Normalize entries based on dictionary metadata.
        ///
        /// If no normalization is needed and the entries are already sorted, returns
        /// the original entries unchanged. Otherwise transforms headwords (lowercasing
        /// and/or stripping non-alphanumeric characters) and sorts by headword.
        pub(crate) fn normalize(entries: &[Entry], metadata: &Metadata) -> Vec<Entry> {
            normalize_internal(entries, metadata)
        }
    }
}
