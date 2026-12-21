//! Legacy-compatible remote signal protocol.
use crate::{
    cli::Remote,
    pid::{is_pid_alive, read_overlay_pid, remove_owned_pid},
};
use gc_core::json::{WriteStyle, read_json, write_json_atomic};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::{Value, json};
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

/// Remote instruction decoded from a signal file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteMessage {
    /// Show or hide the overlay.
    Visibility(Visibility),
    /// Cycle to the next connected monitor and save it.
    NextMonitor,
    /// Switch to a specific monitor (`None` = automatic) and save it.
    SetMonitor(Option<String>),
}

/// Consume and remove the signal file; missing, invalid or unknown messages mean show.
#[must_use]
pub fn consume(path: &Path) -> RemoteMessage {
    let message = read_json(path);
    let _ = fs::remove_file(path);
    match message
        .as_ref()
        .and_then(|v| v.get("mode"))
        .and_then(Value::as_str)
    {
        Some("hide") => RemoteMessage::Visibility(Visibility::Hide),
        Some("next-monitor") => RemoteMessage::NextMonitor,
        Some("set-monitor") => RemoteMessage::SetMonitor(
            message
                .as_ref()
                .and_then(|v| v.get("monitor"))
                .and_then(Value::as_str)
                .map(str::to_owned),
        ),
        _ => RemoteMessage::Visibility(Visibility::Show),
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
    let name = remote.name();
    let ts = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis())
    };
    let quit = remote == Remote::Quit;
    let signal = match remote {
        Remote::Toggle => Signal::USR1,
        Remote::Quit => Signal::TERM,
        Remote::Show | Remote::Hide | Remote::NextMonitor => {
            write_json_atomic(
                signal_path,
                &json!({"mode": name, "ts": ts()}),
                WriteStyle::Tui,
            )?;
            Signal::USR2
        }
        Remote::SetMonitor(target) => {
            write_json_atomic(
                signal_path,
                &json!({"mode": name, "monitor": target, "ts": ts()}),
                WriteStyle::Tui,
            )?;
            Signal::USR2
        }
    };
    kill_process(process, signal).map_err(io::Error::from)?;
    if quit {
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
    Ok(format!("Overlay {name} requested."))
}

#[cfg(test)]
mod tests {
    use super::{RemoteMessage, Visibility, consume};
    use std::{fs, path::Path};

    fn message(contents: Option<&str>) -> (RemoteMessage, bool) {
        let dir = tempfile::tempdir().ok();
        let path = dir.as_ref().map_or_else(
            || Path::new("/nonexistent").join("m.json"),
            |d| d.path().join("m.json"),
        );
        if let Some(contents) = contents {
            let _ = fs::write(&path, contents);
        }
        let decoded = consume(&path);
        (decoded, path.exists())
    }

    #[test]
    fn visibility_messages_keep_their_legacy_meaning() {
        assert_eq!(
            message(Some(r#"{"mode":"hide"}"#)),
            (RemoteMessage::Visibility(Visibility::Hide), false)
        );
        assert_eq!(
            message(Some(r#"{"mode":"show"}"#)),
            (RemoteMessage::Visibility(Visibility::Show), false)
        );
    }

    #[test]
    fn missing_corrupt_and_unknown_messages_mean_show() {
        let show = RemoteMessage::Visibility(Visibility::Show);
        assert_eq!(message(None).0, show);
        assert_eq!(message(Some("{not json")).0, show);
        assert_eq!(message(Some(r#"{"mode":"warp"}"#)).0, show);
        assert_eq!(message(Some(r#"{"mode":7}"#)).0, show);
        assert_eq!(message(Some("[]")).0, show);
    }

    #[test]
    fn monitor_messages_are_decoded_and_consumed() {
        assert_eq!(
            message(Some(r#"{"mode":"next-monitor","ts":1}"#)),
            (RemoteMessage::NextMonitor, false)
        );
        assert_eq!(
            message(Some(r#"{"mode":"set-monitor","monitor":"DP-1"}"#)),
            (RemoteMessage::SetMonitor(Some("DP-1".into())), false)
        );
        for contents in [
            r#"{"mode":"set-monitor","monitor":null}"#,
            r#"{"mode":"set-monitor"}"#,
            r#"{"mode":"set-monitor","monitor":5}"#,
        ] {
            assert_eq!(
                message(Some(contents)).0,
                RemoteMessage::SetMonitor(None),
                "{contents}"
            );
        }
    }
}
