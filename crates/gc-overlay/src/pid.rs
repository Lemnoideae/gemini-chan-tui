//! Atomic single-instance PID file handling.
use rustix::{
    io::Errno,
    process::{Pid, test_kill_process},
};
use std::{
    fs::{self, DirBuilder, OpenOptions},
    io::{self, Write as _},
    os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static SEQ: AtomicU64 = AtomicU64::new(0);

/// Read a PID consisting exclusively of decimal digits, or zero on failure.
#[must_use]
pub fn read_overlay_pid(path: &Path) -> u64 {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| {
            let s = s.trim_matches(gc_core::js::is_whitespace);
            if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let significant = s.trim_start_matches('0');
            if significant.is_empty() {
                Some(0)
            } else {
                significant.parse().ok()
            }
        })
        .unwrap_or(0)
}

/// Return whether a process exists or is inaccessible due to permissions.
#[must_use]
pub fn is_pid_alive(pid: u64) -> bool {
    let Some(pid) = i32::try_from(pid)
        .ok()
        .filter(|&p| p > 1)
        .and_then(Pid::from_raw)
    else {
        return false;
    };
    match test_kill_process(pid) {
        Ok(()) | Err(Errno::PERM) => true,
        Err(_) => false,
    }
}

/// Remove a PID file only when its content matches the expected owner.
pub fn remove_owned_pid(path: &Path, expected: u64) {
    if read_overlay_pid(path) == expected {
        let _ = fs::remove_file(path);
    }
}

/// Atomically acquire the PID file, reclaiming a stale one first.
///
/// # Errors
/// Returns an I/O error if another process owns the file or writing fails.
pub fn acquire(path: &Path) -> io::Result<()> {
    let old = read_overlay_pid(path);
    if is_pid_alive(old) {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            format!("Overlay already running (PID {old})"),
        ));
    }
    remove_owned_pid(path, old);
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
    }
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |t| t.as_nanos());
    let temp = path.with_file_name(format!(
        "overlay.pid.{}.{time:x}{n:x}.tmp",
        std::process::id()
    ));
    let result = (|| {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        writeln!(f, "{}", std::process::id())?;
        fs::hard_link(&temp, path)
    })();
    let _ = fs::remove_file(temp);
    result
}
