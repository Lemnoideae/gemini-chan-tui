//! Screen text selection and clipboard (`src/selection.mjs`).

use std::{
    collections::BTreeMap,
    ffi::OsStr,
    io::{self, Write},
    process::{Command, Stdio},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use crate::text::{grapheme_width, split_graphemes};

/// Largest text, in UTF-8 bytes, sent through OSC 52.
pub const DEFAULT_OSC52_MAX_BYTES: usize = 8192;

/// Lifetime cap of the `wl-copy` child.
const CLIPBOARD_TIMEOUT: Duration = Duration::from_secs(1);

/// An ordered selection in 1-based cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectionRange {
    /// Column on the first row.
    pub start_col: usize,
    /// First row.
    pub start_row: usize,
    /// Column on the last row, inclusive.
    pub end_col: usize,
    /// Last row.
    pub end_row: usize,
}

fn column(value: i64) -> usize {
    usize::try_from(value.max(1)).unwrap_or(usize::MAX)
}

/// Clamp coordinates to 1 and order the two ends in reading order.
#[must_use]
pub fn normalize_selection(
    start_col: i64,
    start_row: i64,
    end_col: i64,
    end_row: i64,
) -> SelectionRange {
    let start = (column(start_row), column(start_col));
    let end = (column(end_row), column(end_col));
    let (start, end) = if start > end {
        (end, start)
    } else {
        (start, end)
    };
    SelectionRange {
        start_col: start.1,
        start_row: start.0,
        end_col: end.1,
        end_row: end.0,
    }
}

/// Each grapheme with its first and last column.
fn grapheme_columns(text: &str) -> Vec<(&str, usize, usize)> {
    let mut col = 1_usize;
    split_graphemes(text)
        .into_iter()
        .map(|grapheme| {
            let width = grapheme_width(grapheme);
            let (start, end) = if width > 0 {
                (col, col + width - 1)
            } else {
                let start = col.saturating_sub(1).max(1);
                (start, start)
            };
            col += width;
            (grapheme, start, end)
        })
        .collect()
}

/// The selected text of the recorded rows, with trailing blanks removed per line.
#[must_use]
pub fn extract_selected_text(rows: &BTreeMap<usize, String>, selection: SelectionRange) -> String {
    let signed = |value: usize| i64::try_from(value).unwrap_or(i64::MAX);
    let range = normalize_selection(
        signed(selection.start_col),
        signed(selection.start_row),
        signed(selection.end_col),
        signed(selection.end_row),
    );
    rows.range(range.start_row..=range.end_row)
        .map(|(&row, text)| {
            let start = if row == range.start_row {
                range.start_col
            } else {
                1
            };
            let end = if row == range.end_row {
                range.end_col
            } else {
                usize::MAX
            };
            let line: String = grapheme_columns(text)
                .into_iter()
                .filter(|&(_, first, last)| last >= start && first <= end)
                .map(|(grapheme, _, _)| grapheme)
                .collect();
            line.trim_end_matches([' ', '\t']).to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Show the columns between `start_col` and `end_col` in reverse video.
#[must_use]
pub fn highlight_row_line(plain_text: &str, start_col: usize, end_col: usize) -> String {
    let (start_col, end_col) = (start_col.max(1), end_col.max(1));
    let (start_col, end_col) = (start_col.min(end_col), start_col.max(end_col));
    let (mut before, mut selected, mut after) = (String::new(), String::new(), String::new());
    for (grapheme, first, last) in grapheme_columns(plain_text) {
        if last < start_col {
            before.push_str(grapheme);
        } else if first > end_col {
            after.push_str(grapheme);
        } else {
            selected.push_str(grapheme);
        }
    }
    if selected.is_empty() {
        plain_text.to_owned()
    } else {
        format!("{before}\x1b[7m{selected}\x1b[27m{after}")
    }
}

/// Standard padded base64 (RFC 4648).
pub(crate) fn encode_base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let mut group = [0_u8; 3];
        group[..chunk.len()].copy_from_slice(chunk);
        let value = u32::from_be_bytes([0, group[0], group[1], group[2]]);
        for index in 0..4 {
            if index <= chunk.len() {
                let digit = (value >> (18 - 6 * index)) & 63;
                out.push(char::from(ALPHABET[digit as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The OSC 52 clipboard write for at most `max_bytes` of `text`, cut at a character boundary.
#[must_use]
pub fn build_osc52_sequence(text: &str, max_bytes: usize) -> String {
    let mut cut = text.len().min(max_bytes);
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("\x1b]52;c;{}\x07", encode_base64(&text.as_bytes()[..cut]))
}

/// Run `program`, feed it `text` and kill it after `timeout`.
///
/// Returns at once; the returned thread ends after the child has been reaped.
///
/// # Errors
/// Returns an error if the program or a helper thread cannot be started.
pub fn spawn_clipboard_command(
    program: &OsStr,
    args: &[&OsStr],
    text: &str,
    timeout: Duration,
) -> io::Result<JoinHandle<()>> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let stdin = child.stdin.take();
    let text = text.to_owned();
    // Writing can block on a child that does not read, so the deadline runs separately.
    let writer = thread::Builder::new().spawn(move || {
        if let Some(mut stdin) = stdin {
            let _ = stdin.write_all(text.as_bytes());
        }
    });
    if let Err(error) = writer {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    thread::Builder::new().spawn(move || {
        let deadline = Instant::now() + timeout;
        while matches!(child.try_wait(), Ok(None)) {
            if Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
    })
}

/// [`copy_to_clipboard`] with the terminal, display and process launch injected.
///
/// Returns false only for empty text; output and launch failures are ignored.
pub fn copy_to_clipboard_with(
    text: &str,
    terminal: &mut dyn Write,
    wayland_display: Option<&str>,
    spawn: impl FnOnce(&str) -> io::Result<()>,
) -> bool {
    if text.is_empty() {
        return false;
    }
    let sequence = build_osc52_sequence(text, DEFAULT_OSC52_MAX_BYTES);
    let _ = terminal
        .write_all(sequence.as_bytes())
        .and_then(|()| terminal.flush());
    if wayland_display.is_some_and(|display| !display.is_empty()) {
        let _ = spawn(text);
    }
    true
}

/// Copy through OSC 52 and, on Wayland, `wl-copy`. False only for empty text.
#[must_use]
pub fn copy_to_clipboard(text: &str) -> bool {
    let display = std::env::var_os("WAYLAND_DISPLAY");
    let display = display.as_ref().map(|value| value.to_string_lossy());
    copy_to_clipboard_with(text, &mut io::stdout(), display.as_deref(), |text| {
        spawn_clipboard_command(OsStr::new("wl-copy"), &[], text, CLIPBOARD_TIMEOUT).map(drop)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_should_match_rfc_4648_vectors() {
        for (input, expected) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(encode_base64(input.as_bytes()), expected);
        }
    }
}
