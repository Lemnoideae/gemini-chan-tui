//! Headless overlay domain and process protocol tests.
use gc_overlay::{
    cli::{self, Remote},
    geometry, pid,
    signals::{self, RemoteMessage, Visibility},
};
use serde_json::json;
use std::{
    error::Error,
    fs,
    io::{BufRead as _, BufReader},
    os::unix::fs::PermissionsExt as _,
    process::{Command, Stdio},
};

fn args(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn cli_preserves_ring_modes_and_signed_margins() -> Result<(), Box<dyn Error>> {
    let opts = cli::parse(
        &args(&[
            "--no-ctx",
            "--ctx-ring",
            "click",
            "--margin-x",
            "-00000000000000000000000012",
            "--shadow",
            "strong",
        ]),
        |_| false,
    )?;
    assert_eq!(opts.overrides["ctxRingDisplay"], "click");
    assert_eq!(opts.overrides["showCtx"], true);
    assert_eq!(opts.overrides["marginX"], -12);
    assert_eq!(opts.overrides["shadow"], "strong");
    assert_eq!(
        cli::parse(&args(&["--size", "-120"]), |_| false)
            .err()
            .as_deref(),
        Some("Invalid value for --size")
    );
    assert_eq!(
        cli::parse(&args(&["--hide", "--show"]), |_| false)
            .err()
            .as_deref(),
        Some("Choose one remote command")
    );
    assert_eq!(
        cli::parse(&args(&["--skin", "bad!"]), |_| true)
            .err()
            .as_deref(),
        Some("Invalid skin")
    );
    Ok(())
}

#[test]
fn pid_lock_recovers_stale_and_only_removes_owner() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("private/overlay.pid");
    fs::create_dir_all(path.parent().ok_or("no parent")?)?;
    fs::write(&path, "\u{feff}00000000000000000000000000042\n")?;
    assert_eq!(pid::read_overlay_pid(&path), 42);
    fs::write(&path, "not a pid")?;
    pid::acquire(&path)?;
    assert_eq!(pid::read_overlay_pid(&path), u64::from(std::process::id()));
    assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o600);
    assert!(pid::acquire(&path).is_err());
    pid::remove_owned_pid(&path, 42);
    assert!(path.exists());
    pid::remove_owned_pid(&path, u64::from(std::process::id()));
    assert!(!path.exists());
    Ok(())
}

#[test]
fn signal_file_defaults_to_show_and_is_consumed() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("overlay-signal.json");
    fs::write(&path, json!({"mode":"hide"}).to_string())?;
    assert_eq!(
        signals::consume(&path),
        RemoteMessage::Visibility(Visibility::Hide)
    );
    assert!(!path.exists());
    assert_eq!(
        signals::consume(&path),
        RemoteMessage::Visibility(Visibility::Show)
    );
    Ok(())
}

#[test]
fn stale_remote_pid_is_removed_and_live_process_is_signalled() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("overlay.pid");
    let signal = dir.path().join("overlay-signal.json");
    fs::write(&path, "999999999")?;
    assert_eq!(
        signals::request(&path, &signal, Remote::Show)
            .err()
            .map(|e| e.to_string())
            .as_deref(),
        Some("Overlay is not running")
    );
    assert!(!path.exists());
    let mut child = Command::new("sleep")
        .arg("10")
        .stdout(Stdio::null())
        .spawn()?;
    fs::write(&path, child.id().to_string())?;
    assert_eq!(
        signals::request(&path, &signal, Remote::Quit)?,
        "Overlay quit requested."
    );
    let status = child.wait()?;
    assert!(!status.success());
    Ok(())
}

#[test]
fn live_remote_show_hide_and_toggle_follow_signal_protocol() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("overlay.pid");
    let signal = dir.path().join("overlay-signal.json");
    let mut child = Command::new("sh")
        .args(["-c", "trap '' USR1 USR2; echo ready; exec sleep 10"])
        .stdout(Stdio::piped())
        .spawn()?;
    let mut ready = String::new();
    BufReader::new(child.stdout.take().ok_or("missing child stdout")?).read_line(&mut ready)?;
    assert_eq!(ready.trim(), "ready");
    fs::write(&path, child.id().to_string())?;
    for (remote, expected) in [
        (Remote::Hide, Visibility::Hide),
        (Remote::Show, Visibility::Show),
    ] {
        let name = remote.name();
        assert_eq!(
            signals::request(&path, &signal, remote)?,
            format!("Overlay {name} requested.")
        );
        assert_eq!(
            signals::consume(&signal),
            RemoteMessage::Visibility(expected)
        );
    }
    assert_eq!(
        signals::request(&path, &signal, Remote::Toggle)?,
        "Overlay toggle requested."
    );
    assert!(!signal.exists());
    child.kill()?;
    child.wait()?;
    Ok(())
}

#[test]
fn geometry_uses_bankers_rounding_and_clamp_residual() {
    assert_eq!(
        geometry::clamp_overlay_margins((2.5, 3.5), "bottom-right", (284, 330), None),
        (2.0, 4.0)
    );
    assert_eq!(
        geometry::right_edge_metrics(-8, "bottom-right", 284, None, 4),
        (true, Some(276))
    );
    let residual = geometry::apply_clamped_drag_delta(
        (0.0, 0.0),
        (0.0, 0.0),
        (10.0, 0.0),
        "bottom-right",
        |x, y| (x.max(0.0), y),
    );
    assert_eq!(residual, (10.0, 0.0));
    let residual = geometry::apply_clamped_drag_delta(
        (0.0, 0.0),
        residual,
        (9.0, 0.0),
        "bottom-right",
        |x, y| (x.max(0.0), y),
    );
    assert_eq!(residual, (0.0, 0.0));
}
