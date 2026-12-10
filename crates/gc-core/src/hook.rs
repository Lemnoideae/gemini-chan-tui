//! The hook hint builder, ported from `bin/tui-hook.mjs` (P2 plan §3.1).
//!
//! [`build_hint`] reproduces `buildHint`, so that [`crate::json::to_js_string`] of its result
//! matches `JSON.stringify` of the JavaScript result byte for byte, except for the differences of
//! [`crate::json`] (parsing) and [`crate::js`] (U+FFFD for a lone surrogate, as when the previous
//! `conversations` is a string with characters outside the BMP) and one of its own: when 64 or more
//! conversations are sorted and some `updatedAt` converts to `NaN`, V8's merge phase of
//! `Array.prototype.sort` is not reproduced (see `sort_by_updated_at`).

use std::borrow::Cow;

use serde_json::{Map, Value};

use crate::classify::classify_tool_call;
use crate::js::{self, Prop, TypeError, posix_normalize};

/// Events that update the hint; any other event leaves it alone.
const EVENTS: [&str; 6] = [
    "PreToolUse",
    "PostToolUse",
    "PreInvocation",
    "PostInvocation",
    "SessionStart",
    "Stop",
];

/// Conversations kept besides the active one.
const KEPT: usize = 15;

/// `tasksPathFromTranscript`: the `tasks` directory next to the `logs` directory of an Antigravity
/// transcript, or `None` when `value` is not an absolute transcript path.
///
/// JS pattern, applied after `path.posix.normalize`:
/// `/^(.*\/\.system_generated)\/logs\/transcript[^/]*\.jsonl$/`.
#[must_use]
pub fn tasks_path_from_transcript(value: Option<&Value>) -> Option<String> {
    let path = value
        .and_then(Value::as_str)
        .filter(|s| s.starts_with('/'))?;
    let path = posix_normalize(path);
    // `[^/]*` cannot cross a separator, so the file name is the last segment.
    let (dir, name) = path.rsplit_once('/')?;
    let dir = dir.strip_suffix("/logs")?;
    #[expect(
        clippy::case_sensitive_file_extension_comparisons,
        reason = "the JavaScript pattern is case-sensitive"
    )]
    let matches_name = name.starts_with("transcript") && name.ends_with(".jsonl");
    // `.*` stops at line terminators; the rest of the prefix is fixed ASCII.
    let matches_dir = dir.ends_with("/.system_generated") && !dir.contains(js::is_line_terminator);
    (matches_name && matches_dir).then(|| format!("{dir}/tasks"))
}

/// `buildHint(payload, previous, now)`: the next hint file, or `None` when the payload does not
/// identify a conversation or names an event the hint ignores.
///
/// `previous` is the parsed hint file (`None` when missing or invalid, as `readJson` returns
/// `null`).
///
/// # Errors
///
/// [`TypeError`] where JavaScript throws: a `null` payload, and an `updatedAt` that cannot be
/// converted to a number (see [`js::to_number`]) when the conversations to sort number two or more.
/// The hook script catches it and leaves the file alone.
pub fn build_hint(
    payload: &Value,
    previous: Option<&Value>,
    now_ms: f64,
) -> Result<Option<Value>, TypeError> {
    if payload.is_null() {
        return Err(TypeError);
    }
    let Some(id) = valid_id(&coalesce(js::get(payload, "conversationId"), || {
        js::get(payload, "conversation_id")
    })) else {
        return Ok(None);
    };
    let event = match coalesce(js::get(payload, "hookEventName"), || {
        js::get(payload, "hook_event_name")
    }) {
        Prop::Value(Value::String(s)) => s.as_str(),
        _ => "",
    };
    if !EVENTS.contains(&event) {
        return Ok(None);
    }
    let conversations = previous.map_or(Prop::Undefined, |p| js::get(p, "conversations"));
    let old = Some(conversations.get(id)).filter(Prop::truthy);
    let old_get = |key: &str| old.as_ref().map_or(Prop::Undefined, |o| o.get(key));
    let now = number(now_ms);
    let transcript = coalesce(js::get(payload, "transcriptPath"), || {
        js::get(payload, "transcript_path")
    });
    let tasks_dir_hint = tasks_path_from_transcript(transcript.value())
        .map(Value::String)
        .or_else(|| {
            Some(old_get("tasksDirHint"))
                .filter(Prop::truthy)
                .map(|p| to_value(&p))
        })
        .unwrap_or(Value::Null);

    let mut entry = Map::new();
    entry.insert("event".into(), event.into());
    entry.insert("tool".into(), nullish(old_get("tool")));
    entry.insert("phase".into(), nullish(old_get("phase")));
    entry.insert("category".into(), nullish(old_get("category")));
    entry.insert("updatedAt".into(), now.clone());
    entry.insert("fullyIdle".into(), Value::Null);
    entry.insert(
        "backgroundTasksActive".into(),
        (old_get("backgroundTasksActive") == Prop::Value(&Value::Bool(true))).into(),
    );
    entry.insert(
        "backgroundStartedAt".into(),
        nullish(old_get("backgroundStartedAt")),
    );
    entry.insert("tasksDirHint".into(), tasks_dir_hint);
    apply_event(&mut entry, event, payload, &now);

    let mut kept = sort_by_updated_at(
        entries(&conversations)
            .into_iter()
            .filter(|(key, _)| key != id)
            .collect(),
    )?;
    kept.truncate(KEPT);
    let mut list: Map<String, Value> = kept
        .into_iter()
        .map(|(key, value)| (key.into_owned(), value.into_owned()))
        .collect();
    list.insert(id.to_owned(), Value::Object(entry));

    let mut hint = Map::new();
    hint.insert("version".into(), 1.into());
    hint.insert("activeConversationId".into(), id.into());
    hint.insert("updatedAt".into(), now);
    hint.insert("conversations".into(), Value::Object(list));
    Ok(Some(Value::Object(hint)))
}

/// The `Object.assign` calls for `event`; they replace values of existing keys only, so the key
/// order of `entry` stays as built.
fn apply_event(entry: &mut Map<String, Value>, event: &str, payload: &Value, now: &Value) {
    let mut set = |key: &str, value: Value| {
        entry.insert(key.into(), value);
    };
    match event {
        "PreToolUse" | "PostToolUse" => {
            let call = js::get(payload, "toolCall");
            let name = coalesce(call.get("name"), || js::get(payload, "tool_name"));
            let args = coalesce(call.get("args"), || {
                coalesce(call.get("arguments"), || {
                    coalesce(call.get("input"), || js::get(payload, "tool_input"))
                })
            });
            let class = classify_tool_call(name.value(), args.value());
            set("tool", class.tool.into());
            set("phase", class.phase.into());
            set("category", class.category.into());
        }
        "PreInvocation" if is_zero(&js::get(payload, "invocationNum")) => {
            set("phase", "thinking".into());
            set("category", "thinking".into());
            set("backgroundTasksActive", false.into());
            set("backgroundStartedAt", Value::Null);
        }
        "SessionStart" => {
            set("tool", Value::Null);
            set("phase", Value::Null);
            set("category", Value::Null);
            set("backgroundTasksActive", false.into());
            set("backgroundStartedAt", Value::Null);
        }
        "Stop" => {
            let busy = js::get(payload, "fullyIdle") == Prop::Value(&Value::Bool(false));
            set("fullyIdle", (!busy).into());
            set("backgroundTasksActive", busy.into());
            if busy {
                set("backgroundStartedAt", now.clone());
                set("phase", "running".into());
                set("category", "background-tasks".into());
            } else {
                set("backgroundStartedAt", Value::Null);
                set("phase", Value::Null);
                set("category", Value::Null);
            }
        }
        _ => {}
    }
}

/// `typeof id === 'string' && /^[a-zA-Z0-9_-]{1,128}$/.test(id)`, minus the prototype names.
fn valid_id<'a>(id: &Prop<'a>) -> Option<&'a str> {
    let Prop::Value(value) = id else {
        return None;
    };
    let Value::String(id) = *value else {
        return None;
    };
    let shape = (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    (shape && !["__proto__", "constructor", "prototype"].contains(&id.as_str()))
        .then_some(id.as_str())
}

/// `a ?? b`.
fn coalesce<'a>(a: Prop<'a>, b: impl FnOnce() -> Prop<'a>) -> Prop<'a> {
    match a {
        Prop::Undefined | Prop::Value(Value::Null) => b(),
        _ => a,
    }
}

/// `prop ?? null`, as stored in the entry.
fn nullish(prop: Prop<'_>) -> Value {
    match prop {
        Prop::Undefined => Value::Null,
        other => to_value(&other),
    }
}

/// The JSON value of a property read. The keys this module reads are never inherited built-ins,
/// string units or lengths, which would need their own conversion; they map to what
/// `JSON.stringify` would write for them.
fn to_value(prop: &Prop<'_>) -> Value {
    match prop {
        Prop::Value(value) => (*value).clone(),
        Prop::Unit(unit) => Value::String(unit.to_string()),
        Prop::Length(n) => (*n).into(),
        Prop::Undefined | Prop::Builtin => Value::Null,
    }
}

/// `prop === 0` (`-0` included).
fn is_zero(prop: &Prop<'_>) -> bool {
    matches!(prop, Prop::Value(Value::Number(n)) if n.as_f64() == Some(0.0))
}

fn number(x: f64) -> Value {
    serde_json::Number::from_f64(x).map_or(Value::Null, Value::Number)
}

type Entry<'a> = (Cow<'a, str>, Cow<'a, Value>);

/// `Object.entries(prop || {})`.
fn entries<'a>(prop: &Prop<'a>) -> Vec<Entry<'a>> {
    match prop {
        Prop::Value(value) if js::truthy(value) => js::entries(value),
        Prop::Unit(unit) => vec![(
            Cow::Borrowed("0"),
            Cow::Owned(Value::String(unit.to_string())),
        )],
        _ => Vec::new(),
    }
}

/// `entries.sort((a, b) => Number(b[1]?.updatedAt || 0) - Number(a[1]?.updatedAt || 0))`.
///
/// Fewer than 64 entries are sorted exactly as V8's `TimSort` does (one natural run, then binary
/// insertion), which matters when a key is `NaN`: the comparator then reports it equal to
/// everything and the result depends on the algorithm. From 64 entries on, V8 also merges runs;
/// that phase is not ported, and `NaN` keys sort as `0` there.
fn sort_by_updated_at(entries: Vec<Entry<'_>>) -> Result<Vec<Entry<'_>>, TypeError> {
    if entries.len() < 2 {
        // No comparison runs, so no conversion can throw.
        return Ok(entries);
    }
    let keys = entries
        .iter()
        .map(|(_, value)| updated_at(value))
        .collect::<Result<Vec<f64>, TypeError>>()?;
    let mut order: Vec<usize> = (0..entries.len()).collect();
    if entries.len() < 64 {
        v8_short_sort(&mut order, |a, b| keys[b] - keys[a]);
    } else {
        let key = |i: usize| if keys[i].is_nan() { 0.0 } else { keys[i] + 0.0 };
        order.sort_by(|&a, &b| key(b).total_cmp(&key(a)));
    }
    let mut slots: Vec<Option<Entry<'_>>> = entries.into_iter().map(Some).collect();
    Ok(order.into_iter().filter_map(|i| slots[i].take()).collect())
}

/// `Number(value?.updatedAt || 0)`.
fn updated_at(value: &Value) -> Result<f64, TypeError> {
    match js::get(value, "updatedAt") {
        prop if !prop.truthy() => Ok(0.0),
        Prop::Value(value) => js::to_number(value),
        Prop::Unit(unit) => Ok(js::string_to_number(&unit.to_string())),
        Prop::Length(n) => js::to_number(&Value::from(n)),
        Prop::Undefined | Prop::Builtin => Ok(f64::NAN),
    }
}

/// V8's `Array.prototype.sort` for an array shorter than 64 (Node v26): up to 7 elements, binary
/// insertion from the second element; from 8, one natural run (`CountAndMakeRun`, reversed when
/// strictly descending) then binary insertion of the rest. `compare` returns `comparefn(a, b)`;
/// `NaN` counts as `0`. Inferred from the comparison sequences Node v26 makes and pinned by the
/// random lists with `NaN` keys in the hook vectors.
fn v8_short_sort(work: &mut [usize], mut compare: impl FnMut(usize, usize) -> f64) {
    let mut order = |a: usize, b: usize| {
        let v = compare(a, b);
        if v.is_nan() { 0.0 } else { v }
    };
    let high = work.len();
    let mut run = 1;
    if high > 7 {
        // CountAndMakeRun(0, high).
        run = 2;
        let descending = order(work[1], work[0]) < 0.0;
        let mut previous = work[1];
        for &current in &work[2..] {
            let o = order(current, previous);
            if (descending && o >= 0.0) || (!descending && o < 0.0) {
                break;
            }
            previous = current;
            run += 1;
        }
        if descending {
            work[..run].reverse();
        }
    }
    // BinaryInsertionSort(0, run, high).
    for start in run..high {
        let pivot = work[start];
        let (mut left, mut right) = (0, start);
        while left < right {
            let mid = left + ((right - left) >> 1);
            if order(pivot, work[mid]) < 0.0 {
                right = mid;
            } else {
                left = mid + 1;
            }
        }
        work.copy_within(left..start, left + 1);
        work[left] = pivot;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn transcript_path_should_map_to_tasks_dir() {
        let path = |s: &str| tasks_path_from_transcript(Some(&json!(s)));
        assert_eq!(
            path("/a/.system_generated/logs/transcript-1.jsonl").as_deref(),
            Some("/a/.system_generated/tasks")
        );
        assert_eq!(
            path("/a/b/../.system_generated/logs/transcript.jsonl").as_deref(),
            Some("/a/.system_generated/tasks")
        );
        assert_eq!(path("a/.system_generated/logs/transcript.jsonl"), None);
        assert_eq!(path("/a\n/.system_generated/logs/transcript.jsonl"), None);
        assert_eq!(
            path("/a/.system_generated/logs/transcript\n.jsonl").as_deref(),
            Some("/a/.system_generated/tasks")
        );
    }

    #[test]
    fn long_lists_should_sort_nan_keys_as_zero() {
        // The documented difference: V8's merge phase is not ported, so from 64 entries a `NaN`
        // key sorts as `0` (here before every `-1`) instead of where V8 would leave it.
        let mut values = vec![json!({"updatedAt": "x"})];
        values.extend((1..64).map(|_| json!({"updatedAt": -1})));
        let entries: Vec<Entry<'_>> = values
            .iter()
            .enumerate()
            .map(|(i, v)| (Cow::Owned(format!("k{i}")), Cow::Borrowed(v)))
            .collect();
        let keys: Vec<String> = sort_by_updated_at(entries)
            .unwrap()
            .into_iter()
            .take(2)
            .map(|(key, _)| key.into_owned())
            .collect();
        assert_eq!(keys, ["k0", "k1"]);
    }

    #[test]
    fn null_payload_should_throw() {
        assert_eq!(build_hint(&Value::Null, None, 1.0), Err(TypeError));
    }
}
