//! Pure status-line formatting for `bin/statusline-bridge.mjs`.

use crate::js::{self, Prop, TypeError};
use serde_json::{Map, Value};
use std::fmt::Write as _;

fn finite(prop: &Prop<'_>) -> Option<f64> {
    prop.value()?.as_f64().filter(|n| n.is_finite())
}
fn map_prop<'a>(map: &'a Map<String, Value>, key: &str) -> Prop<'a> {
    map.get(key).map_or(Prop::Undefined, Prop::Value)
}
fn is_nullish(prop: &Prop<'_>) -> bool {
    matches!(prop, Prop::Undefined | Prop::Value(Value::Null))
}
fn prop_string(prop: &Prop<'_>) -> Result<String, TypeError> {
    match prop {
        Prop::Value(value) => js::to_string(value),
        Prop::Unit(c) => Ok(c.to_string()),
        Prop::Length(n) => Ok(n.to_string()),
        Prop::Undefined => Ok("undefined".into()),
        // The keys used by this module cannot yield a built-in as a pose or conversation id.
        Prop::Builtin => Ok("function Object() { [native code] }".into()),
    }
}
fn lookup_session<'a>(sessions: &Prop<'a>, id: &Prop<'a>) -> Result<Prop<'a>, TypeError> {
    if is_nullish(sessions) {
        return Ok(Prop::Undefined);
    }
    Ok(sessions.get(&prop_string(id)?))
}
fn resolve_pose<'a>(
    payload: &'a Map<String, Value>,
    state: Option<&'a Value>,
    now: f64,
) -> Result<Prop<'a>, TypeError> {
    let state = state.map_or(Prop::Undefined, Prop::Value);
    let latest = state.get("latestConversationId");
    let first = map_prop(payload, "conversation_id");
    let second = map_prop(payload, "session_id");
    let conv = if first.truthy() {
        &first
    } else if second.truthy() {
        &second
    } else {
        &latest
    };
    let sessions = state.get("sessions");
    let candidate = if conv.truthy() {
        lookup_session(&sessions, conv)?
    } else {
        Prop::Undefined
    };
    let session = if candidate.truthy() {
        candidate
    } else if latest.truthy() {
        lookup_session(&sessions, &latest)?
    } else {
        Prop::Undefined
    };
    let pose = session.get("state");
    if pose.truthy()
        && finite(&session.get("updatedAt")).is_some_and(|updated| now - updated < 1_800_000.0)
    {
        return Ok(pose);
    }
    let fallback = map_prop(payload, "agent_state");
    if fallback.truthy() {
        Ok(fallback)
    } else {
        Ok(Prop::Undefined)
    }
}
fn compact_count(n: f64) -> String {
    if !n.is_finite() || n < 0.0 {
        return "0".into();
    }
    if n >= 1_000_000.0 {
        return format!("{}M", js::to_fixed(n / 1_000_000.0, 1));
    }
    if n >= 1_000.0 {
        return format!("{}k", js::to_fixed(n / 1_000.0, usize::from(n < 100_000.0)));
    }
    js::number_to_string(js::math_round(n))
}
/// Removes every occurrence of JS `/\x1b\[[0-9;]*m/g`.
fn strip_ansi(input: &str) -> String {
    let mut result = String::with_capacity(input.len());
    let mut at = 0;
    while let Some(found) = input[at..].find('\x1b') {
        let start = at + found;
        result.push_str(&input[at..start]);
        let bytes = input.as_bytes();
        if bytes.get(start + 1) == Some(&b'[') {
            let mut end = start + 2;
            while bytes
                .get(end)
                .is_some_and(|b| b.is_ascii_digit() || *b == b';')
            {
                end += 1;
            }
            if bytes.get(end) == Some(&b'm') {
                at = end + 1;
                continue;
            }
        }
        result.push('\x1b');
        at = start + 1;
    }
    result.push_str(&input[at..]);
    result
}
fn lowest_quota(quota: Option<&Value>) -> Option<(String, f64)> {
    let quota = quota.filter(|q| q.is_object() || q.is_array())?;
    let mut lowest: Option<(String, f64)> = None;
    for (id, entry) in js::entries(quota) {
        if !js::truthy(&entry) || js::get(&entry, "disabled").truthy() {
            continue;
        }
        if let Some(n) = finite(&js::get(&entry, "remaining_fraction"))
            && lowest.as_ref().is_none_or(|(_, old)| n < *old)
        {
            lowest = Some((id.into_owned(), n));
        }
    }
    lowest
}
#[expect(
    clippy::cast_precision_loss,
    reason = "JS compares UTF-16 length as a Number"
)]
fn too_wide(s: &str, width: f64) -> bool {
    (js::utf16_len(s) as f64) > width
}
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "positive finite JS slice end truncates toward zero; Rust saturates enormous values"
)]
fn slice_width(s: &str, width: f64) -> String {
    js::utf16_slice(s, 0, width as usize)
}

/// Formats `payload` against an optional state file at the supplied JavaScript millisecond clock.
///
/// # Errors
/// Returns [`TypeError`] when JavaScript property-key or template-literal conversion throws.
pub fn format_line(
    payload: &Map<String, Value>,
    state: Option<&Value>,
    now_ms: f64,
) -> Result<String, TypeError> {
    let pose = resolve_pose(payload, state, now_ms)?;
    let pose = if matches!(pose, Prop::Undefined) {
        "idle".to_owned()
    } else {
        prop_string(&pose)?
    };
    let ctx = map_prop(payload, "context_window");
    let pct = finite(&ctx.get("used_percentage"));
    let quota = lowest_quota(payload.get("quota"));
    let mut parts = vec![format!(
        "\x1b[38;5;141m✦ Gemini-chan\x1b[0m \x1b[36m[{pose}]\x1b[0m"
    )];
    if let Some(raw_pct) = pct {
        let rounded = js::math_round(raw_pct);
        let mut text = format!("CTX {}%", js::number_to_string(rounded));
        if let Some(size) = finite(&ctx.get("context_window_size")).filter(|s| *s > 0.0) {
            let used = finite(&ctx.get("total_input_tokens")).map_or_else(
                || js::math_round(raw_pct / 100.0 * size),
                |input| input + finite(&ctx.get("total_output_tokens")).unwrap_or(0.0),
            );
            let _ = write!(text, " ({}/{})", compact_count(used), compact_count(size));
        }
        let color = if rounded >= 85.0 {
            "\x1b[31m"
        } else if rounded >= 65.0 {
            "\x1b[33m"
        } else {
            "\x1b[32m"
        };
        parts.push(format!("{color}{text}\x1b[0m"));
    }
    if let Some((id, fraction)) = &quota {
        let rounded = js::math_round(fraction * 100.0);
        let color = if rounded < 25.0 {
            "\x1b[31m"
        } else if rounded < 50.0 {
            "\x1b[33m"
        } else {
            "\x1b[32m"
        };
        parts.push(format!(
            "{color}Quota {}% ({id})\x1b[0m",
            js::number_to_string(rounded)
        ));
    }
    let line = parts.join(" \x1b[90m│\x1b[0m ");
    if let Some(width) = finite(&map_prop(payload, "terminal_width"))
        .filter(|w| *w > 12.0)
        .map(|w| w - 2.0)
        && too_wide(&strip_ansi(&line), width)
    {
        let mut compact = vec![format!("\x1b[38;5;141m✦\x1b[0m \x1b[36m[{pose}]\x1b[0m")];
        if let Some(n) = pct {
            compact.push(format!("CTX {}%", js::number_to_string(js::math_round(n))));
        }
        if let Some((_, n)) = quota {
            compact.push(format!(
                "Q {}%",
                js::number_to_string(js::math_round(n * 100.0))
            ));
        }
        let compact = compact.join(" ");
        let plain = strip_ansi(&compact);
        return Ok(if too_wide(&plain, width) {
            slice_width(&plain, width)
        } else {
            compact
        });
    }
    Ok(line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn format(payload: &Value, state: Option<&Value>, now: f64) -> Result<String, TypeError> {
        format_line(payload.as_object().unwrap(), state, now)
    }
    #[test]
    fn conversions_counts_and_width() {
        assert_eq!(compact_count(1_250_000.0), "1.3M");
        assert_eq!(compact_count(-0.0), "0");
        assert_eq!(
            format(&json!({"agent_state":{"toString": 1}}), None, 1.0),
            Err(TypeError)
        );
        let line = format(
            &json!({"agent_state":"😀😀😀😀😀😀😀😀", "terminal_width":14.9}),
            None,
            1.0,
        )
        .unwrap();
        assert!(line.ends_with('\u{fffd}'), "{line:?}");
        assert_eq!(js::utf16_len(&line), 12);
        assert_eq!(
            strip_ansi("a\u{1b}[31mb\u{1b}[0mc\u{1b}[2Jd"),
            "abc\u{1b}[2Jd"
        );
        let pose = format(&json!({"agent_state":"\u{1b}[31mred\u{1b}[0m"}), None, 1.0).unwrap();
        assert!(strip_ansi(&pose).contains("[red]"));
    }
    #[test]
    fn session_freshness_fallback_and_quota_ties() {
        let state = json!({"latestConversationId":"a", "sessions":{"a":{"state":"busy","updatedAt":2_000_000}}});
        assert!(
            format(&json!({"agent_state":"fallback"}), Some(&state), 1.0)
                .unwrap()
                .contains("[busy]")
        );
        assert!(
            format(
                &json!({"agent_state":"fallback"}),
                Some(&state),
                3_800_000.0
            )
            .unwrap()
            .contains("[fallback]")
        );
        assert!(
            format(&json!({"conversation_id":"missing"}), Some(&state), 1.0)
                .unwrap()
                .contains("[busy]")
        );
        let quota: Value = serde_json::from_str(
            r#"{"10":{"remaining_fraction":0.4},"2":{"remaining_fraction":0.4}}"#,
        )
        .unwrap();
        assert_eq!(lowest_quota(Some(&quota)), Some(("2".to_owned(), 0.4)));
        let bad = json!({"latestConversationId":{"toString":1},"sessions":{}});
        assert_eq!(format(&json!({}), Some(&bad), 0.0), Err(TypeError));
    }
}
