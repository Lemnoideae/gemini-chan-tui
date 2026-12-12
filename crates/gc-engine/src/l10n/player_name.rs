//! Korean player-name particles and dialogue templates.

fn ansi_sequence_len(bytes: &[u8]) -> Option<usize> {
    if bytes.first() != Some(&0x1b) {
        return None;
    }
    match bytes.get(1)? {
        b'[' => {
            let mut i = 2;
            while bytes
                .get(i)
                .is_some_and(|b| b.is_ascii_digit() || matches!(b, b';' | b'?'))
            {
                i += 1;
            }
            while bytes.get(i).is_some_and(|b| (0x20..=0x2f).contains(b)) {
                i += 1;
            }
            bytes
                .get(i)
                .filter(|b| (0x40..=0x7e).contains(*b))
                .map(|_| i + 1)
        }
        kind @ (b']' | b'_') => {
            let mut i = 2;
            while i < bytes.len() {
                if *kind == b']' && bytes[i] == 0x07 {
                    return Some(i + 1);
                }
                if bytes[i] == 0x1b && bytes.get(i + 1) == Some(&b'\\') {
                    return Some(i + 2);
                }
                i += 1;
            }
            None
        }
        _ => None,
    }
}

/// Strip terminal escapes and controls, then normalize JavaScript whitespace.
///
/// This is the first stage of name sanitation; it does **not** limit the display width.
#[must_use]
pub fn normalize_name_input(raw: &str, trim_end: bool) -> String {
    let mut plain = String::with_capacity(raw.len());
    let mut rest = raw;
    let mut previous_space = false;
    while !rest.is_empty() {
        if let Some(len) = ansi_sequence_len(rest.as_bytes()) {
            rest = &rest[len..];
            continue;
        }
        let Some(ch) = rest.chars().next() else {
            break;
        };
        rest = &rest[ch.len_utf8()..];
        if matches!(ch, '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}') {
            continue;
        }
        if gc_core::js::is_whitespace(ch) {
            if !previous_space {
                plain.push(' ');
            }
            previous_space = true;
        } else {
            plain.push(ch);
            previous_space = false;
        }
    }
    if trim_end {
        plain.trim_matches(' ').to_owned()
    } else {
        plain.trim_start_matches(' ').to_owned()
    }
}

/// Sanitize a player name and limit its display width to 16 columns.
///
/// When `trim_end` is false trailing spaces are retained for interactive editing.
#[must_use]
pub fn sanitize_player_name(raw: &str, trim_end: bool) -> String {
    let normalized = normalize_name_input(raw, trim_end);
    let mut out = String::new();
    let mut width = 0_usize;
    for cluster in super::name_width::graphemes(&normalized) {
        let cluster_width = super::name_width::grapheme_width(cluster);
        if width + cluster_width > 16 {
            break;
        }
        width += cluster_width;
        out.push_str(cluster);
    }
    if trim_end {
        out.trim_end_matches(' ').to_owned()
    } else {
        out
    }
}

/// Format dialogue after sanitizing the player name.
#[must_use]
pub fn format_player_dialogue(template: &str, raw_name: &str) -> String {
    format_sanitized_dialogue(template, &sanitize_player_name(raw_name, true))
}

/// Whether the last Korean, ASCII letter or digit has a final consonant sound.
#[must_use]
pub fn has_batchim(word: &str) -> bool {
    for ch in word.chars().rev() {
        let cp = u32::from(ch);
        if (0xac00..=0xd7a3).contains(&cp) {
            return (cp - 0xac00) % 28 != 0;
        }
        if ch.is_ascii_digit() {
            return "013678".contains(ch);
        }
        if ch.is_ascii_alphabetic() {
            return "lmn".contains(ch.to_ascii_lowercase());
        }
    }
    false
}

/// Append the correct side of a slash-separated Korean particle pair.
#[must_use]
pub fn resolve_korean_josa(name: &str, spec: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    let Some((with, tail)) = spec.split_once('/') else {
        return name.to_owned();
    };
    let without = tail.split('/').next().unwrap_or_default();
    format!("{name}{}", if has_batchim(name) { with } else { without })
}

fn conditionals(text: &str, has_name: bool) -> String {
    const MARKER: &str = "{?name:";
    let mut current = text.to_owned();
    for _ in 0..5 {
        let mut output = String::new();
        let mut rest = current.as_str();
        let mut changed = false;
        while let Some(start) = rest.find(MARKER) {
            output.push_str(&rest[..start]);
            let body = &rest[start + MARKER.len()..];
            let mut depth = 0_usize;
            let mut separator = None;
            let mut end = None;
            for (i, ch) in body.char_indices() {
                match ch {
                    '{' => depth += 1,
                    '}' if depth == 0 => {
                        end = Some(i);
                        break;
                    }
                    '}' => depth -= 1,
                    '|' if depth == 0 && separator.is_none() => separator = Some(i),
                    _ => {}
                }
            }
            let Some(end) = end else {
                output.push_str(&rest[start..]);
                rest = "";
                break;
            };
            let chosen = if has_name {
                &body[..separator.unwrap_or(end)]
            } else {
                separator.map_or("", |pos| &body[pos + 1..end])
            };
            output.push_str(chosen);
            rest = &body[end + 1..];
            changed = true;
        }
        output.push_str(rest);
        current = output;
        if !changed {
            break;
        }
    }
    current
}

/// Format dialogue using an already sanitized player name.
///
/// The caller must apply the player-name sanitization and width limit first.
#[must_use]
pub fn format_sanitized_dialogue(template: &str, name: &str) -> String {
    let resolved = conditionals(template, !name.is_empty());
    let mut output = String::new();
    let mut rest = resolved.as_str();
    while let Some(start) = rest.find("{name") {
        output.push_str(&rest[..start]);
        rest = &rest[start..];
        if let Some(tail) = rest.strip_prefix("{name}") {
            output.push_str(name);
            rest = tail;
        } else if let Some(tail) = rest.strip_prefix("{name:") {
            if let Some(end) = tail.find('}').filter(|end| *end > 0) {
                output.push_str(&resolve_korean_josa(name, &tail[..end]));
                rest = &tail[end + 1..];
            } else {
                output.push('{');
                rest = &rest[1..];
            }
        } else {
            output.push('{');
            rest = &rest[1..];
        }
    }
    output.push_str(rest);
    let mut collapsed = String::with_capacity(output.len());
    let mut space = false;
    for ch in output.chars() {
        if ch != ' ' || !space {
            collapsed.push(ch);
        }
        space = ch == ' ';
    }
    gc_core::js::trim(&collapsed).to_owned()
}
