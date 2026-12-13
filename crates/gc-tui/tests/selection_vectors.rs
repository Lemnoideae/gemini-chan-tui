//! `selection.mjs` parity and clipboard behavior.
mod common;

use std::{
    collections::BTreeMap,
    ffi::OsStr,
    io::{self, Write},
    time::{Duration, Instant},
};

use common::{int, list, string};
use gc_tui::selection::{
    DEFAULT_OSC52_MAX_BYTES, SelectionRange, build_osc52_sequence, copy_to_clipboard_with,
    extract_selected_text, highlight_row_line, normalize_selection, spawn_clipboard_command,
};
use serde_json::{Value, json};

fn range_json(range: SelectionRange) -> Value {
    json!({
        "startCol": range.start_col, "startRow": range.start_row,
        "endCol": range.end_col, "endRow": range.end_row,
    })
}

#[test]
fn selection_should_match_node() -> anyhow::Result<()> {
    let vectors: Value = serde_json::from_str(include_str!("vectors/selection.json"))?;
    for row in list(&vectors, "normalize")? {
        let a = &row[0];
        let range = normalize_selection(int(&a[0])?, int(&a[1])?, int(&a[2])?, int(&a[3])?);
        assert_eq!(range_json(range), row[1], "{row}");
    }
    for case in list(&vectors, "extract")? {
        let mut rows = BTreeMap::new();
        for row in list(case, "rows")? {
            rows.insert(int::<usize>(&row[0])?, string(&row[1])?.to_owned());
        }
        let range = &case["range"];
        let selection = SelectionRange {
            start_col: int(&range["startCol"])?,
            start_row: int(&range["startRow"])?,
            end_col: int(&range["endCol"])?,
            end_row: int(&range["endRow"])?,
        };
        let out = extract_selected_text(&rows, selection);
        assert_eq!(out, string(&case["out"])?, "{case}");
    }
    for row in list(&vectors, "highlight")? {
        let out = highlight_row_line(string(&row[0])?, int(&row[1])?, int(&row[2])?);
        assert_eq!(out, string(&row[3])?, "{row}");
    }
    for row in list(&vectors, "osc52")? {
        let out = build_osc52_sequence(string(&row[0])?, int(&row[1])?);
        assert_eq!(out, string(&row[2])?, "{}", row[1]);
    }
    Ok(())
}

struct Broken;

impl Write for Broken {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Err(io::ErrorKind::BrokenPipe.into())
    }
}

#[test]
fn empty_text_should_not_be_copied() {
    let mut out = Vec::new();
    let mut spawned = false;
    let copied = copy_to_clipboard_with("", &mut out, Some("wayland-0"), |_| {
        spawned = true;
        Ok(())
    });
    assert!(!copied);
    assert!(!spawned);
    assert_eq!(out, [] as [u8; 0]);
}

#[test]
fn copy_should_write_osc52_and_spawn_only_on_wayland() {
    for (display, expected) in [(None, 0), (Some(""), 0), (Some("wayland-0"), 1)] {
        let mut out = Vec::new();
        let mut spawned = 0;
        let copied = copy_to_clipboard_with("한", &mut out, display, |text| {
            assert_eq!(text, "한");
            spawned += 1;
            Ok(())
        });
        assert!(copied);
        assert_eq!(spawned, expected);
        assert_eq!(
            out,
            build_osc52_sequence("한", DEFAULT_OSC52_MAX_BYTES).into_bytes()
        );
    }
}

#[test]
fn copy_should_survive_output_and_launch_failures() {
    let copied = copy_to_clipboard_with("text", &mut Broken, Some("wayland-0"), |_| {
        Err(io::ErrorKind::NotFound.into())
    });
    assert!(copied);
    let missing = spawn_clipboard_command(
        OsStr::new("/nonexistent/wl-copy"),
        &[],
        "text",
        Duration::from_secs(1),
    );
    assert!(missing.is_err());
}

#[test]
fn child_should_receive_the_text_and_be_reaped() -> anyhow::Result<()> {
    let path = std::env::temp_dir().join(format!("gc-tui-clipboard-{}", std::process::id()));
    let reaper = spawn_clipboard_command(
        OsStr::new("/bin/sh"),
        &[
            OsStr::new("-c"),
            OsStr::new("cat > \"$0\""),
            path.as_os_str(),
        ],
        "복사 text",
        Duration::from_secs(10),
    )?;
    assert!(reaper.join().is_ok());
    let written = std::fs::read_to_string(&path)?;
    std::fs::remove_file(&path)?;
    assert_eq!(written, "복사 text");
    Ok(())
}

#[test]
fn stuck_child_should_be_killed_at_the_deadline() -> anyhow::Result<()> {
    let start = Instant::now();
    // More than a pipe buffer, so the write blocks until the child is killed.
    let reaper = spawn_clipboard_command(
        OsStr::new("/bin/sh"),
        &[OsStr::new("-c"), OsStr::new("exec sleep 30")],
        &"x".repeat(1 << 20),
        Duration::from_millis(100),
    )?;
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(reaper.join().is_ok());
    assert!(start.elapsed() < Duration::from_secs(5));
    Ok(())
}
