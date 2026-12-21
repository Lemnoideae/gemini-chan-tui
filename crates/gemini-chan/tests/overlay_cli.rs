//! `gemini-chan overlay` argument handling, preflight and remote control. No case
//! reaches a compositor.

use serde_json::json;
use std::{
    error::Error,
    fs, io,
    os::unix::{fs::symlink, process::ExitStatusExt as _},
    path::{Path, PathBuf},
    process::{Child, Command, Output},
    thread,
};

type TestResult = Result<(), Box<dyn Error>>;

const BINARY: &str = env!("CARGO_BIN_EXE_gemini-chan");
const SIGNAL_TERM: i32 = 15;
const SIGNAL_USR1: i32 = 10;
const SIGNAL_USR2: i32 = 12;

fn overlay(home: &Path, args: &[&str], env: &[(&str, &Path)]) -> io::Result<Output> {
    let mut command = Command::new(BINARY);
    command
        .arg("overlay")
        .args(args)
        .env_clear()
        .env("HOME", home);
    command
        .envs(env.iter().map(|(key, value)| (key, value)))
        .output()
}

fn pid_file(home: &Path) -> PathBuf {
    home.join(".antigravity-gemini-chan/overlay.pid")
}

fn write_pid(home: &Path, pid: u32) -> io::Result<()> {
    fs::create_dir_all(home.join(".antigravity-gemini-chan"))?;
    fs::write(pid_file(home), format!("{pid}\n"))
}

fn sleeper() -> io::Result<Child> {
    Command::new("sleep").arg("30").spawn()
}

#[test]
fn help_through_the_subcommand_and_the_link() -> TestResult {
    let home = tempfile::tempdir()?;
    let link = home.path().join("gemini-chan-overlay");
    symlink(BINARY, &link)?;
    let linked = |arg: &str| {
        Command::new(&link)
            .arg(arg)
            .env_clear()
            .env("HOME", home.path())
            .output()
    };
    for output in [
        overlay(home.path(), &["-h"], &[])?,
        overlay(home.path(), &["--help"], &[])?,
        linked("-h")?,
        linked("--help")?,
    ] {
        assert_eq!(output.status.code(), Some(0));
        let text = String::from_utf8(output.stdout)?;
        assert!(text.starts_with("gemini-chan-overlay — Wayland floating companion"));
        for flag in [
            "--menu-mode",
            "--monitor <auto|NAME>",
            "--list-monitors",
            "--set-monitor <auto|NAME>",
            "--next-monitor",
            "--toggle | --show | --hide | --quit",
            "--always-show",
        ] {
            assert!(text.contains(flag), "{flag}");
        }
    }
    // The link takes overlay options directly.
    assert_eq!(linked("--bogus")?.status.code(), Some(2));
    Ok(())
}

#[test]
fn argument_errors_keep_their_exit_codes_and_create_no_pid_file() -> TestResult {
    let home = tempfile::tempdir()?;
    for (args, code, message) in [
        (&["--bogus"][..], 2, "Invalid option: --bogus"),
        (&["--size", "10"], 1, "Invalid value for --size"),
        (&["--anchor", "bad"], 1, "Invalid anchor"),
        (&["--shadow", "bad"], 1, "Invalid shadow"),
        // Same message family and code as the legacy `--ctx-ring bad`.
        (&["--menu-mode", "bad"], 2, "Invalid option: --menu-mode"),
        (&["--skin", "nope"], 2, "Invalid skin"),
        (&["--hide", "--show"], 1, "Choose one remote command"),
        (
            &["--next-monitor", "--show"],
            1,
            "Choose one remote command",
        ),
        (
            &["--set-monitor", "DP-1", "--hide"],
            1,
            "Choose one remote command",
        ),
        (&["--monitor", ""], 2, "Invalid option: --monitor"),
        (&["--monitor", "DP-1\n"], 2, "Invalid option: --monitor"),
        (&["--monitor"], 2, "Invalid option: --monitor"),
        (&["--set-monitor"], 2, "Invalid option: --set-monitor"),
        (&["--set-monitor", " "], 2, "Invalid option: --set-monitor"),
    ] {
        let output = overlay(home.path(), args, &[])?;
        assert_eq!(output.status.code(), Some(code), "{args:?}");
        assert_eq!(
            String::from_utf8(output.stderr)?,
            format!("{message}\n"),
            "{args:?}"
        );
    }
    assert!(!pid_file(home.path()).exists());
    Ok(())
}

#[test]
fn remote_commands_without_an_overlay_fail_and_drop_a_stale_pid() -> TestResult {
    let home = tempfile::tempdir()?;
    let mut finished = Command::new("true").spawn()?;
    finished.wait()?;
    for remote in [
        &["--toggle"][..],
        &["--show"],
        &["--hide"],
        &["--quit"],
        &["--next-monitor"],
        &["--set-monitor", "DP-1"],
    ] {
        for stale in [false, true] {
            if stale {
                write_pid(home.path(), finished.id())?;
            }
            let output = overlay(home.path(), remote, &[])?;
            // Parity with the legacy launcher.
            assert_eq!(output.status.code(), Some(1), "{remote:?}");
            assert_eq!(
                String::from_utf8(output.stderr)?,
                "Overlay is not running\n"
            );
            assert!(!pid_file(home.path()).exists(), "{remote:?}");
        }
    }
    Ok(())
}

#[test]
fn remote_commands_signal_the_running_process() -> TestResult {
    for (remote, signal, mode) in [
        (&["--toggle"][..], SIGNAL_USR1, None),
        (&["--show"], SIGNAL_USR2, Some(json!({"mode":"show"}))),
        (&["--hide"], SIGNAL_USR2, Some(json!({"mode":"hide"}))),
        (&["--quit"], SIGNAL_TERM, None),
        (
            &["--next-monitor"],
            SIGNAL_USR2,
            Some(json!({"mode":"next-monitor"})),
        ),
        (
            &["--set-monitor", "DP-1"],
            SIGNAL_USR2,
            Some(json!({"mode":"set-monitor","monitor":"DP-1"})),
        ),
        (
            &["--set-monitor", "auto"],
            SIGNAL_USR2,
            Some(json!({"mode":"set-monitor","monitor":null})),
        ),
    ] {
        let home = tempfile::tempdir()?;
        let mut target = sleeper()?;
        write_pid(home.path(), target.id())?;
        // Reap concurrently: `--quit` waits for the process to disappear.
        let status = thread::spawn(move || target.wait());
        let output = overlay(home.path(), remote, &[])?;
        assert_eq!(output.status.code(), Some(0), "{remote:?}");
        let status = status.join().map_err(|_| "waiter panicked")??;
        assert_eq!(status.signal(), Some(signal), "{remote:?}");
        let message = home
            .path()
            .join(".antigravity-gemini-chan/overlay-signal.json");
        match mode {
            Some(expected) => {
                let mut written: serde_json::Value =
                    serde_json::from_str(&fs::read_to_string(message)?)?;
                // The timestamp varies; everything else must match.
                assert!(
                    written
                        .as_object_mut()
                        .is_some_and(|m| m.remove("ts").is_some())
                );
                assert_eq!(written, expected, "{remote:?}");
            }
            None => assert!(!message.exists()),
        }
    }
    Ok(())
}

#[test]
fn preflight_failure_exits_1_without_a_pid_file() -> TestResult {
    let home = tempfile::tempdir()?;
    let runtime = tempfile::tempdir()?;
    let missing = Path::new("gc-no-such-display");
    for (env, message) in [
        (&[][..], "WAYLAND_DISPLAY is not set"),
        (
            &[("WAYLAND_DISPLAY", Path::new(""))],
            "WAYLAND_DISPLAY is not set",
        ),
        (
            &[
                ("WAYLAND_DISPLAY", missing),
                ("XDG_RUNTIME_DIR", runtime.path()),
            ],
            "Wayland layer shell unavailable",
        ),
    ] {
        let output = overlay(home.path(), &["--always-show"], env)?;
        assert_eq!(output.status.code(), Some(1), "{env:?}");
        let text = String::from_utf8(output.stderr)?;
        assert!(text.contains(message), "{text}");
        assert!(!pid_file(home.path()).exists());
    }
    Ok(())
}

#[test]
fn list_monitors_runs_before_the_pid_lock_and_needs_a_wayland_session() -> TestResult {
    let home = tempfile::tempdir()?;
    let mut running = sleeper()?;
    write_pid(home.path(), running.id())?;
    let output = overlay(home.path(), &["--list-monitors"], &[]);
    let contents = fs::read_to_string(pid_file(home.path()));
    running.kill()?;
    running.wait()?;
    let output = output?;
    assert_eq!(output.status.code(), Some(1));
    let text = String::from_utf8(output.stderr)?;
    assert!(text.contains("WAYLAND_DISPLAY is not set"), "{text}");
    assert!(!text.contains("already running"), "{text}");
    assert_eq!(output.stdout.len(), 0);
    // The live PID file is left alone.
    assert_eq!(contents?, format!("{}\n", running.id()));
    Ok(())
}

#[test]
fn monitor_overrides_pass_parsing_and_stop_at_the_display_check() -> TestResult {
    let home = tempfile::tempdir()?;
    for value in ["auto", "DP-1", " eDP-1 "] {
        let output = overlay(home.path(), &["--monitor", value], &[])?;
        assert_eq!(output.status.code(), Some(1), "{value}");
        let text = String::from_utf8(output.stderr)?;
        assert!(
            text.contains("WAYLAND_DISPLAY is not set"),
            "{value}: {text}"
        );
    }
    assert!(!pid_file(home.path()).exists());
    Ok(())
}

#[test]
fn a_second_instance_leaves_the_pid_file_alone() -> TestResult {
    let home = tempfile::tempdir()?;
    let mut running = sleeper()?;
    write_pid(home.path(), running.id())?;
    let output = overlay(
        home.path(),
        &[],
        &[("WAYLAND_DISPLAY", Path::new("gc-no-such-display"))],
    );
    let contents = fs::read_to_string(pid_file(home.path()));
    running.kill()?;
    running.wait()?;
    let output = output?;
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8(output.stderr)?.contains("already running"));
    assert_eq!(contents?, format!("{}\n", running.id()));
    Ok(())
}

#[test]
fn remaining_value_checks_match_the_legacy_launcher() -> TestResult {
    let home = tempfile::tempdir()?;
    for (args, code, message) in [
        (&["--ctx-ring", "bad"][..], 2, "Invalid option: --ctx-ring"),
        (&["--quota-ring", "bad"], 2, "Invalid option: --quota-ring"),
        (&["--layer", "bad"], 1, "Invalid layer"),
        (&["--margin-x", "abc"], 1, "Invalid value for --margin-x"),
        (&["--skin", "../bad"], 2, "Invalid skin"),
        // Accepted: it gets past parsing and fails only for want of a display.
        (&["--lang", "zh-TW"], 1, "WAYLAND_DISPLAY is not set"),
    ] {
        let output = overlay(home.path(), args, &[])?;
        assert_eq!(output.status.code(), Some(code), "{args:?}");
        let text = String::from_utf8(output.stderr)?;
        assert!(text.contains(message), "{args:?}: {text}");
    }
    assert!(!pid_file(home.path()).exists());
    Ok(())
}
