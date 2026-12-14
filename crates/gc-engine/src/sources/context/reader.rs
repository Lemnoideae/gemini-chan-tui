//! Pull-based host context reader; database access is an injected boundary.
use super::{
    counts::{CustomizationCounts, customization_counts},
    files::read_selected_model,
    model::choose_model,
    selection::ContextTarget,
    summary::{SummaryOptions, summarize},
    transcript::{ParsedStep, merge_steps_owned, read_rows},
};
use crate::sources::runtime::ConversationSelection;
use serde_json::Value;
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, BufReader, Read as _, Seek as _, SeekFrom},
    os::unix::fs::MetadataExt as _,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Model and context-window metadata read from a host conversation database.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DatabaseInfo {
    /// Resolved model slug, if available.
    pub model: Option<String>,
    /// Context limit, if available.
    pub limit: Option<u64>,
}
/// Host database reader. Failed reads are retried on the next uncached poll.
pub trait DatabaseReader {
    /// Read model and limit metadata from an existing nonempty database.
    ///
    /// # Errors
    /// Returns an error if database access failed; the context reader retries on the next poll.
    fn read(&mut self, path: &Path) -> io::Result<DatabaseInfo>;
}
/// Database reader that fails closed until a host-specific backend is supplied.
pub struct NoDatabase;
impl DatabaseReader for NoDatabase {
    fn read(&mut self, _path: &Path) -> io::Result<DatabaseInfo> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "database reader unavailable",
        ))
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
struct Fingerprint {
    mtime: u64,
    size: u64,
}
fn modified(metadata: &std::fs::Metadata) -> Option<f64> {
    Some(crate::sources::file_time::node_mtime_ms(
        metadata.modified().ok()?,
    ))
}
fn file_info(path: &Path, require_file: bool) -> Option<(Fingerprint, f64)> {
    let meta = std::fs::metadata(path).ok()?;
    if require_file && !meta.is_file() {
        return None;
    }
    let at = modified(&meta)?;
    Some((
        Fingerprint {
            mtime: at.to_bits(),
            size: meta.len(),
        },
        at,
    ))
}
fn files(target: &ContextTarget) -> [Option<PathBuf>; 5] {
    let ConversationSelection::Id(id) = &target.conversation else {
        return [None, None, None, None, None];
    };
    if !crate::sources::runtime::is_conversation_id(id) {
        return [None, None, None, None, None];
    }
    let logs = target
        .brain
        .as_ref()
        .map(|brain| brain.join(id).join(".system_generated/logs"));
    let app = target.app_data_dir.as_ref();
    let db = app.map(|p| p.join("conversations").join(format!("{id}.db")));
    let wal = db.as_ref().map(|p| {
        let mut name = p.as_os_str().to_owned();
        name.push("-wal");
        PathBuf::from(name)
    });
    [
        logs.as_ref().map(|logs| logs.join("transcript_full.jsonl")),
        logs.as_ref().map(|logs| logs.join("transcript.jsonl")),
        db,
        wal,
        app.map(|p| p.join("antigravity_state.pbtxt")),
    ]
}
#[derive(Clone, PartialEq)]
struct SummaryKey {
    fps: [Option<Fingerprint>; 5],
    metadata: DatabaseInfo,
    selected: String,
    counts: CustomizationCounts,
}
struct SummaryEntry {
    target: ContextTarget,
    key: SummaryKey,
    value: Value,
}
struct LastRead {
    target: ContextTarget,
    activity: Option<Value>,
    at: f64,
    value: Value,
}
struct CountEntry {
    path: PathBuf,
    at: f64,
    counts: CustomizationCounts,
}
// Account decoded JSON allocations conservatively; oversized transcripts are still
// fully processed but never retained in the cache.
const STEP_CACHE_BUDGET: usize = 1024 * 1024;
struct StepEntry {
    path: PathBuf,
    fingerprint: Fingerprint,
    stored: Stored,
    bytes: usize,
}
enum Stored {
    /// Uncompacted rows, kept to exercise the cache budget on its own.
    #[cfg(test)]
    Values(Arc<Vec<Value>>),
    Parsed(Arc<Parsed>),
}
/// Bytes compared to recognise an appended file.
const CHECK_BYTES: u64 = 64;
/// The compacted rows of one transcript and where an append would continue.
#[derive(Clone, Default)]
struct Parsed {
    steps: Vec<ParsedStep>,
    /// Rows from newline-terminated lines; a last unterminated row is read again.
    complete: usize,
    /// End of the last newline-terminated line.
    offset: u64,
    /// File length that was read.
    length: u64,
    /// Device and inode.
    identity: (u64, u64),
    /// The first bytes of the file and the bytes just before `offset`.
    head: Vec<u8>,
    tail: Vec<u8>,
}
impl Parsed {
    /// `CHECK_BYTES` ending at `end`, or fewer at the start of the file.
    fn sample(file: &mut File, end: u64) -> io::Result<Vec<u8>> {
        let start = end.saturating_sub(CHECK_BYTES);
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = Vec::new();
        file.take(end - start).read_to_end(&mut bytes)?;
        Ok(bytes)
    }
    /// Whether the open file is this one with data appended.
    fn is_prefix_of(&self, file: &mut File) -> io::Result<bool> {
        let meta = file.metadata()?;
        Ok((meta.dev(), meta.ino()) == self.identity
            && meta.len() > self.length
            && Self::sample(file, self.offset.min(CHECK_BYTES))? == self.head
            && Self::sample(file, self.offset)? == self.tail)
    }
    /// Read `path`, continuing from `previous` when it was only appended to.
    fn load(path: &Path, previous: Option<Arc<Self>>) -> io::Result<Self> {
        let mut file = File::open(path)?;
        let mut parsed = match previous {
            Some(previous) if previous.is_prefix_of(&mut file)? => Arc::unwrap_or_clone(previous),
            _ => Self::default(),
        };
        let meta = file.metadata()?;
        parsed.identity = (meta.dev(), meta.ino());
        parsed.steps.truncate(parsed.complete);
        let start = parsed.offset;
        file.seek(SeekFrom::Start(start))?;
        let mut reader = BufReader::new(&mut file);
        let (bytes, complete) = read_rows(&mut reader, &mut parsed.steps)?;
        parsed.length = reader.stream_position()?;
        parsed.complete = complete;
        parsed.offset = start + bytes;
        parsed.head = Self::sample(&mut file, parsed.offset.min(CHECK_BYTES))?;
        parsed.tail = Self::sample(&mut file, parsed.offset)?;
        parsed.steps.shrink_to_fit();
        Ok(parsed)
    }
    fn heap_bytes(&self) -> usize {
        let mut shared = std::collections::HashSet::new();
        let rows = self.steps.iter().fold(0usize, |sum, step| {
            step.interned(&mut shared);
            sum.saturating_add(step.heap_bytes(value_heap_bytes))
        });
        let strings: usize = shared.iter().map(|text: &&str| text.len() + 32).sum();
        std::mem::size_of::<Self>()
            + self.steps.capacity() * std::mem::size_of::<ParsedStep>()
            + self.head.capacity()
            + self.tail.capacity()
            + rows
            + strings
    }
}
fn value_heap_bytes(value: &Value) -> usize {
    match value {
        Value::String(text) => text.capacity().saturating_add(32),
        Value::Array(values) => values.iter().fold(
            values
                .capacity()
                .saturating_mul(std::mem::size_of::<Value>())
                .saturating_add(32),
            |sum, item| sum.saturating_add(value_heap_bytes(item)),
        ),
        // serde_json uses an insertion-ordered map here. Count generously for
        // spare buckets, entry storage and allocation overhead as well as keys.
        Value::Object(map) => map.iter().fold(512usize, |sum, (key, value)| {
            sum.saturating_add(256)
                .saturating_add(key.capacity().saturating_add(32))
                .saturating_add(value_heap_bytes(value))
        }),
        _ => 0,
    }
}
fn entry_overhead(path: &Path) -> usize {
    std::mem::size_of::<StepEntry>()
        .saturating_add(path.as_os_str().len().saturating_add(32))
        .saturating_add(2 * std::mem::size_of::<usize>() + 64)
}
#[cfg(test)]
fn step_entry_bytes(path: &Path, steps: &[Value], capacity: usize) -> usize {
    let base = entry_overhead(path)
        .saturating_add(std::mem::size_of::<Vec<Value>>())
        .saturating_add(capacity.saturating_mul(std::mem::size_of::<Value>()));
    steps.iter().fold(base, |sum, value| {
        sum.saturating_add(value_heap_bytes(value))
    })
}
struct ModelEntry {
    target: ContextTarget,
    fps: [Option<Fingerprint>; 3],
    database: DatabaseInfo,
    selected: String,
}
/// Pull-based context reader with bounded summary/count caches.
///
/// The `etag` field is deliberately omitted: P3-D8 excludes it because the TUI
/// maps the fallback summary to a new object without that field.
pub struct ContextReader<D> {
    home: PathBuf,
    poll_ms: f64,
    database: D,
    last: Option<LastRead>,
    summaries: VecDeque<SummaryEntry>,
    counts: VecDeque<CountEntry>,
    models: VecDeque<ModelEntry>,
    steps: VecDeque<StepEntry>,
}
impl<D: DatabaseReader> ContextReader<D> {
    /// Construct a reader with host home, poll interval and injected database backend.
    #[must_use]
    pub fn new(home: PathBuf, poll_ms: f64, database: D) -> Self {
        Self {
            home,
            poll_ms,
            database,
            last: None,
            summaries: VecDeque::new(),
            counts: VecDeque::new(),
            models: VecDeque::new(),
            steps: VecDeque::new(),
        }
    }
    fn counts(&mut self, app: &Path, now: f64) -> CustomizationCounts {
        if let Some(entry) = self
            .counts
            .iter()
            .find(|e| e.path == app && now >= e.at && now - e.at < 10_000.0)
        {
            return entry.counts;
        }
        let counts = customization_counts(app, &self.home);
        self.counts.retain(|e| e.path != app);
        self.counts.push_back(CountEntry {
            path: app.to_path_buf(),
            at: now,
            counts,
        });
        if self.counts.len() > 12 {
            self.counts.pop_front();
        }
        counts
    }
    fn metadata(
        &mut self,
        target: &ContextTarget,
        paths: &[Option<PathBuf>; 5],
        fps: &[Option<Fingerprint>; 5],
    ) -> (DatabaseInfo, String) {
        let key = [fps[2].clone(), fps[3].clone(), fps[4].clone()];
        if let Some(entry) = self
            .models
            .iter()
            .find(|e| e.target == *target && e.fps == key)
        {
            return (entry.database.clone(), entry.selected.clone());
        }
        let mut retry = false;
        let database = match (&paths[2], &fps[2]) {
            (Some(path), Some(fp)) if fp.size > 0 => {
                self.database.read(path).unwrap_or_else(|error| {
                    // An absent backend stays absent; only real failures are retried.
                    retry = error.kind() != io::ErrorKind::Unsupported;
                    DatabaseInfo::default()
                })
            }
            _ => DatabaseInfo::default(),
        };
        let selected = if paths[4].is_none()
            || database
                .model
                .as_deref()
                .is_some_and(|model| !model.is_empty())
        {
            String::new()
        } else if let Some(app) = target.app_data_dir.as_ref() {
            read_selected_model(app)
                .unwrap_or_else(|_| {
                    retry = true;
                    None
                })
                .unwrap_or_default()
        } else {
            String::new()
        };
        if !retry {
            self.models.retain(|entry| entry.target != *target);
            self.models.push_back(ModelEntry {
                target: target.clone(),
                fps: key,
                database: database.clone(),
                selected: selected.clone(),
            });
            if self.models.len() > 12 {
                self.models.pop_front();
            }
        }
        (database, selected)
    }
    #[cfg(test)]
    fn read_steps(
        &mut self,
        path: Option<&Path>,
        fingerprint: Option<&Fingerprint>,
    ) -> io::Result<Arc<Vec<Value>>> {
        let (Some(path), Some(fingerprint)) = (path, fingerprint) else {
            return Ok(Arc::new(Vec::new()));
        };
        if let Some(entry) = self
            .steps
            .iter()
            .find(|entry| entry.path == path && &entry.fingerprint == fingerprint)
            && let Stored::Values(steps) = &entry.stored
        {
            return Ok(Arc::clone(steps));
        }
        let bytes = std::fs::read(path)?;
        let steps = Arc::new(super::transcript::parse_steps(&String::from_utf8_lossy(
            &bytes,
        )));
        let cost = step_entry_bytes(path, &steps, steps.capacity());
        self.store(path, fingerprint, Stored::Values(Arc::clone(&steps)), cost);
        Ok(steps)
    }
    fn read_compact_steps(
        &mut self,
        path: Option<&Path>,
        fingerprint: Option<&Fingerprint>,
    ) -> io::Result<Arc<Parsed>> {
        let (Some(path), Some(fingerprint)) = (path, fingerprint) else {
            return Ok(Arc::default());
        };
        let index = self.steps.iter().position(|entry| entry.path == path);
        let mut previous = None;
        if let Some(index) = index {
            if let Stored::Parsed(parsed) = &self.steps[index].stored
                && &self.steps[index].fingerprint == fingerprint
            {
                return Ok(Arc::clone(parsed));
            }
            // Taken out, so that appending extends the rows in place.
            if let Some(entry) = self.steps.remove(index)
                && let Stored::Parsed(parsed) = entry.stored
            {
                previous = Some(parsed);
            }
        }
        let parsed = Arc::new(Parsed::load(path, previous)?);
        let cost = entry_overhead(path).saturating_add(parsed.heap_bytes());
        self.store(path, fingerprint, Stored::Parsed(Arc::clone(&parsed)), cost);
        Ok(parsed)
    }
    /// Retain a transcript if it fits, evicting the oldest ones first.
    fn store(&mut self, path: &Path, fingerprint: &Fingerprint, stored: Stored, cost: usize) {
        self.steps.retain(|entry| entry.path != path);
        if cost <= STEP_CACHE_BUDGET {
            let mut retained: usize = self.steps.iter().map(|entry| entry.bytes).sum();
            while retained > STEP_CACHE_BUDGET - cost || self.steps.len() >= 12 {
                if let Some(entry) = self.steps.pop_front() {
                    retained -= entry.bytes;
                } else {
                    break;
                }
            }
            self.steps.push_back(StepEntry {
                path: path.to_path_buf(),
                fingerprint: fingerprint.clone(),
                stored,
                bytes: cost,
            });
        }
    }
    fn remember_last(
        &mut self,
        target: &ContextTarget,
        activity: Option<&Value>,
        now: f64,
        value: &Value,
    ) {
        self.last = Some(LastRead {
            target: target.clone(),
            activity: activity.cloned(),
            at: now,
            value: value.clone(),
        });
    }
    /// Read a target, reusing results during the polling window when activity is unchanged.
    ///
    /// Activity is the producer's primitive event ID or timestamp. `force` bypasses polling.
    #[must_use]
    pub fn read(
        &mut self,
        target: &ContextTarget,
        activity: Option<&Value>,
        now: f64,
        force: bool,
    ) -> Value {
        if !force
            && let Some(last) = &self.last
            && &last.target == target
            && last.activity.as_ref() == activity
            && now >= last.at
            && now - last.at < self.poll_ms
        {
            return last.value.clone();
        }
        let paths = files(target);
        let infos = std::array::from_fn::<_, 5, _>(|index| {
            paths[index]
                .as_ref()
                .and_then(|path| file_info(path, index < 2))
        });
        let fps = infos
            .each_ref()
            .map(|info| info.as_ref().map(|(fp, _)| fp.clone()));
        let (db, selected) = self.metadata(target, &paths, &fps);
        let counts = if paths[4].is_some() {
            target
                .app_data_dir
                .as_ref()
                .map_or_else(CustomizationCounts::default, |path| self.counts(path, now))
        } else {
            CustomizationCounts::default()
        };
        let key = SummaryKey {
            fps,
            metadata: db.clone(),
            selected: selected.clone(),
            counts,
        };
        if let Some(entry) = self
            .summaries
            .iter()
            .find(|entry| entry.target == *target && entry.key == key)
        {
            let value = entry.value.clone();
            self.remember_last(target, activity, now, &value);
            return value;
        }
        let transcript = self
            .read_compact_steps(paths[0].as_deref(), key.fps[0].as_ref())
            .and_then(|full| {
                self.read_compact_steps(paths[1].as_deref(), key.fps[1].as_ref())
                    .map(|compact| (full, compact))
            });
        let Ok((full, compact)) = transcript else {
            return self
                .summaries
                .iter()
                .find(|entry| entry.target == *target)
                .map_or_else(|| empty_unknown(target), |entry| entry.value.clone());
        };
        let older = matches!((&infos[0], &infos[1]), (Some((_, full)), Some((_, compact))) if compact < full);
        let rows = |parsed: &Parsed| parsed.steps.iter().map(ParsedStep::to_value).collect();
        let transcript = merge_steps_owned(rows(&full), rows(&compact), older);
        let model = choose_model(db.model.as_deref().unwrap_or(""), &selected, &transcript);
        let id = match &target.conversation {
            ConversationSelection::Id(id) => Some(id.as_str()),
            _ => None,
        };
        let known = !matches!(target.conversation, ConversationSelection::Unspecified);
        let updated_at = infos
            .iter()
            .filter_map(|info| info.as_ref().map(|(_, time)| *time))
            .fold(0.0, f64::max);
        let options = SummaryOptions {
            id,
            known,
            updated_at,
            model: &model,
            database_limit: db.limit,
            skills_count: counts.skills_count as u64,
            mcp_count: counts.mcp_count as u64,
        };
        let value = summarize(&transcript, &options);
        self.summaries.retain(|entry| entry.target != *target);
        self.summaries.push_back(SummaryEntry {
            target: target.clone(),
            key,
            value: value.clone(),
        });
        if self.summaries.len() > 12 {
            self.summaries.pop_front();
        }
        self.remember_last(target, activity, now, &value);
        value
    }
}
fn empty_unknown(target: &ContextTarget) -> Value {
    let id = match &target.conversation {
        ConversationSelection::Id(id) => Some(id.as_str()),
        _ => None,
    };
    summarize(
        &[],
        &SummaryOptions {
            id,
            known: false,
            updated_at: 0.0,
            model: "",
            database_limit: None,
            skills_count: 0,
            mcp_count: 0,
        },
    )
}
#[cfg(test)]
mod tests {
    use super::{ContextReader, Fingerprint, NoDatabase, STEP_CACHE_BUDGET};
    use std::sync::Arc;

    #[test]
    fn transcript_cache_should_bound_retention_without_truncating_oversized_input() {
        let dir = std::env::temp_dir().join(format!("gc-context-budget-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut reader = ContextReader::new(dir.clone(), 0.0, NoDatabase);
        let fp = Fingerprint { mtime: 1, size: 1 };
        for index in 0..20 {
            let path = dir.join(format!("{index}.jsonl"));
            let text = format!(
                "{{\"type\":\"USER_INPUT\",\"content\":\"{}\"}}\n",
                "x".repeat(100_000)
            );
            std::fs::write(&path, text).unwrap();
            let parsed = reader.read_steps(Some(&path), Some(&fp)).unwrap();
            assert_eq!(parsed[0]["content"].as_str().unwrap().len(), 100_000);
            let hit = reader.read_steps(Some(&path), Some(&fp)).unwrap();
            assert!(Arc::ptr_eq(&parsed, &hit), "cache hit must not deep-copy");
            assert!(
                reader.steps.iter().map(|entry| entry.bytes).sum::<usize>() <= STEP_CACHE_BUDGET
            );
        }
        assert!(!reader.steps.is_empty());
        assert!(
            reader
                .steps
                .iter()
                .all(|entry| entry.path != dir.join("0.jsonl"))
        );
        let cached = dir.join("19.jsonl");
        std::fs::write(&cached, "{\"type\":\"USER_INPUT\",\"content\":\"new\"}\n").unwrap();
        let updated = Fingerprint { mtime: 2, size: 1 };
        assert_eq!(
            reader.read_steps(Some(&cached), Some(&updated)).unwrap()[0]["content"],
            "new"
        );
        let path = dir.join("oversized.jsonl");
        let text = format!(
            "{{\"type\":\"USER_INPUT\",\"content\":\"{}\"}}\n",
            "x".repeat(STEP_CACHE_BUDGET * 2)
        );
        std::fs::write(&path, text).unwrap();
        let parsed = reader.read_steps(Some(&path), Some(&fp)).unwrap();
        assert_eq!(
            parsed[0]["content"].as_str().unwrap().len(),
            STEP_CACHE_BUDGET * 2
        );
        assert!(reader.steps.iter().all(|entry| entry.path != path));
        let changed = Fingerprint { mtime: 2, size: 1 };
        std::fs::write(&path, "{\"type\":\"USER_INPUT\",\"content\":\"changed\"}\n").unwrap();
        let parsed = reader.read_steps(Some(&path), Some(&changed)).unwrap();
        assert_eq!(parsed[0]["content"], "changed");
        assert!(reader.steps.iter().map(|entry| entry.bytes).sum::<usize>() <= STEP_CACHE_BUDGET);
        std::fs::remove_dir_all(dir).unwrap();
    }

    struct CountingUnsupported(std::rc::Rc<std::cell::Cell<usize>>);
    impl super::DatabaseReader for CountingUnsupported {
        fn read(&mut self, path: &std::path::Path) -> std::io::Result<super::DatabaseInfo> {
            self.0.set(self.0.get() + 1);
            NoDatabase.read(path)
        }
    }

    fn compaction_fixture() -> (String, String) {
        use serde_json::json;
        let big = "compaction {\"k\": [1, 2]} 한글 ".repeat(20_000);
        let row = |value: serde_json::Value| format!("{value}\n");
        let mut full = String::new();
        for index in 0..4 {
            let base = index * 5;
            full += &row(json!({"type":"USER_INPUT","step_index":base,"content":big,
                "media":[{"data":"x".repeat(1000)}, 2],"unread":big,
                "created_at":"2026-01-01T00:00:00Z"}));
            full += &row(
                json!({"type":"PLANNER_RESPONSE","step_index":base + 1,"content":big,
                "thinking":big,"model":"MODEL_PLACEHOLDER_M16","input_tokens":40_000 + base * 100,
                "cache_read_tokens":1000,"output_tokens":900,"context_limit":200_000,
                "tool_calls":[{"name":"view_file","args":{"path":"/a"}},{"name":"grep"}]}),
            );
            full += &row(json!({"type":"TOOL_RESULT","step_index":base + 2,"content":big}));
            full += &row(
                json!({"type":"CHECKPOINT","step_index":base + 3,"content":big,
                "source":"SYSTEM"}),
            );
            full += &row(json!({"type":"SYSTEM_MESSAGE","content":"no step index {}",
                "extra":base}));
        }
        full += "not json\r\n";
        full += &row(
            json!({"type":"PLANNER_RESPONSE","step_index":20,"content":7,
            "media":"none","input_tokens":9000,"output_tokens":10,"thinking":"t"}),
        );
        // The compact file anchors on the last full row and appends one newer row.
        let compact = row(
            json!({"type":"PLANNER_RESPONSE","step_index":20,"content":"short",
            "input_tokens":9100,"output_tokens":11}),
        ) + &row(
            json!({"type":"TOOL_RESULT","step_index":21,"tool_name":"grep",
                "content":"tail [output]"}),
        );
        (full, compact)
    }

    #[test]
    fn compacted_read_should_match_uncompacted_summary_and_stay_cached() {
        use crate::sources::context::{
            model::choose_model,
            selection::ContextTarget,
            summary::{SummaryOptions, summarize},
            transcript::{merge_steps, parse_steps},
        };
        use crate::sources::runtime::ConversationSelection;

        let dir = std::env::temp_dir().join(format!("gc-context-compact-{}", std::process::id()));
        let id = "11111111-2222-3333-4444-555555555555";
        let logs = dir.join("brain").join(id).join(".system_generated/logs");
        let app = dir.join("app");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::create_dir_all(app.join("conversations")).unwrap();
        std::fs::write(app.join("conversations").join(format!("{id}.db")), "db").unwrap();
        std::fs::write(
            app.join("antigravity_state.pbtxt"),
            "last_selected_agent_model: MODEL_PLACEHOLDER_M16\n",
        )
        .unwrap();
        let (full, compact) = compaction_fixture();
        assert!(full.len() > 2 * 1024 * 1024);
        std::fs::write(logs.join("transcript.jsonl"), &compact).unwrap();
        std::fs::write(logs.join("transcript_full.jsonl"), &full).unwrap();
        // The full file is written last, so the compact one is not newer.
        let older = std::fs::metadata(logs.join("transcript.jsonl"))
            .unwrap()
            .modified()
            .unwrap()
            < std::fs::metadata(logs.join("transcript_full.jsonl"))
                .unwrap()
                .modified()
                .unwrap();
        let target = ContextTarget {
            conversation: ConversationSelection::Id(id.into()),
            brain: Some(dir.join("brain")),
            app_data_dir: Some(app),
        };

        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let mut reader = ContextReader::new(dir.clone(), 0.0, CountingUnsupported(calls.clone()));
        let value = reader.read(&target, None, 1.0, true);

        let merged = merge_steps(&parse_steps(&full), &parse_steps(&compact), older);
        let selected = reader.models.back().unwrap().selected.clone();
        assert!(!selected.is_empty(), "NoDatabase result must be cached");
        let model = choose_model("", &selected, &merged);
        let options = SummaryOptions {
            id: Some(id),
            known: true,
            updated_at: value["updatedAt"].as_f64().unwrap(),
            model: &model,
            database_limit: None,
            skills_count: value["skillsCount"].as_u64().unwrap(),
            mcp_count: value["mcpCount"].as_u64().unwrap(),
        };
        assert_eq!(
            serde_json::to_string(&value).unwrap(),
            serde_json::to_string(&summarize(&merged, &options)).unwrap()
        );

        let path = logs.join("transcript_full.jsonl");
        let fingerprint = super::file_info(&path, true).unwrap().0;
        let entry = reader
            .steps
            .iter()
            .find(|entry| entry.path == path)
            .unwrap();
        assert!(entry.bytes <= STEP_CACHE_BUDGET);
        let super::Stored::Parsed(cached) = &entry.stored else {
            panic!("compacted rows expected");
        };
        let cached = Arc::clone(cached);
        let again = reader
            .read_compact_steps(Some(&path), Some(&fingerprint))
            .unwrap();
        assert!(
            Arc::ptr_eq(&cached, &again),
            "compacted entry must be a hit"
        );

        reader.summaries.clear();
        let _ = reader.read(&target, None, 2.0, true);
        assert_eq!(calls.get(), 1, "unsupported database must not be retried");
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn step_row(index: u64, text: &str) -> String {
        format!(
            "{}\n",
            serde_json::json!({"type":"PLANNER_RESPONSE","step_index":index,"content":text,
                "input_tokens":1000 + index,"output_tokens":100,
                "tool_calls":[{"name":"grep","args":{"q":text}}]})
        )
    }

    #[test]
    fn appended_transcript_should_be_read_from_its_previous_end() {
        use std::io::Write as _;
        let dir = std::env::temp_dir().join(format!("gc-context-append-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("transcript.jsonl");
        let mut reader = ContextReader::new(dir.clone(), 0.0, NoDatabase);
        let mut version = 0;
        let mut read = |reader: &mut ContextReader<NoDatabase>| {
            version += 1;
            let fp = Fingerprint {
                mtime: version,
                size: 0,
            };
            reader.read_compact_steps(Some(&path), Some(&fp)).unwrap()
        };
        let values = |parsed: &super::Parsed| {
            parsed
                .steps
                .iter()
                .map(super::ParsedStep::to_value)
                .collect::<Vec<_>>()
        };
        let fresh = || {
            let mut other = ContextReader::new(dir.clone(), 0.0, NoDatabase);
            let fp = Fingerprint { mtime: 0, size: 0 };
            values(&other.read_compact_steps(Some(&path), Some(&fp)).unwrap())
        };
        let append = |text: &str| {
            let mut file = std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .unwrap();
            file.write_all(text.as_bytes()).unwrap();
        };

        let initial: String = (0..20).map(|i| step_row(i, &"a".repeat(200))).collect();
        // The last line is still being written.
        let partial = step_row(20, "partial");
        std::fs::write(&path, format!("{initial}{}", &partial[..30])).unwrap();
        assert_eq!(read(&mut reader).steps.len(), 20);
        append(&partial[30..]);
        append(&step_row(21, "next"));
        let grown = read(&mut reader);
        assert_eq!(grown.steps.len(), 22);
        assert_eq!(values(&grown), fresh());

        // A change in the middle of the prefix goes unnoticed: it was not read again.
        let before = values(&grown);
        let mut bytes = std::fs::read(&path).unwrap();
        let key = b"\"input_tokens\":1010";
        let at = bytes.windows(key.len()).position(|w| w == key).unwrap();
        bytes[at + key.len() - 4..at + key.len()].copy_from_slice(b"9999");
        std::fs::write(&path, bytes).unwrap();
        append(&step_row(22, "more"));
        let appended = read(&mut reader);
        assert_eq!(values(&appended)[..22], before[..]);
        assert_ne!(values(&appended), fresh());

        // Truncation and replacement parse the whole file again.
        std::fs::write(&path, step_row(0, "short")).unwrap();
        assert_eq!(values(&read(&mut reader)), fresh());
        std::fs::write(&path, initial.replace('a', "b")).unwrap();
        assert_eq!(values(&read(&mut reader)), fresh());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn large_transcripts_with_many_tool_calls_should_stay_cached() {
        let dir = std::env::temp_dir().join(format!("gc-context-many-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("transcript.jsonl");
        let text = "x".repeat(4000);
        let rows: String = (0..1500).map(|i| step_row(i, &text)).collect();
        assert!(rows.len() > 8 * 1024 * 1024);
        std::fs::write(&path, rows).unwrap();
        let mut reader = ContextReader::new(dir.clone(), 0.0, NoDatabase);
        let fp = Fingerprint { mtime: 1, size: 1 };
        let first = reader.read_compact_steps(Some(&path), Some(&fp)).unwrap();
        let again = reader.read_compact_steps(Some(&path), Some(&fp)).unwrap();
        assert!(Arc::ptr_eq(&first, &again));
        // Two such files, full and compact, must fit together.
        assert!(
            reader.steps[0].bytes < STEP_CACHE_BUDGET / 2,
            "{}",
            reader.steps[0].bytes
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
