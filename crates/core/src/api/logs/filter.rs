//! Line filter for the log viewer.
//!
//! Run logs are tracing JSON lines. A line is parsed only when byte searches
//! cannot rule it out, so a selective filter reads a large log at close to disk
//! speed. Lines that are not JSON have no level, target or Log fields, so they
//! match only text and are dropped by any condition that selects them; `IS_NOT`
//! and hidden targets leave them alone.

use cadmus_api_proto::cadmus::api::public::v1::{FieldFilter, FieldMatch, LogFilter, LogLevel};
use memchr::{memchr2, memmem};
use serde::Deserialize;
use serde::de::{DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde_json::value::RawValue;
use std::borrow::Cow;
use std::fmt;

const LEVEL_KEY: &[u8] = b"\"level\":\"";
const TARGET_KEY: &[u8] = b"\"target\":\"";
const MAX_VALUE_DEPTH: u8 = 128;

/// Bit of `level` in a level mask.
fn level_bit(level: LogLevel) -> u8 {
    match level {
        LogLevel::LOG_LEVEL_TRACE => 1 << 1,
        LogLevel::LOG_LEVEL_DEBUG => 1 << 2,
        LogLevel::LOG_LEVEL_INFO => 1 << 3,
        LogLevel::LOG_LEVEL_WARN => 1 << 4,
        LogLevel::LOG_LEVEL_ERROR => 1 << 5,
        LogLevel::LOG_LEVEL_UNSPECIFIED => 0,
    }
}

/// Level a tracing JSON line names, as written (`INFO`).
pub(super) fn level_from_name(name: &[u8]) -> Option<LogLevel> {
    match name {
        b"TRACE" => Some(LogLevel::LOG_LEVEL_TRACE),
        b"DEBUG" => Some(LogLevel::LOG_LEVEL_DEBUG),
        b"INFO" => Some(LogLevel::LOG_LEVEL_INFO),
        b"WARN" => Some(LogLevel::LOG_LEVEL_WARN),
        b"ERROR" => Some(LogLevel::LOG_LEVEL_ERROR),
        _ => None,
    }
}

/// Lowercase `text`, folding Greek final sigma to sigma so both spellings meet.
fn fold(text: &str) -> String {
    let lower = text.to_lowercase();
    if lower.contains('ς') {
        lower.replace('ς', "σ")
    } else {
        lower
    }
}

/// Text to find, lowercased once.
struct Text {
    lower: String,
    /// ASCII without characters JSON escapes, so the raw line bytes contain it
    /// whenever a string value does.
    byte_searchable: bool,
}

impl Text {
    fn new(text: &str) -> Self {
        let lower = fold(text);
        let byte_searchable = lower
            .bytes()
            .all(|byte| byte.is_ascii() && byte >= 0x20 && byte != b'"' && byte != b'\\');
        Self {
            lower,
            byte_searchable,
        }
    }

    fn in_bytes(&self, haystack: &[u8]) -> bool {
        if self.lower.is_ascii() && haystack.is_ascii() {
            find_ascii_ci(haystack, self.lower.as_bytes())
        } else {
            true
        }
    }

    fn in_str(&self, haystack: &str) -> bool {
        if self.lower.is_ascii() && haystack.is_ascii() {
            find_ascii_ci(haystack.as_bytes(), self.lower.as_bytes())
        } else {
            fold(haystack).contains(&self.lower)
        }
    }
}

/// Case-insensitive search for an ASCII-lowercase `needle`.
fn find_ascii_ci(haystack: &[u8], needle: &[u8]) -> bool {
    let Some((&first, rest)) = needle.split_first() else {
        return true;
    };
    let upper = first.to_ascii_uppercase();
    let mut from = 0;
    while let Some(index) = memchr2(first, upper, &haystack[from..]) {
        let after = from + index + 1;
        if haystack
            .get(after..after + rest.len())
            .is_some_and(|tail| tail.eq_ignore_ascii_case(rest))
        {
            return true;
        }
        from = after;
    }
    false
}

/// Whether `serde_json`, which writes every Run log, writes `value` unescaped.
fn is_byte_searchable(value: &str) -> bool {
    value
        .bytes()
        .all(|byte| byte.is_ascii() && byte >= 0x20 && byte != b'"' && byte != b'\\')
}

/// The bytes a key is written as, unless JSON could escape it.
fn field_key_needle(key: &str) -> Option<Vec<u8>> {
    is_byte_searchable(key).then(|| {
        let mut needle = Vec::with_capacity(key.len() + 3);
        needle.push(b'"');
        needle.extend_from_slice(key.as_bytes());
        needle.extend_from_slice(b"\":");
        needle
    })
}

/// Conditions on Log fields, grouped by key.
#[derive(Default)]
struct FieldFilters {
    wanted: Vec<Group>,
    excluded: Vec<FieldValueFilter>,
}

struct Group {
    key: String,
    needle: Option<Vec<u8>>,
    present: bool,
    values: Vec<String>,
}

struct FieldValueFilter {
    key: String,
    value: String,
    needle: Option<Vec<u8>>,
}

impl FieldFilters {
    fn new(filters: &[FieldFilter]) -> Self {
        let mut field_filters = Self::default();
        for filter in filters {
            let key = filter.key.as_str();
            if key.is_empty() {
                continue;
            }
            let Some(matched) = filter.r#match.as_known() else {
                continue;
            };
            match matched {
                FieldMatch::FIELD_MATCH_UNSPECIFIED => {}
                FieldMatch::FIELD_MATCH_IS => {
                    field_filters.add_wanted(key, Some(filter.value.as_str()))
                }
                FieldMatch::FIELD_MATCH_PRESENT => field_filters.add_wanted(key, None),
                FieldMatch::FIELD_MATCH_IS_NOT => field_filters.excluded.push(FieldValueFilter {
                    key: key.to_owned(),
                    value: filter.value.clone(),
                    needle: field_key_needle(key),
                }),
            }
        }
        field_filters
    }

    fn add_wanted(&mut self, key: &str, value: Option<&str>) {
        if let Some(group) = self.wanted.iter_mut().find(|group| group.key == key) {
            match value {
                Some(value) => group.values.push(value.to_owned()),
                None => group.present = true,
            }
            return;
        }
        let (present, values) = match value {
            Some(value) => (false, vec![value.to_owned()]),
            None => (true, Vec::new()),
        };
        self.wanted.push(Group {
            key: key.to_owned(),
            needle: field_key_needle(key),
            present,
            values,
        });
    }

    fn is_empty(&self) -> bool {
        self.wanted.is_empty() && self.excluded.is_empty()
    }

    /// Whether the line's `fields` meet every condition.
    fn matches(&self, fields: Option<&RawValue>) -> bool {
        if self.is_empty() {
            return true;
        }
        let Some(object) = fields
            .map(RawValue::get)
            .filter(|json| json.starts_with('{'))
        else {
            return self.wanted.is_empty();
        };
        FieldsSearch(self)
            .deserialize(&mut serde_json::Deserializer::from_str(object))
            .unwrap_or(false)
    }

    /// Whether the line's bytes mention every wanted key.
    fn wanted_possible(&self, line: &[u8]) -> bool {
        self.wanted.iter().all(|group| {
            group
                .needle
                .as_ref()
                .is_none_or(|needle| memmem::find(line, needle).is_some())
        })
    }

    /// Whether the line's bytes mention a key whose value may drop it.
    fn excluded_active(&self, line: &[u8]) -> bool {
        self.excluded.iter().any(|filter| {
            filter
                .needle
                .as_ref()
                .is_none_or(|needle| memmem::find(line, needle).is_some())
        })
    }
}

impl Group {
    fn matches_value(&self, value: &RawValue) -> bool {
        self.present
            || self
                .values
                .iter()
                .any(|wanted| field_value_matches(value, wanted))
    }
}

fn field_value_matches(value: &RawValue, wanted: &str) -> bool {
    let json = value.get();
    if json.starts_with('"') {
        serde_json::from_str::<JsonString<'_>>(json).is_ok_and(|value| value.0.as_ref() == wanted)
    } else {
        json == wanted
    }
}

/// The keys of a tracing JSON line a filter looks at.
#[derive(Deserialize)]
struct Record<'a> {
    #[serde(borrow, default)]
    target: Cow<'a, str>,
    #[serde(borrow, default)]
    fields: Option<&'a RawValue>,
}

/// The line's target alone, so a target-only filter never parses its fields.
#[derive(Deserialize)]
struct TargetOnly<'a> {
    #[serde(borrow, default)]
    target: Cow<'a, str>,
}

/// The line's own level, so a level-only filter still rejects malformed lines.
#[derive(Deserialize)]
struct LevelRecord<'a> {
    #[serde(borrow, default)]
    level: Cow<'a, str>,
}

/// A JSON string or object key, borrowed unless it holds an escape.
#[derive(Deserialize)]
pub(super) struct JsonString<'a>(#[serde(borrow)] pub(super) Cow<'a, str>);

/// A parsed [`LogFilter`].
pub(super) struct LineFilter {
    levels: u8,
    targets: Vec<String>,
    target_searches: Option<Vec<Vec<u8>>>,
    text: Option<Text>,
    fields: FieldFilters,
    hidden: Vec<String>,
    hidden_searches: Option<Vec<Vec<u8>>>,
}

impl LineFilter {
    pub(super) fn new(filter: Option<&LogFilter>) -> Self {
        let Some(filter) = filter else {
            return Self {
                levels: 0,
                targets: Vec::new(),
                target_searches: None,
                text: None,
                fields: FieldFilters::default(),
                hidden: Vec::new(),
                hidden_searches: None,
            };
        };
        let levels = filter
            .levels
            .iter()
            .filter_map(|level| level.as_known())
            .fold(0, |mask, level| mask | level_bit(level));
        let targets: Vec<String> = filter
            .targets
            .iter()
            .filter(|target| !target.is_empty())
            .cloned()
            .collect();
        let target_searches = (!targets.is_empty()
            && targets.iter().all(|target| is_byte_searchable(target)))
        .then(|| {
            targets
                .iter()
                .map(|target| [TARGET_KEY, target.as_bytes()].concat())
                .collect()
        });
        let text = Some(filter.text.as_str())
            .filter(|text| !text.is_empty())
            .map(Text::new);
        let hidden: Vec<String> = filter
            .hidden_targets
            .iter()
            .filter(|target| !target.is_empty())
            .cloned()
            .collect();
        let hidden_searches = (!hidden.is_empty()
            && hidden.iter().all(|target| is_byte_searchable(target)))
        .then(|| {
            hidden
                .iter()
                .map(|target| [TARGET_KEY, target.as_bytes()].concat())
                .collect()
        });
        Self {
            levels,
            targets,
            target_searches,
            text,
            fields: FieldFilters::new(&filter.fields),
            hidden,
            hidden_searches,
        }
    }

    fn is_empty(&self) -> bool {
        self.levels == 0
            && self.targets.is_empty()
            && self.text.is_none()
            && self.fields.is_empty()
            && self.hidden.is_empty()
    }

    /// Whether `line`, without its newline, passes every set condition.
    pub(super) fn matches(&self, line: &[u8]) -> bool {
        if self.is_empty() {
            return true;
        }
        if line.first() != Some(&b'{') {
            return self.matches_plain(line);
        }
        if self.levels != 0 && !self.level_matches(line) {
            return false;
        }
        if !self.fields.wanted_possible(line) {
            return false;
        }
        if let Some(searches) = &self.target_searches
            && !searches
                .iter()
                .any(|search| memmem::find(line, search).is_some())
        {
            return false;
        }
        if let Some(text) = &self.text
            && text.byte_searchable
            && !text.in_bytes(line)
        {
            return false;
        }
        let excluded_active = self.fields.excluded_active(line);
        let hidden_active = self.hidden_active(line);
        let select_target = !self.targets.is_empty();
        let parse_fields = !self.fields.wanted.is_empty() || excluded_active || self.text.is_some();
        let parse_target = select_target || hidden_active;
        if !parse_fields && !parse_target {
            if self.levels != 0 {
                return serde_json::from_slice::<LevelRecord>(line).is_ok_and(|record| {
                    level_from_name(record.level.as_bytes())
                        .is_some_and(|level| self.levels & level_bit(level) != 0)
                });
            }
            return true;
        }
        if parse_fields {
            return match serde_json::from_slice::<Record>(line) {
                Ok(record) => self.record_matches(&record),
                Err(_) => self.matches_plain(line),
            };
        }
        match serde_json::from_slice::<TargetOnly>(line) {
            Ok(record) => {
                self.target_matches(&record.target) && !self.hidden_target_matches(&record.target)
            }
            Err(_) => self.matches_plain(line),
        }
    }

    fn matches_plain(&self, line: &[u8]) -> bool {
        if self.levels != 0 || !self.targets.is_empty() || !self.fields.wanted.is_empty() {
            return false;
        }
        match &self.text {
            Some(text) if line.is_ascii() => text.lower.is_ascii() && text.in_bytes(line),
            Some(text) => text.in_str(&String::from_utf8_lossy(line)),
            None => true,
        }
    }

    /// The first `"level"` key is the line's own: tracing writes it before
    /// `fields`, and a quote inside any string value is escaped.
    fn level_matches(&self, line: &[u8]) -> bool {
        let Some(at) = memmem::find(line, LEVEL_KEY) else {
            return false;
        };
        let value = &line[at + LEVEL_KEY.len()..];
        let end = memchr::memchr(b'"', value).unwrap_or(value.len());
        level_from_name(&value[..end]).is_some_and(|level| self.levels & level_bit(level) != 0)
    }

    fn hidden_active(&self, line: &[u8]) -> bool {
        if self.hidden.is_empty() {
            return false;
        }
        match &self.hidden_searches {
            Some(searches) => searches
                .iter()
                .any(|search| memmem::find(line, search).is_some()),
            None => true,
        }
    }

    /// Whether `target` is one of the selected Log targets or below one.
    fn target_matches(&self, target: &str) -> bool {
        self.targets.is_empty()
            || self
                .targets
                .iter()
                .any(|wanted| target_is_or_below(target, wanted))
    }

    fn hidden_target_matches(&self, target: &str) -> bool {
        self.hidden
            .iter()
            .any(|hidden| target_is_or_below(target, hidden))
    }

    fn record_matches(&self, record: &Record<'_>) -> bool {
        if !self.target_matches(&record.target) || self.hidden_target_matches(&record.target) {
            return false;
        }
        if !self.fields.matches(record.fields) {
            return false;
        }
        self.text.as_ref().is_none_or(|text| {
            record
                .fields
                .is_some_and(|fields| raw_contains(fields, text))
        })
    }
}

fn target_is_or_below(target: &str, ancestor: &str) -> bool {
    target == ancestor
        || target
            .strip_prefix(ancestor)
            .is_some_and(|rest| rest.starts_with("::"))
}

/// Whether a value in `raw` contains `text`, comparing numbers by their raw text.
fn raw_contains(raw: &RawValue, text: &Text) -> bool {
    raw_contains_at(raw, text, 1)
}

fn string_contains(json: &str, text: &Text) -> bool {
    serde_json::from_str::<JsonString<'_>>(json).is_ok_and(|value| text.in_str(&value.0))
}

fn array_contains(json: &str, text: &Text, depth: u8) -> bool {
    if depth > MAX_VALUE_DEPTH {
        return false;
    }
    serde_json::from_str::<Vec<&RawValue>>(json).map_or_else(
        |_| text.in_str(json),
        |items| {
            items
                .iter()
                .any(|item| raw_contains_at(item, text, depth + 1))
        },
    )
}

fn object_contains(json: &str, text: &Text, depth: u8) -> bool {
    if depth > MAX_VALUE_DEPTH {
        return false;
    }
    let mut deserializer = serde_json::Deserializer::from_str(json);
    ObjectSearch { text, depth }
        .deserialize(&mut deserializer)
        .unwrap_or_else(|_| text.in_str(json))
}

fn raw_contains_at(raw: &RawValue, text: &Text, depth: u8) -> bool {
    if depth > MAX_VALUE_DEPTH {
        return false;
    }
    let json = raw.get();
    match json.as_bytes().first() {
        Some(b'"') => string_contains(json, text),
        Some(b't') => text.in_str("true"),
        Some(b'f') => text.in_str("false"),
        Some(b'n') => false,
        Some(b'[') => array_contains(json, text, depth + 1),
        Some(b'{') => object_contains(json, text, depth + 1),
        Some(_) => text.in_str(json),
        None => false,
    }
}

/// Checks an object's direct children against the Field filters.
struct FieldsSearch<'a>(&'a FieldFilters);

impl<'de> DeserializeSeed<'de> for FieldsSearch<'_> {
    type Value = bool;

    fn deserialize<D>(self, deserializer: D) -> Result<bool, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for FieldsSearch<'_> {
    type Value = bool;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A>(self, mut map: A) -> Result<bool, A::Error>
    where
        A: MapAccess<'de>,
    {
        let FieldFilters { wanted, excluded } = self.0;
        let mut hits = vec![false; wanted.len()];
        let mut dropped = false;
        while let Some(JsonString(key)) = map.next_key()? {
            let value: &RawValue = map.next_value()?;
            if key == "message" {
                continue;
            }
            for (hit, group) in hits.iter_mut().zip(wanted) {
                *hit = *hit || (key == group.key.as_str() && group.matches_value(value));
            }
            dropped = dropped
                || excluded.iter().any(|filter| {
                    key == filter.key.as_str() && field_value_matches(value, &filter.value)
                });
        }
        Ok(!dropped && hits.iter().all(|hit| *hit))
    }
}

/// Searches an object's values without allocating its keys.
struct ObjectSearch<'text> {
    text: &'text Text,
    depth: u8,
}

impl<'de> DeserializeSeed<'de> for ObjectSearch<'_> {
    type Value = bool;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for ObjectSearch<'_> {
    type Value = bool;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON object")
    }

    fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut found = false;
        while map.next_key::<IgnoredAny>()?.is_some() {
            if found {
                map.next_value::<IgnoredAny>()?;
            } else {
                let value: &'de RawValue = map.next_value()?;
                found = raw_contains_at(value, self.text, self.depth);
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO_WIFI: &[u8] = br#"{"timestamp":"2026-11-25T10:00:00Z","level":"INFO","fields":{"message":"Wi-Fi up","ssid":"Home","attempt":3},"target":"cadmus_core::device::wifi"}"#;
    const WARN_LIBRARY: &[u8] = br#"{"timestamp":"2026-11-25T10:00:01Z","level":"WARN","fields":{"message":"slow import","path":"/mnt/onboard/Caf\u00e9"},"target":"cadmus_core::library"}"#;
    const ERROR_QUOTED: &[u8] = br#"{"timestamp":"2026-11-25T10:00:02Z","level":"ERROR","fields":{"message":"said \"hello\" to \\wifi"},"target":"cadmus_core::view"}"#;
    const INFO_DEVICES: &[u8] = br#"{"timestamp":"2026-11-25T10:00:03Z","level":"INFO","fields":{"message":"listed"},"target":"cadmus_core::devices"}"#;
    fn filter(levels: &[LogLevel], targets: &[&str], text: &str) -> LineFilter {
        LineFilter::new(Some(&LogFilter {
            levels: levels.iter().map(|level| (*level).into()).collect(),
            targets: targets.iter().map(|target| (*target).to_owned()).collect(),
            text: text.to_owned(),
            ..Default::default()
        }))
    }

    fn field(key: &str, r#match: FieldMatch, value: &str) -> FieldFilter {
        FieldFilter {
            key: key.to_owned(),
            r#match: r#match.into(),
            value: value.to_owned(),
            ..Default::default()
        }
    }

    fn field_filter(fields: &[FieldFilter], hidden_targets: &[&str]) -> LineFilter {
        LineFilter::new(Some(&LogFilter {
            fields: fields.to_vec(),
            hidden_targets: hidden_targets
                .iter()
                .map(|target| (*target).to_owned())
                .collect(),
            ..Default::default()
        }))
    }

    #[test]
    fn an_empty_filter_keeps_every_line_including_plain_text() {
        let keep = filter(&[], &[], "");
        assert!(keep.matches(INFO_WIFI));
        assert!(keep.matches(b"panicked at src/main.rs"));
        assert!(keep.matches(b""));
    }

    #[test]
    fn levels_select_by_the_lines_own_level() {
        let warn_or_error = filter(
            &[LogLevel::LOG_LEVEL_WARN, LogLevel::LOG_LEVEL_ERROR],
            &[],
            "",
        );
        assert!(!warn_or_error.matches(INFO_WIFI));
        assert!(warn_or_error.matches(WARN_LIBRARY));
        assert!(warn_or_error.matches(ERROR_QUOTED));
    }

    #[test]
    fn a_field_named_level_does_not_change_the_lines_level() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"level":"ERROR"},"target":"a"}"#;
        assert!(!filter(&[LogLevel::LOG_LEVEL_ERROR], &[], "").matches(line));
        assert!(filter(&[LogLevel::LOG_LEVEL_INFO], &[], "").matches(line));
    }

    #[test]
    fn a_target_keeps_itself_and_its_sub_targets_but_no_siblings() {
        let device = filter(&[], &["cadmus_core::device"], "");
        assert!(device.matches(INFO_WIFI));
        assert!(!device.matches(INFO_DEVICES));
        let exact = filter(&[], &["cadmus_core::device::wifi"], "");
        assert!(exact.matches(INFO_WIFI));
        let library = filter(&[], &["cadmus_core::library"], "");
        assert!(library.matches(WARN_LIBRARY));
        assert!(!library.matches(INFO_WIFI));
    }

    #[test]
    fn a_target_with_json_escapes_matches_its_decoded_target() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"x"},"target":"cadmus_core::Caf\u00e9"}"#;
        assert!(filter(&[], &["cadmus_core::Café"], "").matches(line));
        assert!(!filter(&[], &["cadmus_core::Cafe"], "").matches(line));
    }

    #[test]
    fn an_unspecified_level_and_an_empty_target_are_ignored() {
        let levels_only = filter(&[LogLevel::LOG_LEVEL_UNSPECIFIED], &[], "");
        assert!(levels_only.matches(INFO_WIFI));
        assert!(levels_only.matches(b"plain"));
        let blank_target = filter(&[], &[""], "");
        assert!(blank_target.matches(INFO_WIFI));
        let blank_with_other = filter(&[], &["", "cadmus_core::library"], "");
        assert!(blank_with_other.matches(WARN_LIBRARY));
        assert!(!blank_with_other.matches(INFO_WIFI));
    }

    #[test]
    fn a_target_named_in_a_field_is_not_the_lines_target() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"x","target":"cadmus_core::library"},"target":"cadmus_core::view"}"#;
        assert!(!filter(&[], &["cadmus_core::library"], "").matches(line));
    }

    #[test]
    fn text_matches_the_message_and_any_field_value_in_any_case() {
        assert!(filter(&[], &[], "WI-FI").matches(INFO_WIFI));
        assert!(filter(&[], &[], "home").matches(INFO_WIFI));
        assert!(filter(&[], &[], "3").matches(INFO_WIFI));
        assert!(!filter(&[], &[], "ssid").matches(INFO_WIFI));
        assert!(!filter(&[], &[], "cadmus_core").matches(INFO_WIFI));
    }

    #[test]
    fn text_folds_unicode_case() {
        assert!(filter(&[], &[], "CAFÉ").matches(WARN_LIBRARY));
        assert!(filter(&[], &[], "café").matches(WARN_LIBRARY));
    }

    #[test]
    fn greek_final_sigma_matches_sigma_in_either_direction() {
        let upper = br#"{"timestamp":"t","level":"INFO","fields":{"message":"\u039b\u039f\u0393\u039f\u03a3"},"target":"a"}"#;
        assert!(filter(&[], &[], "λογος").matches(upper));
        let lower = br#"{"timestamp":"t","level":"INFO","fields":{"message":"\u03bb\u03bf\u03b3\u03bf\u03c2"},"target":"a"}"#;
        assert!(filter(&[], &[], "λογοσ").matches(lower));
    }

    #[test]
    fn a_non_ascii_needle_does_not_match_an_ascii_value() {
        assert!(!filter(&[], &[], "café").matches(INFO_WIFI));
        assert!(!filter(&[], &[], "café").matches(b"plain ascii"));
    }

    #[test]
    fn numbers_match_the_raw_json_text_rather_than_a_reprint() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"ratio":1.50,"scale":1e2,"big":12345678901234567890},"target":"a"}"#;
        assert!(filter(&[], &[], "1.50").matches(line));
        assert!(filter(&[], &[], "1e2").matches(line));
        assert!(filter(&[], &[], "12345678901234567890").matches(line));
    }

    #[test]
    fn text_searches_nested_values_and_leaves() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"items":[{"message":"deep"},{"ok":true}],"none":null},"target":"a"}"#;
        assert!(filter(&[], &[], "deep").matches(line));
        assert!(filter(&[], &[], "TRUE").matches(line));
        assert!(!filter(&[], &[], "null").matches(line));
    }

    #[test]
    fn text_with_json_escapes_matches_the_decoded_value() {
        assert!(filter(&[], &[], "said \"hello\"").matches(ERROR_QUOTED));
        assert!(filter(&[], &[], "\\wifi").matches(ERROR_QUOTED));
    }

    #[test]
    fn an_ascii_needle_matches_a_unicode_fold_equivalent() {
        let line = r#"{"timestamp":"t","level":"INFO","fields":{"message":"K"},"target":"a"}"#;
        assert!(filter(&[], &[], "k").matches(line.as_bytes()));
    }

    #[test]
    fn a_unicode_needle_matches_an_ascii_fold_equivalent() {
        let line = r#"{"timestamp":"t","level":"INFO","fields":{"message":"k"},"target":"a"}"#;
        assert!(filter(&[], &[], "\u{212a}").matches(line.as_bytes()));
    }

    #[test]
    fn a_malformed_line_with_a_level_key_is_not_a_record() {
        let broken = br#"{"level":"INFO","fields":{"message":"wifi""#;
        assert!(!filter(&[LogLevel::LOG_LEVEL_INFO], &[], "").matches(broken));
    }

    #[test]
    fn text_with_json_escapes_matches_before_a_later_field() {
        let registered = br#"{"timestamp":"t","level":"INFO","fields":{"library_id":1,"path":"\"/mnt/onboard/Books\"","name":"Books","message":"registered new library"},"target":"cadmus_core::library"}"#;
        assert!(filter(&[], &[], "\"/mnt/onboard/Books\"").matches(registered));
    }

    #[test]
    fn plain_lines_match_only_text() {
        let plain = b"cadmus.sh: CRASH_COUNT -ge 3, panicked at main";
        assert!(filter(&[], &[], "Panicked").matches(plain));
        assert!(!filter(&[], &[], "absent").matches(plain));
        assert!(!filter(&[LogLevel::LOG_LEVEL_INFO], &[], "").matches(plain));
        assert!(!filter(&[], &["cadmus"], "").matches(plain));
    }

    #[test]
    fn a_plain_line_with_accents_matches_only_text_it_holds() {
        let line = "cannot open /mnt/onboard/Caf\u{e9}.epub".as_bytes();
        assert!(filter(&[], &[], "CANNOT").matches(line));
        assert!(filter(&[], &[], "caf\u{c9}").matches(line));
        assert!(!filter(&[], &[], "nowhere").matches(line));
        assert!(!filter(&[], &[], "caf\u{e9}").matches(b"plain cafe"));
        assert!(filter(&[], &[], "bad").matches(b"bad byte \xff"));
        assert!(!filter(&[], &[], "nowhere").matches(b"bad byte \xff"));
    }

    #[test]
    fn a_malformed_json_line_is_plain_text() {
        let broken = br#"{"timestamp":"t","level":"INFO","fields":{"message":"wifi"#;
        assert!(filter(&[], &[], "wifi").matches(broken));
        assert!(!filter(&[], &["cadmus"], "wifi").matches(broken));
    }

    #[test]
    fn all_set_conditions_must_hold() {
        let combined = filter(
            &[LogLevel::LOG_LEVEL_INFO],
            &["cadmus_core::device"],
            "home",
        );
        assert!(combined.matches(INFO_WIFI));
        let wrong_level = filter(
            &[LogLevel::LOG_LEVEL_WARN],
            &["cadmus_core::device"],
            "home",
        );
        assert!(!wrong_level.matches(INFO_WIFI));
    }

    #[test]
    fn two_targets_keep_lines_from_either() {
        let either = filter(&[], &["cadmus_core::library", "cadmus_core::device"], "");
        assert!(either.matches(WARN_LIBRARY));
        assert!(either.matches(INFO_WIFI));
        assert!(!either.matches(ERROR_QUOTED));
    }

    #[test]
    fn an_empty_target_list_keeps_every_target() {
        let every = filter(&[], &[], "");
        assert!(every.matches(INFO_WIFI));
        assert!(every.matches(WARN_LIBRARY));
        assert!(every.matches(ERROR_QUOTED));
    }

    #[test]
    fn an_is_condition_matches_the_whole_string_and_its_case() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"m","ssid":"Home"},"target":"a"}"#;
        assert!(
            field_filter(&[field("ssid", FieldMatch::FIELD_MATCH_IS, "Home")], &[]).matches(line)
        );
        assert!(
            !field_filter(&[field("ssid", FieldMatch::FIELD_MATCH_IS, "Hom")], &[]).matches(line)
        );
        assert!(
            !field_filter(&[field("ssid", FieldMatch::FIELD_MATCH_IS, "home")], &[]).matches(line)
        );
    }

    #[test]
    fn a_string_value_compares_after_json_unescaping() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"m","quoted":"said \"hi\"","accent":"Caf\u00e9"},"target":"a"}"#;
        assert!(
            field_filter(
                &[field("quoted", FieldMatch::FIELD_MATCH_IS, "said \"hi\"")],
                &[]
            )
            .matches(line)
        );
        assert!(
            field_filter(&[field("accent", FieldMatch::FIELD_MATCH_IS, "Café")], &[]).matches(line)
        );
        assert!(
            !field_filter(&[field("accent", FieldMatch::FIELD_MATCH_IS, "Cafe")], &[])
                .matches(line)
        );
    }

    #[test]
    fn non_string_values_compare_by_their_raw_json_text() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"m","ratio":1.50,"zero":0,"ten":10,"ok":true},"target":"a"}"#;
        assert!(
            field_filter(&[field("ratio", FieldMatch::FIELD_MATCH_IS, "1.50")], &[]).matches(line)
        );
        assert!(
            !field_filter(&[field("ratio", FieldMatch::FIELD_MATCH_IS, "1.5")], &[]).matches(line)
        );
        assert!(field_filter(&[field("zero", FieldMatch::FIELD_MATCH_IS, "0")], &[]).matches(line));
        assert!(!field_filter(&[field("ten", FieldMatch::FIELD_MATCH_IS, "0")], &[]).matches(line));
        assert!(
            field_filter(&[field("ok", FieldMatch::FIELD_MATCH_IS, "true")], &[]).matches(line)
        );
        assert!(
            !field_filter(&[field("ok", FieldMatch::FIELD_MATCH_IS, "false")], &[]).matches(line)
        );
    }

    #[test]
    fn an_is_condition_with_a_repeated_key_matches_either_value() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"m","tag":"a","tag":"b"},"target":"a"}"#;
        assert!(field_filter(&[field("tag", FieldMatch::FIELD_MATCH_IS, "a")], &[]).matches(line));
        assert!(field_filter(&[field("tag", FieldMatch::FIELD_MATCH_IS, "b")], &[]).matches(line));
        assert!(!field_filter(&[field("tag", FieldMatch::FIELD_MATCH_IS, "c")], &[]).matches(line));
    }

    #[test]
    fn two_values_of_one_key_keep_either() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"m","ssid":"Home"},"target":"a"}"#;
        let either = field_filter(
            &[
                field("ssid", FieldMatch::FIELD_MATCH_IS, "Home"),
                field("ssid", FieldMatch::FIELD_MATCH_IS, "Office"),
            ],
            &[],
        );
        assert!(either.matches(line));
        let second = field_filter(
            &[
                field("ssid", FieldMatch::FIELD_MATCH_IS, "Office"),
                field("ssid", FieldMatch::FIELD_MATCH_IS, "Home"),
            ],
            &[],
        );
        assert!(second.matches(line));
        let neither = field_filter(
            &[
                field("ssid", FieldMatch::FIELD_MATCH_IS, "Office"),
                field("ssid", FieldMatch::FIELD_MATCH_IS, "Cafe"),
            ],
            &[],
        );
        assert!(!neither.matches(line));
    }

    #[test]
    fn every_wanted_field_key_must_match() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"m","ssid":"Home","attempt":3},"target":"a"}"#;
        assert!(
            field_filter(
                &[
                    field("ssid", FieldMatch::FIELD_MATCH_IS, "Home"),
                    field("attempt", FieldMatch::FIELD_MATCH_IS, "3"),
                ],
                &[]
            )
            .matches(line)
        );
        assert!(
            !field_filter(
                &[
                    field("ssid", FieldMatch::FIELD_MATCH_IS, "Home"),
                    field("attempt", FieldMatch::FIELD_MATCH_IS, "4"),
                ],
                &[]
            )
            .matches(line)
        );
    }

    #[test]
    fn a_wanted_key_and_a_hidden_value_must_both_hold() {
        let keep = field_filter(
            &[
                field("path", FieldMatch::FIELD_MATCH_PRESENT, ""),
                field("value", FieldMatch::FIELD_MATCH_IS_NOT, "0"),
            ],
            &[],
        );
        assert!(keep.matches(br#"{"level":"INFO","fields":{"path":"/x","value":1},"target":"a"}"#));
        assert!(keep.matches(br#"{"level":"INFO","fields":{"path":"/x"},"target":"a"}"#));
        assert!(
            !keep.matches(br#"{"level":"INFO","fields":{"path":"/x","value":0},"target":"a"}"#)
        );
        assert!(!keep.matches(br#"{"level":"INFO","fields":{"value":1},"target":"a"}"#));
    }

    #[test]
    fn a_selection_drops_a_malformed_line_that_a_hide_filter_keeps() {
        let cut = br#"{"level":"INFO","target":"a::b","fields":{"path":"/x","message":"wifi"#;
        let with = |levels: &[LogLevel], targets: &[&str], text: &str| {
            LineFilter::new(Some(&LogFilter {
                levels: levels.iter().map(|level| (*level).into()).collect(),
                targets: targets.iter().map(|target| (*target).to_owned()).collect(),
                text: text.to_owned(),
                fields: vec![field("path", FieldMatch::FIELD_MATCH_IS_NOT, "/x")],
                hidden_targets: vec!["a::b".to_owned()],
                ..Default::default()
            }))
        };
        assert!(with(&[], &[], "").matches(cut));
        assert!(with(&[], &[], "WIFI").matches(cut));
        assert!(!with(&[], &[], "nowhere").matches(cut));
        assert!(!with(&[LogLevel::LOG_LEVEL_INFO], &[], "").matches(cut));
        assert!(!with(&[], &["a"], "").matches(cut));
    }

    #[test]
    fn presence_matches_even_a_null_value() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"m","note":null},"target":"a"}"#;
        assert!(
            field_filter(&[field("note", FieldMatch::FIELD_MATCH_PRESENT, "")], &[]).matches(line)
        );
        assert!(
            !field_filter(&[field("absent", FieldMatch::FIELD_MATCH_PRESENT, "")], &[])
                .matches(line)
        );
    }

    #[test]
    fn a_key_only_inside_a_nested_object_does_not_hit() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"m","nested":{"ssid":"Home"}},"target":"a"}"#;
        assert!(
            !field_filter(&[field("ssid", FieldMatch::FIELD_MATCH_IS, "Home")], &[]).matches(line)
        );
        assert!(
            !field_filter(&[field("ssid", FieldMatch::FIELD_MATCH_PRESENT, "")], &[]).matches(line)
        );
        assert!(
            field_filter(
                &[field("ssid", FieldMatch::FIELD_MATCH_IS_NOT, "Home")],
                &[]
            )
            .matches(line)
        );
    }

    #[test]
    fn a_key_inside_a_string_value_does_not_hit() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"m","text":"\"ssid\":\"Home\""},"target":"a"}"#;
        assert!(
            !field_filter(&[field("ssid", FieldMatch::FIELD_MATCH_IS, "Home")], &[]).matches(line)
        );
        assert!(
            !field_filter(&[field("ssid", FieldMatch::FIELD_MATCH_PRESENT, "")], &[]).matches(line)
        );
    }

    #[test]
    fn message_never_counts_as_a_log_field() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"hello"},"target":"a"}"#;
        assert!(
            !field_filter(
                &[field("message", FieldMatch::FIELD_MATCH_IS, "hello")],
                &[]
            )
            .matches(line)
        );
        assert!(
            !field_filter(
                &[field("message", FieldMatch::FIELD_MATCH_PRESENT, "")],
                &[]
            )
            .matches(line)
        );
        assert!(
            field_filter(
                &[field("message", FieldMatch::FIELD_MATCH_IS_NOT, "hello")],
                &[]
            )
            .matches(line)
        );
    }

    #[test]
    fn an_unspecified_match_and_an_empty_key_are_ignored() {
        let ignored = field_filter(
            &[
                field("ssid", FieldMatch::FIELD_MATCH_UNSPECIFIED, "Other"),
                field("", FieldMatch::FIELD_MATCH_IS, "Other"),
                field("", FieldMatch::FIELD_MATCH_PRESENT, ""),
                field("", FieldMatch::FIELD_MATCH_IS_NOT, "Home"),
            ],
            &[],
        );
        assert!(ignored.matches(INFO_WIFI));
        assert!(ignored.matches(b"plain"));
    }

    #[test]
    fn a_dot_is_part_of_a_field_key() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"m","log.target":"a::b"},"target":"a"}"#;
        assert!(
            field_filter(
                &[field("log.target", FieldMatch::FIELD_MATCH_IS, "a::b")],
                &[]
            )
            .matches(line)
        );
        assert!(
            !field_filter(&[field("log", FieldMatch::FIELD_MATCH_IS, "a::b")], &[]).matches(line)
        );
        assert!(
            !field_filter(&[field("target", FieldMatch::FIELD_MATCH_IS, "a::b")], &[])
                .matches(line)
        );
    }

    #[test]
    fn an_is_not_condition_keeps_missing_fields_and_drops_the_exact_value() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"m","ssid":"Home"},"target":"a"}"#;
        assert!(
            !field_filter(
                &[field("ssid", FieldMatch::FIELD_MATCH_IS_NOT, "Home")],
                &[]
            )
            .matches(line)
        );
        assert!(
            field_filter(&[field("ssid", FieldMatch::FIELD_MATCH_IS_NOT, "Hom")], &[])
                .matches(line)
        );
        assert!(
            field_filter(
                &[field("absent", FieldMatch::FIELD_MATCH_IS_NOT, "Home")],
                &[]
            )
            .matches(line)
        );
    }

    #[test]
    fn a_hidden_target_drops_itself_and_its_sub_targets() {
        let hidden = field_filter(&[], &["a::b"]);
        let itself =
            br#"{"timestamp":"t","level":"INFO","fields":{"message":"m"},"target":"a::b"}"#;
        let below =
            br#"{"timestamp":"t","level":"INFO","fields":{"message":"m"},"target":"a::b::c"}"#;
        let sibling =
            br#"{"timestamp":"t","level":"INFO","fields":{"message":"m"},"target":"a::bc"}"#;
        assert!(!hidden.matches(itself));
        assert!(!hidden.matches(below));
        assert!(hidden.matches(sibling));
    }

    #[test]
    fn a_hidden_target_wins_over_a_selected_target() {
        let hidden_selected = LineFilter::new(Some(&LogFilter {
            targets: vec!["a".to_owned()],
            hidden_targets: vec!["a::b".to_owned()],
            ..Default::default()
        }));
        let hidden =
            br#"{"timestamp":"t","level":"INFO","fields":{"message":"m"},"target":"a::b"}"#;
        let selected =
            br#"{"timestamp":"t","level":"INFO","fields":{"message":"m"},"target":"a::c"}"#;
        assert!(!hidden_selected.matches(hidden));
        assert!(hidden_selected.matches(selected));
    }

    #[test]
    fn a_field_named_target_is_not_the_lines_target_for_hiding() {
        let line = br#"{"timestamp":"t","level":"INFO","fields":{"message":"m","target":"a::b"},"target":"a::c"}"#;
        assert!(field_filter(&[], &["a::b"]).matches(line));
        assert!(!field_filter(&[], &["a::c"]).matches(line));
    }

    #[test]
    fn plain_and_malformed_lines_are_dropped_by_is_and_present_but_kept_by_is_not_and_hidden() {
        let plain = b"panicked at src/main.rs";
        let malformed = br#"{"target":"a::b","fields":{"ssid":"Home","message":"wifi"#;
        let is = field_filter(&[field("ssid", FieldMatch::FIELD_MATCH_IS, "Home")], &[]);
        let present = field_filter(&[field("ssid", FieldMatch::FIELD_MATCH_PRESENT, "")], &[]);
        let is_not = field_filter(
            &[field("ssid", FieldMatch::FIELD_MATCH_IS_NOT, "Home")],
            &[],
        );
        let hidden = field_filter(&[], &["a::b"]);
        let lines: [&[u8]; 2] = [plain, malformed];
        for line in lines {
            assert!(!is.matches(line));
            assert!(!present.matches(line));
            assert!(is_not.matches(line));
            assert!(hidden.matches(line));
        }
    }

    #[test]
    fn level_field_hidden_target_and_text_all_apply() {
        let build = |levels: &[LogLevel], hidden: &[&str], text: &str, ssid: &str| {
            LineFilter::new(Some(&LogFilter {
                levels: levels.iter().map(|level| (*level).into()).collect(),
                targets: vec!["cadmus_core::device".to_owned()],
                text: text.to_owned(),
                fields: vec![field("ssid", FieldMatch::FIELD_MATCH_IS, ssid)],
                hidden_targets: hidden.iter().map(|target| (*target).to_owned()).collect(),
                ..Default::default()
            }))
        };
        assert!(
            !build(
                &[LogLevel::LOG_LEVEL_INFO],
                &["cadmus_core::device::wifi"],
                "wi-fi",
                "Home"
            )
            .matches(INFO_WIFI)
        );
        assert!(
            build(
                &[LogLevel::LOG_LEVEL_INFO],
                &["cadmus_core::library"],
                "wi-fi",
                "Home"
            )
            .matches(INFO_WIFI)
        );
        assert!(!build(&[LogLevel::LOG_LEVEL_WARN], &[], "wi-fi", "Home").matches(INFO_WIFI));
        assert!(!build(&[LogLevel::LOG_LEVEL_INFO], &[], "nope", "Home").matches(INFO_WIFI));
        assert!(!build(&[LogLevel::LOG_LEVEL_INFO], &[], "wi-fi", "Other").matches(INFO_WIFI));
    }

    #[test]
    fn a_line_cut_at_64_kib_behaves_as_not_json() {
        let mut cut =
            br#"{"timestamp":"t","level":"INFO","target":"a::b","fields":{"ssid":"Home","blob":"x"#
                .to_vec();
        cut.resize(64 * 1024, b'a');
        assert!(
            !field_filter(&[field("ssid", FieldMatch::FIELD_MATCH_IS, "Home")], &[]).matches(&cut)
        );
        assert!(
            !field_filter(&[field("ssid", FieldMatch::FIELD_MATCH_PRESENT, "")], &[]).matches(&cut)
        );
        assert!(
            field_filter(
                &[field("ssid", FieldMatch::FIELD_MATCH_IS_NOT, "Home")],
                &[]
            )
            .matches(&cut)
        );
        assert!(field_filter(&[], &["a::b"]).matches(&cut));
    }
}
