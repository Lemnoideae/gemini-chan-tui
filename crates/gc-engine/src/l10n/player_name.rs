//! Korean player-name particles and dialogue templates.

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
