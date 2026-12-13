//! Cross-process daily greeting claims using upstream's lock-file protocol.
use super::GreetingClaim;
use serde_json::Value;
use std::{
    ffi::OsString,
    fs::{self, DirBuilder, File, Metadata, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Persistent daily greeting claim for one upstream surface.
#[derive(Debug)]
pub struct FileGreetingClaim {
    path: PathBuf,
    surface: String,
}
impl FileGreetingClaim {
    /// Create a claim source for `desktop` or `sidecar` and the shared JSON path.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>, surface: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            surface: surface.into(),
        }
    }
}
impl GreetingClaim for FileGreetingClaim {
    fn claim(&mut self, day: &str, scene: &str) -> bool {
        claim_greeting(&self.path, &self.surface, day, scene)
    }
}
/// Claim one day/scene, returning false for duplicates, contention or I/O failure.
#[must_use]
pub fn claim_greeting(path: &Path, surface: &str, day: &str, scene: &str) -> bool {
    if !matches!(surface, "desktop" | "sidecar")
        || !matches!(scene, "morning" | "late_night")
        || !valid_day(day)
    {
        return false;
    }
    with_file_lock(path, || write_claim(path, surface, day, scene)).unwrap_or(false)
}
fn valid_day(day: &str) -> bool {
    let bytes = day.as_bytes();
    bytes.len() == 10
        && bytes.iter().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                *b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}
fn write_claim(path: &Path, surface: &str, day: &str, scene: &str) -> io::Result<bool> {
    let stored = gc_core::json::read_json(path).unwrap_or(Value::Null);
    let mut root = stored.as_object().cloned().unwrap_or_default();
    let mut current = root
        .get(surface)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let dates = current.get(scene).and_then(Value::as_array);
    if dates.is_some_and(|dates| dates.iter().any(|v| v.as_str() == Some(day))) {
        return Ok(false);
    }
    let mut recent = dates.map_or_else(Vec::new, |dates| {
        dates
            .iter()
            .skip(dates.len().saturating_sub(6))
            .cloned()
            .collect()
    });
    recent.push(Value::String(day.to_owned()));
    current.insert(scene.to_owned(), Value::Array(recent));
    root.insert(surface.to_owned(), Value::Object(current));
    gc_core::json::write_json_atomic(
        path,
        &Value::Object(root),
        gc_core::json::WriteStyle::Upstream,
    )?;
    Ok(true)
}
struct LockGuard {
    path: PathBuf,
    owner: Metadata,
    file: Option<File>,
}
impl Drop for LockGuard {
    fn drop(&mut self) {
        self.file.take();
        if same_lock(&self.path, &self.owner) {
            let _ = fs::remove_file(&self.path);
        }
    }
}
fn same_lock(path: &Path, owner: &Metadata) -> bool {
    fs::metadata(path)
        .is_ok_and(|current| current.ino() == owner.ino() && current.dev() == owner.dev())
}
fn millis() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}
fn with_file_lock(path: &Path, write: impl FnOnce() -> io::Result<bool>) -> io::Result<bool> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
    }
    let mut name = OsString::from(path.as_os_str());
    name.push(".lock");
    let lock = PathBuf::from(name);
    let deadline = Instant::now() + Duration::from_millis(150);
    loop {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&lock)
        {
            Ok(file) => {
                let owner = file.metadata()?;
                let mut guard = LockGuard {
                    path: lock,
                    owner,
                    file: Some(file),
                };
                if let Some(file) = guard.file.as_mut() {
                    write!(file, "{}:{}", std::process::id(), millis().floor())?;
                }
                return write();
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                let now = Instant::now();
                if now >= deadline {
                    return Ok(false);
                }
                let remaining = deadline - now;
                if remaining < Duration::from_millis(100) {
                    reclaim_lock(&lock);
                }
                thread::sleep(remaining.min(Duration::from_millis(5)));
            }
            Err(e) => return Err(e),
        }
    }
}
fn reclaim_lock(path: &Path) {
    let Ok(owner) = fs::metadata(path) else {
        return;
    };
    let Ok(contents) = fs::read_to_string(path) else {
        return;
    };
    let mut fields = contents.split(':');
    let pid = fields
        .next()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .filter(|n| *n > 0 && i32::try_from(*n).is_ok());
    let written = fields
        .next()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.0);
    let stale = if let Some(pid) = pid {
        process_is_absent(pid)
    } else {
        let modified = owner
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(f64::INFINITY, |d| d.as_secs_f64() * 1000.0);
        millis() - written.unwrap_or(modified) > 2_000.0
    };
    if stale && same_lock(path, &owner) {
        let _ = fs::remove_file(path);
    }
}
// Fail closed if the external kill utility is unavailable or does not positively report ESRCH.
fn process_is_absent(pid: u32) -> bool {
    let output = Command::new("/bin/kill")
        .env("LC_ALL", "C")
        .args(["-0", &pid.to_string()])
        .output();
    output.is_ok_and(|out| {
        !out.status.success()
            && String::from_utf8_lossy(&out.stderr)
                .trim_end()
                .ends_with(": No such process")
    })
}
