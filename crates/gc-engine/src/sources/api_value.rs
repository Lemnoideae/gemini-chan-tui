//! API-equivalent cost and cache savings estimated from local transcripts (`scripts/api-value.mjs`).

use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde_json::{Value, json};

use super::{
    context::{model::model_slug, transcript::merge_steps_owned},
    context_dirs::find_app_data_dirs,
    file_time::node_mtime_ms,
};
use crate::upstream::date_parse::parse_iso_date;

/// USD per million tokens of one model.
#[derive(Clone, Copy, Debug)]
struct Rate {
    input: f64,
    read: f64,
    write: f64,
    output: f64,
}

const fn rate(input: f64, read: f64, write: f64, output: f64) -> Rate {
    Rate {
        input,
        read,
        write,
        output,
    }
}

// Standard interactive text API rates in USD per million tokens, checked 2026-12-17.
// https://ai.google.dev/gemini-api/docs/pricing
// https://platform.claude.com/docs/en/about-claude/pricing
// Cache writes use the default 5-minute Claude / standard Gemini rate.
const MODEL_RATES: [(&str, Rate); 12] = [
    ("gemini-4-carbon", rate(4.0, 0.2, 4.0, 20.0)),
    ("gemini-4-neon", rate(3.0, 0.15, 3.0, 15.0)),
    ("gemini-4-hydrogen", rate(1.5, 0.075, 1.5, 7.5)),
    ("gemini-3.1-flash-lite", rate(0.25, 0.025, 0.25, 1.5)),
    ("claude-opus-4", rate(15.0, 1.5, 18.75, 75.0)),
    ("claude-opus-4-6", rate(5.0, 0.5, 6.25, 25.0)),
    ("claude-sonnet-4", rate(3.0, 0.3, 3.75, 15.0)),
    ("claude-sonnet-4-5", rate(3.0, 0.3, 3.75, 15.0)),
    ("claude-sonnet-4-6", rate(3.0, 0.3, 3.75, 15.0)),
    ("claude-haiku-4-5", rate(1.0, 0.1, 1.25, 5.0)),
    ("claude-opus-5-5", rate(4.0, 0.2, 5.0, 20.0)),
    ("claude-sonnet-5-5", rate(2.0, 0.1, 2.5, 10.0)),
];

/// Thinking-tier suffixes that do not change the price.
const TIERS: [&str; 11] = [
    "tiered",
    "minimal",
    "low",
    "high",
    "extra-low",
    "extra-high",
    "xlow",
    "xhigh",
    "medium",
    "max",
    "none",
];

const FIVE_HOUR_MS: f64 = 5.0 * 3_600_000.0;
const WEEKLY_MS: f64 = 7.0 * 86_400_000.0;
/// Margin around the weekly window when skipping old transcripts.
pub const SCAN_GRACE_MS: f64 = 60_000.0;
/// Interval between directory scans.
pub const SCAN_MS: f64 = 15_000.0;
/// Interval between checks of the active conversation without new hook activity.
const ACTIVE_MS: f64 = 1200.0;
const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

/// Whether a model slug belongs to a pool family (`gemini` or `claude`).
#[must_use]
pub fn matches_pool_family(model: &str, family: &str) -> bool {
    match family {
        "gemini" => model.starts_with("gemini-"),
        "claude" => model.starts_with("claude-") || model.starts_with("gpt-"),
        _ => false,
    }
}

fn priced(slug: &str) -> Option<Rate> {
    // The longest tier suffix is the leftmost match of the upstream expression.
    let model = TIERS
        .iter()
        .flat_map(|tier| [format!("-tiered-{tier}"), format!("-{tier}")])
        .filter_map(|suffix| slug.strip_suffix(suffix.as_str()))
        .min_by_key(|rest| rest.len())
        .unwrap_or(slug);
    MODEL_RATES
        .iter()
        .find(|(name, _)| *name == model)
        .map(|(_, rate)| *rate)
}

/// A positive safe integer, else zero.
fn count(value: Option<&Value>) -> f64 {
    value
        .and_then(Value::as_f64)
        .filter(|n| *n > 0.0 && n.fract() == 0.0 && *n <= MAX_SAFE_INTEGER)
        .unwrap_or(0.0)
}

#[derive(Clone, Copy, Debug, Default)]
struct Tokens {
    input: f64,
    read: f64,
    write: f64,
    output: f64,
}

impl Tokens {
    fn of(step: &Value) -> Self {
        let write = step
            .get("cache_creation_input_tokens")
            .filter(|v| !v.is_null())
            .or_else(|| step.get("cache_write_tokens"));
        Self {
            input: count(step.get("input_tokens")),
            read: count(step.get("cache_read_tokens")),
            write: count(write),
            output: count(step.get("output_tokens")),
        }
    }
    fn is_empty(self) -> bool {
        self.input + self.read + self.write + self.output <= 0.0
    }
}

#[derive(Default)]
struct Totals {
    tokens: Tokens,
    priced: u64,
    unpriced: u64,
    cost: f64,
    read_cost: f64,
    savings: f64,
}

/// An integral JSON number where JavaScript would print one.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "guarded to nonnegative safe integers"
)]
fn integer(value: f64) -> Value {
    if value >= 0.0 && value.fract() == 0.0 && value <= MAX_SAFE_INTEGER {
        json!(value as u64)
    } else {
        json!(value)
    }
}

impl Totals {
    fn add(&mut self, slug: &str, tokens: Tokens) {
        self.tokens.input += tokens.input;
        self.tokens.read += tokens.read;
        self.tokens.write += tokens.write;
        self.tokens.output += tokens.output;
        let Some(rate) = priced(slug) else {
            self.unpriced += 1;
            return;
        };
        self.priced += 1;
        self.cost += tokens.input * rate.input
            + tokens.read * rate.read
            + tokens.write * rate.write
            + tokens.output * rate.output;
        self.read_cost += tokens.read * rate.read;
        self.savings += tokens.read * (rate.input - rate.read);
    }

    fn is_empty(&self) -> bool {
        self.priced == 0 && self.unpriced == 0
    }

    fn summary(&self) -> Value {
        let Tokens {
            input,
            read,
            write,
            output,
        } = self.tokens;
        let all_input = input + read + write;
        let usd = |value: f64| (self.priced > 0).then(|| value / 1_000_000.0);
        json!({
            "uncachedTokens": integer(input),
            "readTokens": integer(read),
            "writeTokens": integer(write),
            "outputTokens": integer(output),
            "totalTokens": integer(all_input + output),
            "hitRate": (all_input > 0.0).then(|| read / all_input),
            "costUsd": usd(self.cost),
            "cacheReadUsd": usd(self.read_cost),
            "fullInputUsd": usd(self.cost + self.savings),
            "savingsUsd": usd(self.savings),
            "unpricedCalls": self.unpriced,
        })
    }
}

/// The summary of a family or a cycle that recorded nothing.
fn empty_summary() -> Value {
    json!({
        "uncachedTokens": 0, "readTokens": 0, "writeTokens": 0, "outputTokens": 0,
        "totalTokens": 0, "hitRate": null,
        "costUsd": 0, "cacheReadUsd": 0, "fullInputUsd": 0, "savingsUsd": 0,
        "unpricedCalls": 0,
    })
}

fn finish(totals: &Totals, family: Option<&str>) -> Option<Value> {
    if totals.is_empty() {
        family.map(|_| empty_summary())
    } else {
        Some(totals.summary())
    }
}

/// Totals of the planner rows in `steps`, optionally of one pool family.
///
/// Returns `None` when nothing was recorded and no family was requested.
#[must_use]
pub fn summarize_api_value(steps: &[Value], family: Option<&str>) -> Option<Value> {
    let mut totals = Totals::default();
    for step in steps {
        if step.get("type").and_then(Value::as_str) != Some("PLANNER_RESPONSE") {
            continue;
        }
        let slug = step
            .get("model")
            .and_then(Value::as_str)
            .map_or_else(String::new, model_slug);
        if family.is_some_and(|family| !matches_pool_family(&slug, family)) {
            continue;
        }
        let tokens = Tokens::of(step);
        if !tokens.is_empty() {
            totals.add(&slug, tokens);
        }
    }
    finish(&totals, family)
}

/// The time window of the selected weekly or 5-hour pool.
#[derive(Clone, Debug, PartialEq)]
pub struct CycleWindow {
    /// Quota selection identifier.
    pub id: String,
    /// Pool display name.
    pub name: String,
    /// `gemini` or `claude`.
    pub family: &'static str,
    /// Inclusive start, epoch milliseconds.
    pub start_ms: f64,
    /// Exclusive end, epoch milliseconds.
    pub end_ms: f64,
    /// The pool's reset time as reported.
    pub reset_time: String,
}

/// The window ending at the pool's future `resetTime`, if the selection names a known period.
#[must_use]
pub fn pool_cycle_window(quota_selection: &str, pool: &Value, now: f64) -> Option<CycleWindow> {
    let reset_time = pool.get("resetTime")?.as_str()?;
    let end_ms = parse_iso_date(reset_time);
    if !end_ms.is_finite() || end_ms <= now {
        return None;
    }
    let duration = if quota_selection.ends_with(":weekly") {
        WEEKLY_MS
    } else if quota_selection.ends_with(":5h") {
        FIVE_HOUR_MS
    } else {
        return None;
    };
    let family = if quota_selection.starts_with("claude:") {
        "claude"
    } else if quota_selection.starts_with("gemini:") {
        "gemini"
    } else {
        return None;
    };
    Some(CycleWindow {
        id: quota_selection.to_owned(),
        name: pool
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(quota_selection)
            .to_owned(),
        family,
        start_ms: end_ms - duration,
        end_ms,
        reset_time: reset_time.to_owned(),
    })
}

/// Recorded usage of one planner row.
#[derive(Debug)]
struct Usage {
    ts: Option<f64>,
    model: String,
    tokens: Tokens,
}

fn usage_rows(path: &Path) -> std::io::Result<Vec<Value>> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut line = Vec::new();
    let mut rows = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            return Ok(rows);
        }
        let text = String::from_utf8_lossy(&line);
        // Most rows are not planner rows; skip them before paying for JSON parsing.
        if !text.contains("PLANNER_RESPONSE") {
            continue;
        }
        let Some(step) = gc_core::json::parse_js_json(text.trim_end_matches('\n')) else {
            continue;
        };
        if step.get("type").and_then(Value::as_str) != Some("PLANNER_RESPONSE") {
            continue;
        }
        let tokens = Tokens::of(&step);
        if tokens.is_empty() {
            continue;
        }
        let mut row = serde_json::Map::new();
        row.insert("type".into(), json!("PLANNER_RESPONSE"));
        for key in ["step_index", "created_at"] {
            if let Some(value) = step.get(key) {
                row.insert(key.into(), value.clone());
            }
        }
        let model = step.get("model").and_then(Value::as_str);
        row.insert("model".into(), json!(model.map(model_slug)));
        row.insert("input_tokens".into(), integer(tokens.input));
        row.insert("cache_read_tokens".into(), integer(tokens.read));
        row.insert("cache_write_tokens".into(), integer(tokens.write));
        row.insert("output_tokens".into(), integer(tokens.output));
        rows.push(Value::Object(row));
    }
}

fn usage(row: &Value) -> Usage {
    Usage {
        ts: row
            .get("created_at")
            .and_then(Value::as_str)
            .map(parse_iso_date)
            .filter(|ts| ts.is_finite()),
        model: row
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        tokens: Tokens::of(row),
    }
}

/// Modification time and size of the full and the compact transcript.
type FileKey = [Option<(u64, u64)>; 2];

struct Transcripts {
    paths: [PathBuf; 2],
    key: FileKey,
    mtime_ms: f64,
}

fn transcripts(brain: &Path, id: &str) -> Option<Transcripts> {
    let logs = brain.join(id).join(".system_generated/logs");
    let paths = ["transcript_full.jsonl", "transcript.jsonl"].map(|name| logs.join(name));
    let mut mtime_ms = f64::NEG_INFINITY;
    let key = paths.each_ref().map(|path| {
        let info = std::fs::metadata(path)
            .ok()
            .filter(std::fs::Metadata::is_file)?;
        let at = node_mtime_ms(info.modified().unwrap_or(SystemTime::UNIX_EPOCH));
        mtime_ms = mtime_ms.max(at);
        Some((at.to_bits(), info.len()))
    });
    key.iter().any(Option::is_some).then_some(Transcripts {
        paths,
        key,
        mtime_ms,
    })
}

struct Entry {
    key: FileKey,
    records: Vec<Usage>,
}

/// Where conversation transcripts live.
#[derive(Clone, Debug)]
pub enum BrainRoots {
    /// Exactly these `brain` directories.
    Fixed(Vec<PathBuf>),
    /// The `brain` directories of the host installation.
    Host {
        /// Host-provided data directory.
        data_dir: Option<PathBuf>,
        /// Home directory.
        home: PathBuf,
    },
}

impl BrainRoots {
    fn list(&self) -> Vec<PathBuf> {
        match self {
            Self::Fixed(dirs) => dirs.clone(),
            Self::Host { data_dir, home } => find_app_data_dirs(data_dir.as_deref(), home)
                .into_iter()
                .map(|dir| dir.join("brain"))
                .collect(),
        }
    }
}

struct Active {
    id: String,
    activity: Option<Value>,
    at: f64,
    path: Option<PathBuf>,
}

fn is_scan_id(id: &str) -> bool {
    !matches!(id, "" | "." | "..")
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

/// Incremental transcript reader; unchanged files are never parsed again.
pub struct ApiValueReader {
    roots: BrainRoots,
    files: HashMap<PathBuf, Entry>,
    version: u64,
    parses: u64,
    scanned: Option<f64>,
    active: Option<Active>,
    cycle: Option<(u64, String, String, Value)>,
}

impl ApiValueReader {
    /// A reader over the given transcript directories.
    #[must_use]
    pub fn new(roots: BrainRoots) -> Self {
        Self {
            roots,
            files: HashMap::new(),
            version: 0,
            parses: 0,
            scanned: None,
            active: None,
            cycle: None,
        }
    }

    /// Number of conversations parsed since creation.
    #[must_use]
    pub const fn parses(&self) -> u64 {
        self.parses
    }

    fn load(&mut self, path: &Path, files: &Transcripts) {
        if self.files.get(path).is_some_and(|e| e.key == files.key) {
            return;
        }
        let read = |index: usize| match files.key[index] {
            Some(_) => usage_rows(&files.paths[index]),
            None => Ok(Vec::new()),
        };
        // An unreadable file keeps the previous records and is retried on the next check.
        let (Ok(full), Ok(compact)) = (read(0), read(1)) else {
            return;
        };
        let older = matches!(files.key, [Some((full, _)), Some((compact, _))]
            if f64::from_bits(compact) < f64::from_bits(full));
        let records = merge_steps_owned(full, compact, older)
            .iter()
            .map(usage)
            .collect();
        let key = files.key;
        self.files
            .insert(path.to_path_buf(), Entry { key, records });
        self.version += 1;
        self.parses += 1;
    }

    fn scan(&mut self, brains: &[PathBuf], now: f64) {
        let cutoff = now - WEEKLY_MS - SCAN_GRACE_MS;
        let active = self.active.as_ref().and_then(|a| a.path.clone());
        let mut seen = HashSet::new();
        for brain in brains {
            let Ok(dirs) = std::fs::read_dir(brain) else {
                continue;
            };
            for dir in dirs.filter_map(Result::ok) {
                if !dir.file_type().is_ok_and(|kind| kind.is_dir()) {
                    continue;
                }
                let name = dir.file_name();
                let Some(id) = name.to_str().filter(|id| is_scan_id(id)) else {
                    continue;
                };
                let Some(files) = transcripts(brain, id).filter(|f| f.mtime_ms >= cutoff) else {
                    continue;
                };
                let path = brain.join(id);
                self.load(&path, &files);
                seen.insert(path);
            }
        }
        let before = self.files.len();
        self.files
            .retain(|path, _| seen.contains(path) || Some(path) == active.as_ref());
        if self.files.len() != before {
            self.version += 1;
        }
    }

    /// Bring the active conversation up to date, at once on new activity.
    fn refresh_active(&mut self, id: &str, activity: Option<&Value>, now: f64) {
        if self.active.as_ref().is_some_and(|a| {
            a.id == id && a.activity.as_ref() == activity && now >= a.at && now - a.at < ACTIVE_MS
        }) {
            return;
        }
        let found = is_scan_id(id)
            .then(|| {
                self.roots
                    .list()
                    .into_iter()
                    .find_map(|brain| transcripts(&brain, id).map(|files| (brain.join(id), files)))
            })
            .flatten();
        if let Some((path, files)) = &found {
            self.load(path, files);
        }
        self.active = Some(Active {
            id: id.to_owned(),
            activity: activity.cloned(),
            at: now,
            path: found.map(|(path, _)| path),
        });
    }

    fn active_records(&self) -> Option<&[Usage]> {
        let path = self.active.as_ref()?.path.as_ref()?;
        self.files.get(path).map(|entry| entry.records.as_slice())
    }

    /// The conversation's total and its latest model. The total is `None` without a
    /// transcript, or without usage when no family is requested.
    pub fn conversation(
        &mut self,
        id: &str,
        activity: Option<&Value>,
        family: Option<&str>,
        now: f64,
    ) -> (Option<Value>, Option<String>) {
        self.refresh_active(id, activity, now);
        let Some(records) = self.active_records() else {
            return (None, None);
        };
        let mut totals = Totals::default();
        for record in records {
            if family.is_none_or(|family| matches_pool_family(&record.model, family)) {
                totals.add(&record.model, record.tokens);
            }
        }
        let model = records
            .iter()
            .rev()
            .find(|record| !record.model.is_empty())
            .map(|record| record.model.clone());
        (finish(&totals, family), model)
    }

    /// Totals of every conversation inside the window.
    pub fn cycle(&mut self, window: &CycleWindow, now: f64) -> Value {
        // Ticks are frequent: between scans not even the directories are listed.
        if self
            .scanned
            .is_none_or(|at| now < at || now - at >= SCAN_MS)
        {
            let brains = self.roots.list();
            self.scan(&brains, now);
            self.scanned = Some(now);
        }
        if let Some((version, id, reset, value)) = &self.cycle
            && *version == self.version
            && *id == window.id
            && *reset == window.reset_time
        {
            return value.clone();
        }
        let mut totals = Totals::default();
        let mut conversations = 0_u64;
        for entry in self.files.values() {
            let mut hit = false;
            for record in &entry.records {
                if record
                    .ts
                    .is_some_and(|ts| ts >= window.start_ms && ts < window.end_ms)
                    && matches_pool_family(&record.model, window.family)
                {
                    totals.add(&record.model, record.tokens);
                    hit = true;
                }
            }
            conversations += u64::from(hit);
        }
        let mut value = finish(&totals, Some(window.family)).unwrap_or_else(empty_summary);
        value["id"] = json!(window.id);
        value["name"] = json!(window.name);
        value["resetTime"] = json!(window.reset_time);
        value["conversations"] = json!(conversations);
        self.cycle = Some((
            self.version,
            window.id.clone(),
            window.reset_time.clone(),
            value.clone(),
        ));
        value
    }
}

/// A dollar amount for display: two decimals, grouped thousands, `—` when unpriced.
#[must_use]
pub fn format_usd(value: Option<f64>) -> String {
    let Some(value) = value.filter(|v| v.is_finite() && *v >= 0.0) else {
        return "—".to_owned();
    };
    if value > 0.0 && value < 0.01 {
        return "<$0.01".to_owned();
    }
    let text = format!("{value:.2}");
    let (whole, cents) = text.split_once('.').unwrap_or((&text, "00"));
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    format!("${grouped}.{cents}")
}
