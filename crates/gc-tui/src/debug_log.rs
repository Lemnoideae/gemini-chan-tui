//! Size-capped JSONL debug logs (`src/tui.mjs:114-191`). Logging is best effort: every error
//! is ignored so that it cannot interrupt the terminal UI.

use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

use gc_engine::snapshot::Snapshot;
use serde_json::{Value, json};

/// Default size at which a log stops growing.
pub const DEFAULT_MAX_BYTES: u64 = 1024 * 1024;

/// Whether `GEMINI_CHAN_DEBUG_INPUT=1`.
#[must_use]
pub fn input_debug_enabled() -> bool {
    std::env::var_os("GEMINI_CHAN_DEBUG_INPUT").is_some_and(|v| v == "1")
}

/// Whether `GEMINI_CHAN_DEBUG_BUBBLE=1`.
#[must_use]
pub fn bubble_debug_enabled() -> bool {
    std::env::var_os("GEMINI_CHAN_DEBUG_BUBBLE").is_some_and(|v| v == "1")
}

fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// Appends one JSON value per line until the file reaches its cap.
#[derive(Debug)]
pub struct CappedJsonlWriter {
    path: PathBuf,
    enabled: bool,
    max_bytes: u64,
    written: u64,
    initialized: bool,
}

impl CappedJsonlWriter {
    /// A writer that does nothing unless `enabled`.
    #[must_use]
    pub const fn new(path: PathBuf, enabled: bool, max_bytes: u64) -> Self {
        Self {
            path,
            enabled,
            max_bytes,
            written: 0,
            initialized: false,
        }
    }

    /// Whether entries are written.
    #[must_use]
    pub const fn enabled(&self) -> bool {
        self.enabled
    }

    /// Append `entry`. The entry that crosses the cap is written; later ones are dropped.
    pub fn write(&mut self, entry: &Value) {
        if !self.enabled || self.written >= self.max_bytes {
            return;
        }
        if !self.initialized {
            if let Some(parent) = self.path.parent()
                && fs::create_dir_all(parent).is_err()
            {
                return;
            }
            self.written = fs::metadata(&self.path).map_or(0, |m| m.len());
            self.initialized = true;
            if self.written >= self.max_bytes {
                return;
            }
        }
        let line = format!("{entry}\n");
        let appended = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .and_then(|mut file| file.write_all(line.as_bytes()));
        if appended.is_ok() {
            self.written += line.len() as u64;
        }
    }
}

/// `createInputDebugLogger`.
#[derive(Debug)]
pub struct InputDebugLogger(CappedJsonlWriter);

impl InputDebugLogger {
    /// A logger writing to `path`.
    #[must_use]
    pub const fn new(path: PathBuf, enabled: bool) -> Self {
        Self(CappedJsonlWriter::new(path, enabled, DEFAULT_MAX_BYTES))
    }

    /// Whether entries are written.
    #[must_use]
    pub const fn enabled(&self) -> bool {
        self.0.enabled()
    }

    /// Log raw input, with control characters escaped, and what it decoded to.
    pub fn log(&mut self, raw: &str, events: &Value) {
        if !self.enabled() {
            return;
        }
        let mut escaped = String::with_capacity(raw.len());
        for ch in raw.chars() {
            if ch < ' ' || ch == '\x7f' {
                // Writing to a `String` cannot fail.
                let _ = std::fmt::Write::write_fmt(
                    &mut escaped,
                    format_args!("\\x{:02x}", u32::from(ch)),
                );
            } else {
                escaped.push(ch);
            }
        }
        self.0
            .write(&json!({"t": epoch_ms(), "raw": escaped, "events": events}));
    }
}

/// `createBubbleDebugLogger`: one line per change of pose, bubble or quota state.
#[derive(Debug)]
pub struct BubbleDebugLogger {
    writer: CappedJsonlWriter,
    last: Value,
}

impl BubbleDebugLogger {
    /// A logger writing to `path`.
    #[must_use]
    pub const fn new(path: PathBuf, enabled: bool) -> Self {
        Self {
            writer: CappedJsonlWriter::new(path, enabled, DEFAULT_MAX_BYTES),
            last: Value::Null,
        }
    }

    /// Log `snap` if it differs from the last one logged.
    pub fn log(&mut self, snap: &Snapshot) {
        if !self.writer.enabled() {
            return;
        }
        let bubble = |key: &str| snap.bubble.as_ref().map_or(Value::Null, |b| b[key].clone());
        let selected = &snap.quota["selected"];
        let mut entry = json!({
            "pose": snap.pose,
            "bubbleId": bubble("id"),
            "bubbleText": bubble("text"),
            "bubbleStyle": bubble("style"),
            "bubbleExpiresAt": bubble("expiresAt"),
            "bubbleNextRefreshAt": bubble("nextRefreshAt"),
            "quotaSelected": selected["id"],
            "quotaPercent": selected["percent"],
            "lowQuota": snap.quota["lowQuota"] == true,
            "resetTriggered": snap.quota["resetTriggered"] == true,
            "isAgentWorking": snap.is_agent_working,
            "autoMode": snap.config["autoMode"] == true,
        });
        if entry == self.last {
            return;
        }
        self.last = entry.clone();
        if let Some(object) = entry.as_object_mut() {
            object.shift_insert(0, "t".to_owned(), epoch_ms().into());
        }
        self.writer.write(&entry);
    }
}
