//! Display width, truncation and wrapping (`src/text.mjs`).

use gc_engine::l10n::name_width;

/// Whitespace as matched by the JavaScript `\s` class.
fn is_js_space(ch: char) -> bool {
    ch == '\u{feff}' || (ch.is_whitespace() && ch != '\u{85}')
}

/// Byte length of the CSI, APC or OSC sequence that starts `text`, if there is a complete one.
fn escape_len(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    if bytes.first() != Some(&0x1b) {
        return None;
    }
    match bytes.get(1)? {
        b'[' => {
            let mut end = 2;
            while bytes
                .get(end)
                .is_some_and(|b| b.is_ascii_digit() || *b == b';' || *b == b'?')
            {
                end += 1;
            }
            while bytes.get(end).is_some_and(|b| (b' '..=b'/').contains(b)) {
                end += 1;
            }
            bytes
                .get(end)
                .is_some_and(|b| (b'@'..=b'~').contains(b))
                .then_some(end + 1)
        }
        b'_' => text[2..].find("\x1b\\").map(|at| at + 4),
        b']' => {
            let bel = text[2..].find('\x07').map(|at| (at, at + 3));
            let st = text[2..].find("\x1b\\").map(|at| (at, at + 4));
            bel.into_iter().chain(st).min().map(|(_, len)| len)
        }
        _ => None,
    }
}

/// Remove ANSI CSI, APC and OSC escape sequences.
#[must_use]
pub fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\x1b') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some(len) = escape_len(rest) {
            rest = &rest[len..];
        } else {
            out.push('\x1b');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

/// Split into user-perceived grapheme clusters.
#[must_use]
pub fn split_graphemes(text: &str) -> Vec<&str> {
    name_width::graphemes(text).collect()
}

/// Terminal columns of one code point.
#[must_use]
pub fn char_width(ch: char) -> usize {
    name_width::char_width(ch)
}

/// Terminal columns of one grapheme cluster.
#[must_use]
pub fn grapheme_width(segment: &str) -> usize {
    if segment.is_empty() {
        0
    } else {
        name_width::grapheme_width(segment)
    }
}

/// Visible terminal columns, ignoring ANSI escapes.
#[must_use]
pub fn display_width(text: &str) -> usize {
    name_width::display_width(&strip_ansi(text))
}

/// Strip escapes and truncate to at most `max_width` columns, ending in `…` when cut.
#[must_use]
pub fn truncate_display(text: &str, max_width: usize) -> String {
    if max_width == 0 {
        return String::new();
    }
    let clean = strip_ansi(text);
    if display_width(&clean) <= max_width {
        return clean;
    }
    if max_width == 1 {
        return "…".to_owned();
    }
    let mut out = String::new();
    let mut width = 0;
    for segment in name_width::graphemes(&clean) {
        let next = grapheme_width(segment);
        if width + next > max_width - 1 {
            break;
        }
        out.push_str(segment);
        width += next;
    }
    out.push('…');
    out
}

/// Pad on the right to `target_width` visible columns.
#[must_use]
pub fn pad_right(text: &str, target_width: usize) -> String {
    let padding = target_width.saturating_sub(display_width(text));
    format!("{text}{}", " ".repeat(padding))
}

fn compact_len(text: &str) -> usize {
    let compact: String = text.chars().filter(|c| !is_js_space(*c)).collect();
    name_width::graphemes(&compact).count()
}

struct Wrapper {
    lines: Vec<String>,
    current: String,
    current_width: usize,
    max_lines: usize,
}

impl Wrapper {
    fn full(&self) -> bool {
        self.lines.len() >= self.max_lines
    }

    fn flush(&mut self) {
        self.lines
            .push(self.current.trim_end_matches(is_js_space).to_owned());
        self.current.clear();
        self.current_width = 0;
    }

    fn append(&mut self, piece: &str, width: usize) {
        self.current.push_str(piece);
        self.current_width += width;
    }
}

/// Wrap into at most `max_lines` lines of at most `max_width` (minimum 4) columns.
///
/// Text that does not fit ends the last line with `…`. Zero lines yields one empty line.
#[must_use]
pub fn wrap_text(text: &str, max_width: usize, max_lines: usize) -> Vec<String> {
    let width = max_width.max(4);
    let clean = text
        .split(is_js_space)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if clean.is_empty() || max_lines == 0 {
        return vec![String::new()];
    }
    let mut wrap = Wrapper {
        lines: Vec::new(),
        current: String::new(),
        current_width: 0,
        max_lines,
    };
    for (index, token) in clean.split(' ').enumerate() {
        if index > 0 && !wrap.current.is_empty() && wrap.current_width < width {
            wrap.append(" ", 1);
        }
        let token_width = display_width(token);
        if wrap.current_width + token_width <= width {
            wrap.append(token, token_width);
            continue;
        }
        if token_width <= width {
            if !wrap.current.trim_end_matches(is_js_space).is_empty() {
                wrap.flush();
                if wrap.full() {
                    break;
                }
            }
            // As in JS, a line holding only whitespace is replaced.
            wrap.current.clear();
            wrap.current_width = 0;
            wrap.append(token, token_width);
            continue;
        }
        for segment in name_width::graphemes(token) {
            let next = grapheme_width(segment);
            if wrap.current_width + next > width && !wrap.current.is_empty() {
                wrap.flush();
                if wrap.full() {
                    break;
                }
            }
            wrap.append(segment, next);
        }
        if wrap.full() {
            break;
        }
    }
    let Wrapper {
        mut lines, current, ..
    } = wrap;
    let tail = current.trim_end_matches(is_js_space);
    if lines.len() < max_lines && !tail.is_empty() {
        lines.push(tail.to_owned());
    }
    lines.truncate(max_lines);
    if lines.len() == max_lines
        && compact_len(&lines.concat()) < compact_len(&clean)
        && let Some(last) = lines.last_mut()
        && !last.ends_with('…')
    {
        *last = truncate_display(&format!("{last}…"), width);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}
