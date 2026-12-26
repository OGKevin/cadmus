//! Scans a log once for the facts the filter choices need.
//!
//! The scan keeps the counts it has seen so far and can pick up from the last
//! complete line, which is how the Current run's summary resumes after the log
//! grew and how a snapshot is streamed while the scan runs.

use super::filter::{JsonString, level_from_name};
use buffa_types::google::protobuf::Timestamp;
use cadmus_api_proto::cadmus::api::public::v1::{
    FieldCount, LevelCount, LogLevel, LogSummary, TargetCount,
};
use rustc_hash::FxHashMap;
use serde::de::{DeserializeSeed, IgnoredAny, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::borrow::Cow;
use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

const BLOCK: usize = 1024 * 1024;

/// Bytes scanned between two streamed snapshots.
const SNAPSHOT_EVERY: u64 = 8 * 1024 * 1024;

/// The facts of one line apart from its Log fields.
#[derive(Default, Deserialize)]
struct Head<'a> {
    #[serde(borrow, default)]
    timestamp: Cow<'a, str>,
    #[serde(borrow, default)]
    level: Cow<'a, str>,
    #[serde(borrow, default)]
    target: Cow<'a, str>,
}

/// Counts the lines that carry each name.
///
/// Neighbouring lines mostly come from the same place in the code and carry the
/// same names in the same order, so a name is first compared with the previous
/// line's name at its position and hashed only when it differs.
#[derive(Clone, Default, Debug)]
struct LineCounts {
    slots: FxHashMap<String, usize>,
    names: Vec<(String, u64)>,
    /// Slots of the line being read. A malformed line never commits them.
    pending: Vec<usize>,
    previous: Vec<usize>,
}

impl PartialEq for LineCounts {
    fn eq(&self, other: &Self) -> bool {
        self.sorted() == other.sorted()
    }
}

impl LineCounts {
    fn note(&mut self, name: Cow<'_, str>) {
        let slot = match self.previous.get(self.pending.len()) {
            Some(slot) if self.names[*slot].0 == name => *slot,
            _ => self.slot(name),
        };
        if !self.pending.contains(&slot) {
            self.pending.push(slot);
        }
    }

    fn slot(&mut self, name: Cow<'_, str>) -> usize {
        if let Some(slot) = self.slots.get(name.as_ref()) {
            return *slot;
        }
        let slot = self.names.len();
        self.names.push((name.clone().into_owned(), 0));
        self.slots.insert(name.into_owned(), slot);
        slot
    }

    fn commit(&mut self) {
        for slot in &self.pending {
            self.names[*slot].1 += 1;
        }
        std::mem::swap(&mut self.pending, &mut self.previous);
        self.pending.clear();
    }

    /// Most lines first, then by name.
    fn sorted(&self) -> Vec<(&str, u64)> {
        let mut counts: Vec<(&str, u64)> = self
            .names
            .iter()
            .filter(|(_, lines)| *lines > 0)
            .map(|(name, lines)| (name.as_str(), *lines))
            .collect();
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        counts
    }
}

/// Reads a line's [`Head`] and notes its Log fields in the same pass.
struct LineSeed<'a>(&'a mut LineCounts);

impl<'de> DeserializeSeed<'de> for LineSeed<'_> {
    type Value = Head<'de>;

    fn deserialize<D>(self, deserializer: D) -> Result<Head<'de>, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for LineSeed<'_> {
    type Value = Head<'de>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a log line")
    }

    fn visit_map<A>(self, mut map: A) -> Result<Head<'de>, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut head = Head::default();
        while let Some(JsonString(key)) = map.next_key()? {
            match key.as_ref() {
                "timestamp" => head.timestamp = map.next_value::<JsonString>()?.0,
                "level" => head.level = map.next_value::<JsonString>()?.0,
                "target" => head.target = map.next_value::<JsonString>()?.0,
                "fields" => map.next_value_seed(FieldsSeed(&mut *self.0))?,
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        Ok(head)
    }
}

struct FieldsSeed<'a>(&'a mut LineCounts);

impl<'de> DeserializeSeed<'de> for FieldsSeed<'_> {
    type Value = ();

    fn deserialize<D>(self, deserializer: D) -> Result<(), D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for FieldsSeed<'_> {
    type Value = ();

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an object of Log fields")
    }

    fn visit_map<A>(self, mut map: A) -> Result<(), A::Error>
    where
        A: MapAccess<'de>,
    {
        while let Some(JsonString(key)) = map.next_key()? {
            map.next_value::<IgnoredAny>()?;
            if key != "message" {
                self.0.note(key);
            }
        }
        Ok(())
    }
}

/// What the scan has seen up to `offset`, the end of the last complete line.
#[derive(Clone, Default, Debug, PartialEq)]
pub(super) struct Tally {
    targets: LineCounts,
    /// Direct children of `fields` other than `message`.
    fields: LineCounts,
    levels: [u64; 6],
    lines: u64,
    first_timestamp: String,
    last_timestamp: String,
    offset: u64,
}

impl Tally {
    fn record(&mut self, line: &[u8]) {
        self.lines += 1;
        if line.first() != Some(&b'{') {
            return;
        }
        let Some(head) = self.read(line) else {
            return;
        };
        if let Some(level) = level_from_name(head.level.as_bytes()) {
            self.levels[level as usize] += 1;
        }
        if !head.target.is_empty() {
            self.targets.note(head.target);
            self.targets.commit();
        }
        if !head.timestamp.is_empty() {
            if self.first_timestamp.is_empty() {
                self.first_timestamp.push_str(&head.timestamp);
            }
            self.last_timestamp.clear();
            self.last_timestamp.push_str(&head.timestamp);
        }
    }

    /// Reads a line and counts its Log fields. Checking UTF-8 once for the whole
    /// line is cheaper than once per string. A line whose `fields` is not an
    /// object, or that is not UTF-8 throughout, can still have a [`Head`].
    fn read<'a>(&mut self, line: &'a [u8]) -> Option<Head<'a>> {
        self.fields.pending.clear();
        let head = std::str::from_utf8(line).ok().and_then(|line| {
            let mut json = serde_json::Deserializer::from_str(line);
            let head = LineSeed(&mut self.fields).deserialize(&mut json).ok()?;
            json.end().ok()?;
            Some(head)
        });
        if head.is_none() {
            return serde_json::from_slice(line).ok();
        }
        self.fields.commit();
        head
    }

    /// End of the last complete line counted.
    pub(super) fn offset(&self) -> u64 {
        self.offset
    }

    /// The snapshot to send. `size` is the file size the scan is working to.
    pub(super) fn to_proto(&self, size: u64, done: bool) -> LogSummary {
        LogSummary {
            targets: self
                .targets
                .sorted()
                .into_iter()
                .map(|(target, lines)| TargetCount {
                    target: target.to_owned(),
                    lines,
                    ..Default::default()
                })
                .collect(),
            fields: self
                .fields
                .sorted()
                .into_iter()
                .map(|(key, lines)| FieldCount {
                    key: key.to_owned(),
                    lines,
                    ..Default::default()
                })
                .collect(),
            levels: [
                LogLevel::LOG_LEVEL_TRACE,
                LogLevel::LOG_LEVEL_DEBUG,
                LogLevel::LOG_LEVEL_INFO,
                LogLevel::LOG_LEVEL_WARN,
                LogLevel::LOG_LEVEL_ERROR,
            ]
            .into_iter()
            .filter(|level| self.levels[*level as usize] > 0)
            .map(|level| LevelCount {
                level: level.into(),
                lines: self.levels[level as usize],
                ..Default::default()
            })
            .collect(),
            lines: self.lines,
            first_timestamp: timestamp_of(&self.first_timestamp).into(),
            last_timestamp: timestamp_of(&self.last_timestamp).into(),
            scanned: self.offset,
            size,
            done,
            ..Default::default()
        }
    }
}

/// The `Timestamp` a log line's RFC 3339 time names, or `None` when unparseable.
fn timestamp_of(text: &str) -> Option<Timestamp> {
    let parsed = chrono::DateTime::parse_from_rfc3339(text).ok()?;
    Some(Timestamp {
        seconds: parsed.timestamp(),
        nanos: parsed.timestamp_subsec_nanos() as i32,
        ..Default::default()
    })
}

/// Continues `tally` through the rest of `path`, calling `snapshot` as it goes.
///
/// `snapshot` receives the tally after every [`SNAPSHOT_EVERY`] bytes and
/// returns `false` to stop, as a request whose client is gone does. The
/// returned flag says whether the scan reached the end of the file. An
/// unterminated last line is left for the next scan.
///
/// # Errors
///
/// Returns the I/O error of the file.
pub(super) fn scan(
    path: &Path,
    mut tally: Tally,
    mut snapshot: impl FnMut(&Tally) -> bool,
) -> io::Result<(Tally, bool)> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(tally.offset))?;
    let mut block = vec![0u8; BLOCK];
    let mut carry: Vec<u8> = Vec::new();
    let mut since_snapshot = 0u64;
    loop {
        let read = file.read(&mut block)?;
        if read == 0 {
            return Ok((tally, true));
        }
        let data = &block[..read];
        let block_start = tally.offset + carry.len() as u64;
        let mut from = 0;
        let mut complete = true;
        if !carry.is_empty() {
            match memchr::memchr(b'\n', data) {
                Some(index) => {
                    carry.extend_from_slice(&data[..index]);
                    tally.record(&carry);
                    carry.clear();
                    from = index + 1;
                }
                None => {
                    carry.extend_from_slice(data);
                    complete = false;
                }
            }
        }
        if complete {
            while let Some(index) = memchr::memchr(b'\n', &data[from..]) {
                tally.record(&data[from..from + index]);
                from += index + 1;
            }
            carry.clear();
            if from < read {
                carry.extend_from_slice(&data[from..]);
            }
            tally.offset = block_start + from as u64;
        }
        since_snapshot += read as u64;
        if since_snapshot >= SNAPSHOT_EVERY {
            since_snapshot = 0;
            if !snapshot(&tally) {
                return Ok((tally, false));
            }
        }
    }
}

/// How a file looked when it was scanned.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Stamp {
    pub(super) size: u64,
    pub(super) modified: Option<SystemTime>,
}

impl Stamp {
    pub(super) fn of(metadata: &std::fs::Metadata) -> Self {
        Self {
            size: metadata.len(),
            modified: metadata.modified().ok(),
        }
    }
}

/// What a request has to do to summarise a file.
pub(super) enum Plan {
    /// The file is as the cached scan saw it.
    Cached(Tally),
    /// Scan from this tally: empty for a first scan, partial for a resumed one.
    Scan(Tally),
}

/// Finished scans, kept for the Companion session.
#[derive(Default)]
pub(in crate::api) struct SummaryCache {
    entries: Mutex<FxHashMap<PathBuf, (Stamp, Tally)>>,
}

impl SummaryCache {
    /// Decides how to summarise `path` given its current `stamp`.
    ///
    /// An unchanged file comes from the cache. A grown Current run resumes
    /// after the lines already counted. Anything else starts over, because a
    /// file that shrank or changed in place may no longer hold those lines.
    pub(super) fn plan(&self, path: &Path, stamp: Stamp, current: bool) -> Plan {
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match entries.get(path) {
            Some((cached, tally)) if *cached == stamp => Plan::Cached(tally.clone()),
            Some((cached, tally)) if current && stamp.size > cached.size => {
                Plan::Scan(tally.clone())
            }
            _ => Plan::Scan(Tally::default()),
        }
    }

    /// Keeps a scan that reached the end of the file.
    pub(super) fn store(&self, path: &Path, stamp: Stamp, tally: Tally) {
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(path.to_path_buf(), (stamp, tally));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn json(level: &str, target: &str, time: &str) -> String {
        format!(
            r#"{{"timestamp":"{time}","level":"{level}","fields":{{"message":"m","target":"decoy"}},"target":"{target}"}}"#
        )
    }

    fn log_of(lines: &[String]) -> tempfile::NamedTempFile {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        for line in lines {
            writeln!(file, "{line}").unwrap();
        }
        file
    }

    fn scanned(path: &Path, tally: Tally) -> Tally {
        scan(path, tally, |_| true).unwrap().0
    }

    fn ts(text: &str) -> Timestamp {
        timestamp_of(text).expect("valid test time")
    }

    #[test]
    fn counts_targets_levels_lines_and_the_time_range() {
        let file = log_of(&[
            json("INFO", "a::b", "2026-11-25T10:00:00Z"),
            json("WARN", "a::b", "2026-11-25T10:00:01Z"),
            "plain launcher output".to_owned(),
            json("INFO", "c", "2026-11-25T10:00:02Z"),
        ]);
        let summary = scanned(file.path(), Tally::default()).to_proto(0, true);
        assert_eq!(summary.lines, 4);
        let targets: Vec<(&str, u64)> = summary
            .targets
            .iter()
            .map(|t| (t.target.as_str(), t.lines))
            .collect();
        assert_eq!(targets, [("a::b", 2), ("c", 1)]);
        let levels: Vec<(LogLevel, u64)> = summary
            .levels
            .iter()
            .map(|l| (l.level.as_known().unwrap(), l.lines))
            .collect();
        assert_eq!(
            levels,
            [(LogLevel::LOG_LEVEL_INFO, 2), (LogLevel::LOG_LEVEL_WARN, 1)]
        );
        assert_eq!(
            summary.first_timestamp.as_option().map(|time| time.seconds),
            Some(ts("2026-11-25T10:00:00Z").seconds)
        );
        assert_eq!(
            summary.last_timestamp.as_option().map(|time| time.seconds),
            Some(ts("2026-11-25T10:00:02Z").seconds)
        );
        assert!(summary.done);
    }

    #[test]
    fn an_unparseable_timestamp_leaves_the_summary_times_unset() {
        let file = log_of(&[json("INFO", "a", "not-a-time"), json("INFO", "a", "")]);
        let summary = scanned(file.path(), Tally::default()).to_proto(0, true);
        assert!(summary.first_timestamp.is_unset());
        assert!(summary.last_timestamp.is_unset());
    }

    #[test]
    fn the_summary_keeps_the_first_and_last_time_in_file_order() {
        let file = log_of(&[
            json("INFO", "a", "2026-11-25T10:00:02Z"),
            json("INFO", "a", "2026-11-25T10:00:01Z"),
            json("INFO", "a", "2026-11-25T10:00:03Z"),
        ]);
        let summary = scanned(file.path(), Tally::default()).to_proto(0, true);
        assert_eq!(
            summary.first_timestamp.as_option().map(|time| time.seconds),
            Some(ts("2026-11-25T10:00:02Z").seconds)
        );
        assert_eq!(
            summary.last_timestamp.as_option().map(|time| time.seconds),
            Some(ts("2026-11-25T10:00:03Z").seconds)
        );
    }

    #[test]
    fn resuming_counts_only_the_new_lines() {
        let mut file = log_of(&[json("INFO", "a", "t1"), json("INFO", "a", "t2")]);
        let first = scanned(file.path(), Tally::default());
        assert_eq!(first.lines, 2);
        writeln!(file, "{}", json("ERROR", "b", "t3")).unwrap();
        let resumed = scanned(file.path(), first.clone());
        assert_eq!(resumed.lines, 3);
        assert_eq!(resumed, scanned(file.path(), Tally::default()));
        assert_eq!(resumed.offset, file.as_file().metadata().unwrap().len());
    }

    #[test]
    fn an_unterminated_last_line_is_left_for_the_next_scan() {
        let mut file = log_of(&[json("INFO", "a", "t1")]);
        write!(file, "{{\"level\":\"INFO\"").unwrap();
        let tally = scanned(file.path(), Tally::default());
        assert_eq!(tally.lines, 1);
        writeln!(file, ",\"target\":\"b\"}}").unwrap();
        let tally = scanned(file.path(), tally);
        assert_eq!(tally.lines, 2);
        assert_eq!(tally.targets.sorted(), [("a", 1), ("b", 1)]);
    }

    #[test]
    fn snapshots_stream_while_scanning_and_stop_when_declined() {
        let line = json("INFO", "a", "t");
        let count = (SNAPSHOT_EVERY as usize / (line.len() + 1)) * 2 + 10;
        let file = log_of(&vec![line; count]);
        let mut seen = Vec::new();
        let (tally, finished) = scan(file.path(), Tally::default(), |tally| {
            seen.push(tally.lines);
            true
        })
        .unwrap();
        assert!(finished);
        assert!(seen.len() >= 2, "{seen:?}");
        assert!(seen.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(seen.iter().all(|lines| *lines < tally.lines));

        let (stopped, finished) = scan(file.path(), Tally::default(), |_| false).unwrap();
        assert!(!finished);
        assert!(stopped.lines < tally.lines);
    }

    fn fields_of(summary: &LogSummary) -> Vec<(&str, u64)> {
        summary
            .fields
            .iter()
            .map(|field| (field.key.as_str(), field.lines))
            .collect()
    }

    #[test]
    fn counts_fields_most_lines_first_then_by_name() {
        let file = log_of(&[
            r#"{"level":"INFO","fields":{"message":"m","z":1,"b":1,"a":1},"target":"t"}"#
                .to_owned(),
            r#"{"level":"INFO","fields":{"c":1,"b":1,"a":1},"target":"t"}"#.to_owned(),
            r#"{"level":"INFO","fields":{"a":1},"target":"t"}"#.to_owned(),
        ]);
        let summary = scanned(file.path(), Tally::default()).to_proto(0, true);
        assert_eq!(
            fields_of(&summary),
            [("a", 3), ("b", 2), ("c", 1), ("z", 1)]
        );
    }

    #[test]
    fn message_is_not_listed_as_a_field() {
        let file =
            log_of(&[r#"{"level":"INFO","fields":{"message":"m"},"target":"t"}"#.to_owned()]);
        let summary = scanned(file.path(), Tally::default()).to_proto(0, true);
        assert!(summary.fields.is_empty());
    }

    #[test]
    fn a_nested_object_counts_only_its_own_key() {
        let file = log_of(&[
            r#"{"level":"INFO","fields":{"outer":{"inner":1,"deeper":{"leaf":2}}},"target":"t"}"#
                .to_owned(),
        ]);
        let summary = scanned(file.path(), Tally::default()).to_proto(0, true);
        assert_eq!(fields_of(&summary), [("outer", 1)]);
    }

    #[test]
    fn lines_without_an_object_fields_map_still_count_level_and_target() {
        let file = log_of(&[
            r#"{"level":"WARN","target":"a"}"#.to_owned(),
            r#"{"level":"ERROR","fields":["x"],"target":"b"}"#.to_owned(),
            r#"{"level":"INFO","fields":null,"target":"c"}"#.to_owned(),
        ]);
        let summary = scanned(file.path(), Tally::default()).to_proto(0, true);
        assert_eq!(summary.lines, 3);
        assert!(summary.fields.is_empty());
        let targets: Vec<(&str, u64)> = summary
            .targets
            .iter()
            .map(|target| (target.target.as_str(), target.lines))
            .collect();
        assert_eq!(targets, [("a", 1), ("b", 1), ("c", 1)]);
        let levels: Vec<(LogLevel, u64)> = summary
            .levels
            .iter()
            .map(|level| (level.level.as_known().unwrap(), level.lines))
            .collect();
        assert_eq!(
            levels,
            [
                (LogLevel::LOG_LEVEL_INFO, 1),
                (LogLevel::LOG_LEVEL_WARN, 1),
                (LogLevel::LOG_LEVEL_ERROR, 1),
            ]
        );
    }

    #[test]
    fn malformed_or_truncated_lines_add_no_fields() {
        let file = log_of(&[
            r#"{"level":"INFO","fields":{"a":1},"target":"t"}"#.to_owned(),
            r#"{"level":"INFO","fields":{"b":2},"target":"t"} trailing"#.to_owned(),
            r#"{"level":"INFO","fields":{"a":1}"#.to_owned(),
        ]);
        let summary = scanned(file.path(), Tally::default()).to_proto(0, true);
        assert_eq!(summary.lines, 3);
        assert_eq!(fields_of(&summary), [("a", 1)]);
        let targets: Vec<(&str, u64)> = summary
            .targets
            .iter()
            .map(|target| (target.target.as_str(), target.lines))
            .collect();
        assert_eq!(targets, [("t", 1)]);
        let levels: Vec<(LogLevel, u64)> = summary
            .levels
            .iter()
            .map(|level| (level.level.as_known().unwrap(), level.lines))
            .collect();
        assert_eq!(levels, [(LogLevel::LOG_LEVEL_INFO, 1)]);
    }

    #[test]
    fn a_repeated_key_counts_its_line_once() {
        let line = r#"{"level":"INFO","fields":{"tag":"a","tag":"b","path":"x"},"target":"t"}"#;
        let file = log_of(&[line.to_owned(), line.to_owned()]);
        let summary = scanned(file.path(), Tally::default()).to_proto(0, true);
        assert_eq!(fields_of(&summary), [("path", 2), ("tag", 2)]);
    }

    #[test]
    fn a_dotted_key_is_one_field_name() {
        let file = log_of(&[
            r#"{"level":"INFO","fields":{"log.target":"x","a.b":"y"},"target":"t"}"#.to_owned(),
        ]);
        let summary = scanned(file.path(), Tally::default()).to_proto(0, true);
        assert_eq!(fields_of(&summary), [("a.b", 1), ("log.target", 1)]);
    }

    #[test]
    fn an_escaped_key_is_decoded() {
        let file = log_of(&[
            r#"{"level":"INFO","fields":{"a\u002eb":1,"line\nbreak":2},"target":"t"}"#.to_owned(),
        ]);
        let summary = scanned(file.path(), Tally::default()).to_proto(0, true);
        assert_eq!(fields_of(&summary), [("a.b", 1), ("line\nbreak", 1)]);
    }

    #[test]
    fn a_resumed_summary_adds_field_counts_and_equals_a_fresh_scan() {
        let mut file =
            log_of(&[r#"{"level":"INFO","fields":{"a":1,"b":2},"target":"t"}"#.to_owned()]);
        let first = scanned(file.path(), Tally::default());
        assert_eq!(fields_of(&first.to_proto(0, false)), [("a", 1), ("b", 1)]);
        writeln!(
            file,
            r#"{{"level":"INFO","fields":{{"a":1,"c":3}},"target":"t"}}"#
        )
        .unwrap();
        let resumed = scanned(file.path(), first);
        assert_eq!(
            fields_of(&resumed.to_proto(0, true)),
            [("a", 2), ("b", 1), ("c", 1)]
        );
        assert_eq!(resumed, scanned(file.path(), Tally::default()));
    }

    #[test]
    fn a_plain_text_line_adds_no_fields() {
        let file = log_of(&["plain launcher output".to_owned()]);
        let summary = scanned(file.path(), Tally::default()).to_proto(0, true);
        assert_eq!(summary.lines, 1);
        assert!(summary.fields.is_empty());
    }

    #[test]
    fn the_json_helpers_decoy_target_field_is_a_log_field() {
        let file = log_of(&[json("INFO", "a::b", "t1"), json("INFO", "c", "t2")]);
        let summary = scanned(file.path(), Tally::default()).to_proto(0, true);
        assert_eq!(fields_of(&summary), [("target", 2)]);
        let targets: Vec<(&str, u64)> = summary
            .targets
            .iter()
            .map(|target| (target.target.as_str(), target.lines))
            .collect();
        assert_eq!(targets, [("a::b", 1), ("c", 1)]);
    }

    #[test]
    fn an_unchanged_file_is_served_from_the_cache() {
        let file = log_of(&[json("INFO", "a", "t")]);
        let cache = SummaryCache::default();
        let stamp = Stamp::of(&file.as_file().metadata().unwrap());
        let tally = scanned(file.path(), Tally::default());
        cache.store(file.path(), stamp, tally.clone());
        match cache.plan(file.path(), stamp, false) {
            Plan::Cached(cached) => assert_eq!(cached, tally),
            Plan::Scan(_) => panic!("an unchanged file must not be scanned again"),
        }
    }

    #[test]
    fn a_grown_current_run_resumes_but_a_grown_older_log_starts_over() {
        let file = log_of(&[json("INFO", "a", "t")]);
        let cache = SummaryCache::default();
        let before = Stamp::of(&file.as_file().metadata().unwrap());
        let tally = scanned(file.path(), Tally::default());
        cache.store(file.path(), before, tally.clone());
        let grown = Stamp {
            size: before.size + 10,
            ..before
        };
        match cache.plan(file.path(), grown, true) {
            Plan::Scan(resume) => assert_eq!(resume, tally),
            Plan::Cached(_) => panic!("a changed file is not cached"),
        }
        match cache.plan(file.path(), grown, false) {
            Plan::Scan(fresh) => assert_eq!(fresh, Tally::default()),
            Plan::Cached(_) => panic!("a changed file is not cached"),
        }
        let shrunk = Stamp {
            size: before.size - 1,
            ..before
        };
        match cache.plan(file.path(), shrunk, true) {
            Plan::Scan(fresh) => assert_eq!(fresh, Tally::default()),
            Plan::Cached(_) => panic!("a changed file is not cached"),
        }
    }
}
