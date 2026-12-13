//! Legacy-compatible remote signal protocol.
use crate::{
    cli::Remote,
    pid::{is_pid_alive, read_overlay_pid, remove_owned_pid},
};
use gc_core::json::{WriteStyle, read_json, write_json_atomic};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::json;
use std::{
    fs, io,
    path::Path,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Visibility instruction decoded from a remote signal file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// Show the overlay.
    Show,
    /// Hide the overlay.
    Hide,
}

/// Consume and remove the signal file; missing or invalid messages mean show.
#[must_use]
pub fn consume(path: &Path) -> Visibility {
    let message = read_json(path);
    let _ = fs::remove_file(path);
    if message
        .as_ref()
        .and_then(|v| v.get("mode"))
        .and_then(|v| v.as_str())
        == Some("hide")
    {
        Visibility::Hide
    } else {
        Visibility::Show
    }
}

/// Send a remote operation to the overlay process.
///
/// # Errors
/// Returns an error if no process is running, the signal cannot be sent, or the message cannot be written.
pub fn request(pid_path: &Path, signal_path: &Path, remote: Remote) -> io::Result<String> {
    let pid = read_overlay_pid(pid_path);
    if !is_pid_alive(pid) {
        remove_owned_pid(pid_path, pid);
        return Err(io::Error::other("Overlay is not running"));
    }
    let raw = i32::try_from(pid).map_err(io::Error::other)?;
    let process = Pid::from_raw(raw).ok_or_else(|| io::Error::other("Overlay is not running"))?;
    let signal = match remote {
        Remote::Toggle => Signal::USR1,
        Remote::Quit => Signal::TERM,
        Remote::Show | Remote::Hide => {
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis());
            write_json_atomic(
                signal_path,
                &json!({"mode": remote.name(), "ts": ts}),
                WriteStyle::Tui,
            )?;
            Signal::USR2
        }
    };
    kill_process(process, signal).map_err(io::Error::from)?;
    if remote == Remote::Quit {
        for _ in 0..20 {
            if !is_pid_alive(pid) {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
        if !is_pid_alive(pid) {
            remove_owned_pid(pid_path, pid);
        }
    }
    Ok(format!("Overlay {} requested.", remote.name()))
}
