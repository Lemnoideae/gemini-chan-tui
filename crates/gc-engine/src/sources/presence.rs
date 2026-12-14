//! Antigravity process detection and cached presence.
use super::PresenceSource;
use serde_json::Value;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

/// Process information used by the presence detector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcessInfo {
    /// Process ID.
    pub pid: u32,
    /// Process command name.
    pub comm: String,
    /// Command-line arguments.
    pub argv: Vec<String>,
}
/// Scan Linux `/proc`; return `None` when the process table is unavailable.
#[must_use]
pub fn scan_processes() -> Option<Vec<ProcessInfo>> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let entries = fs::read_dir("/proc").ok()?;
    let mut processes = Vec::new();
    let mut path = PathBuf::from("/proc");
    let mut comm_buffer = [0u8; 64];
    let mut cmdline_buffer = [0u8; 4096];
    let mut comm_overflow = Vec::new();
    let mut cmdline_overflow = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        path.push(&name);
        path.push("comm");
        let comm = read_proc_file(&path, &mut comm_buffer, &mut comm_overflow);
        path.pop();
        path.push("cmdline");
        let cmdline = comm
            .is_ok()
            .then(|| read_proc_file(&path, &mut cmdline_buffer, &mut cmdline_overflow));
        path.pop();
        path.pop();
        let (Ok(comm), Some(Ok(cmdline))) = (comm, cmdline) else {
            continue;
        };
        let comm = String::from_utf8_lossy(comm);
        let argv = cmdline
            .split(|b| *b == 0)
            .filter(|s| !s.is_empty())
            .map(|s| String::from_utf8_lossy(s).into_owned())
            .collect();
        processes.push(ProcessInfo {
            pid,
            comm: gc_core::js::trim(&comm).to_owned(),
            argv,
        });
    }
    Some(processes)
}
/// Read a procfs file with one `read` call, spilling into `overflow` only when it fills `buffer`.
fn read_proc_file<'a>(
    path: &Path,
    buffer: &'a mut [u8],
    overflow: &'a mut Vec<u8>,
) -> io::Result<&'a [u8]> {
    let mut file = File::open(path)?;
    let length = file.read(buffer)?;
    if length < buffer.len() {
        return Ok(&buffer[..length]);
    }
    overflow.clear();
    overflow.extend_from_slice(buffer);
    file.read_to_end(overflow)?;
    Ok(overflow)
}
/// Presence detector backed by an injected process scanner.
pub struct AntigravityDetector<S> {
    scan: S,
    excluded: HashSet<u32>,
    last: f64,
    running: bool,
    interval: f64,
}
impl<S: FnMut() -> Option<Vec<ProcessInfo>>> AntigravityDetector<S> {
    /// Create a detector, excluding this process and the supplied process IDs.
    #[must_use]
    pub fn new(scan: S, self_pids: &[u32]) -> Self {
        let mut excluded: HashSet<u32> = self_pids.iter().copied().collect();
        excluded.insert(std::process::id());
        Self {
            scan,
            excluded,
            last: f64::NEG_INFINITY,
            running: false,
            interval: 2_000.0,
        }
    }
    /// Set the minimum interval between process scans, in milliseconds.
    #[must_use]
    pub const fn with_interval(mut self, interval: f64) -> Self {
        self.interval = interval;
        self
    }
}
impl<S: FnMut() -> Option<Vec<ProcessInfo>>> PresenceSource for AntigravityDetector<S> {
    fn is_present(&mut self, now: f64, hook: Option<&Value>, telemetry: Option<&Value>) -> bool {
        if now - self.last < self.interval {
            return self.running;
        }
        self.last = now;
        self.running = match (self.scan)() {
            None => [hook, telemetry].into_iter().flatten().any(|v| {
                v.get("updatedAt")
                    .and_then(Value::as_f64)
                    .is_some_and(|t| t.is_finite() && t <= now && now - t < 15_000.0)
            }),
            Some(entries) => entries.iter().any(|p| matches_process(p, &self.excluded)),
        };
        self.running
    }
}
fn matches_process(process: &ProcessInfo, excluded: &HashSet<u32>) -> bool {
    if excluded.contains(&process.pid)
        || process.argv.iter().any(|arg| {
            let lower = arg.to_ascii_lowercase();
            lower.contains("gemini-chan-tui") || lower.contains("gemini-chan-overlay")
        })
    {
        return false;
    }
    if process.comm == "agy" {
        return true;
    }
    let executable = process.argv.first().map_or("", String::as_str);
    let base = Path::new(executable)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        base.as_str(),
        "antigravity" | "antigravity-cli" | "antigravity-ide"
    ) || base.starts_with("language_server_linux")
}
