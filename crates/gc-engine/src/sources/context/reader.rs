//! Pull-based host context reader; database access is an injected boundary.
use super::{
    counts::{CustomizationCounts, customization_counts},
    files::read_selected_model,
    model::choose_model,
    selection::ContextTarget,
    summary::{SummaryOptions, summarize},
    transcript::{merge_steps, parse_steps},
};
use crate::sources::runtime::ConversationSelection;
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::VecDeque,
    io,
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
    steps: Arc<Vec<Value>>,
    bytes: usize,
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
fn step_entry_bytes(path: &Path, steps: &[Value], capacity: usize) -> usize {
    let base = std::mem::size_of::<StepEntry>()
        .saturating_add(path.as_os_str().len().saturating_add(32))
        .saturating_add(std::mem::size_of::<Vec<Value>>())
        .saturating_add(2 * std::mem::size_of::<usize>() + 64)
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
                self.database.read(path).unwrap_or_else(|_| {
                    retry = true;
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
        {
            return Ok(Arc::clone(&entry.steps));
        }
        let bytes = std::fs::read(path)?;
        let steps = Arc::new(parse_steps(&String::from_utf8_lossy(&bytes)));
        let cost = step_entry_bytes(path, &steps, steps.capacity());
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
                steps: Arc::clone(&steps),
                bytes: cost,
            });
        }
        Ok(steps)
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
            .read_steps(paths[0].as_deref(), key.fps[0].as_ref())
            .and_then(|full| {
                self.read_steps(paths[1].as_deref(), key.fps[1].as_ref())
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
        let transcript = if full.is_empty() {
            Cow::Borrowed(compact.as_slice())
        } else if compact.is_empty() {
            Cow::Borrowed(full.as_slice())
        } else {
            Cow::Owned(merge_steps(&full, &compact, older))
        };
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
}
