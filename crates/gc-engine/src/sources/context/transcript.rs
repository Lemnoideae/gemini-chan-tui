//! Parsing and merging host transcript JSONL files.
use super::safe_integer;
use serde_json::Value;
use std::collections::HashMap;

/// Parse independently valid JSONL rows that have a string `type` field.
#[must_use]
pub fn parse_steps(text: &str) -> Vec<Value> {
    text.split('\n')
        .filter_map(gc_core::json::parse_js_json)
        .filter(|value| value.get("type").is_some_and(Value::is_string))
        .collect()
}
/// Estimate tokens in producer text using the upstream UTF-16 length and punctuation heuristic.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "JavaScript uses floating point for text length and the nonnegative result"
)]
pub fn estimate_text(value: &Value) -> usize {
    let Some(text) = value.as_str().filter(|s| !s.is_empty()) else {
        return 0;
    };
    let len = text.encode_utf16().count();
    let mut count = 0usize;
    let mut punctuation = 0usize;
    for unit in text.encode_utf16().take(2000) {
        count += 1;
        if matches!(unit, 123 | 125 | 91 | 93 | 58 | 34 | 60 | 62 | 92) {
            punctuation += 1;
        }
    }
    let divisor = if (punctuation as f64) / (count as f64) > 0.08 {
        3.45
    } else {
        3.85
    };
    ((len as f64) / divisor).ceil() as usize
}
/// Estimate a transcript row, including media overhead.
#[must_use]
pub fn estimate_step(step: &Value) -> usize {
    let media = step
        .get("media")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    6usize
        .saturating_add(estimate_text(step.get("content").unwrap_or(&Value::Null)))
        .saturating_add(media.saturating_mul(258))
}
fn key(step: &Value) -> String {
    if let Some(index) = step.get("step_index").and_then(safe_integer) {
        return format!("index:{index}");
    }
    let kind = step.get("type").and_then(Value::as_str).unwrap_or_default();
    let created = step
        .get("created_at")
        .filter(|v| !v.is_null())
        .and_then(|v| gc_core::js::to_string(v).ok())
        .unwrap_or_default();
    format!("row:{kind}:{created}:{}", gc_core::json::to_js_string(step))
}
fn is_newer(step: &Value, last: &Value, compact_is_older: bool) -> bool {
    if let (Some(a), Some(b)) = (
        step.get("step_index").and_then(safe_integer),
        last.get("step_index").and_then(safe_integer),
    ) {
        return a > b;
    }
    if let (Some(a), Some(b)) = (
        step.get("created_at").and_then(Value::as_str),
        last.get("created_at").and_then(Value::as_str),
    ) && !a.is_empty()
        && !b.is_empty()
    {
        return a.encode_utf16().cmp(b.encode_utf16()).is_gt();
    }
    !compact_is_older
}
/// Merge full and compact transcript steps, preserving the upstream anchor and tail rules.
///
/// Steps are expected to come from [`parse_steps`]; producer timestamps are strings.
#[must_use]
pub fn merge_steps(full: &[Value], compact: &[Value], compact_is_older: bool) -> Vec<Value> {
    if full.is_empty() {
        return compact.to_vec();
    }
    if compact.is_empty() {
        return full.to_vec();
    }
    let positions: HashMap<_, _> = full.iter().enumerate().map(|(i, s)| (key(s), i)).collect();
    let anchor = compact
        .iter()
        .rposition(|s| positions.contains_key(&key(s)));
    let Some(last) = full.last() else {
        return compact.to_vec();
    };
    let tail: Vec<Value> = compact
        .iter()
        .skip(anchor.map_or(0, |index| index + 1))
        .filter(|step| is_newer(step, last, compact_is_older))
        .cloned()
        .collect();
    if let Some(index) = anchor
        && positions.get(&key(&compact[index])) == Some(&(full.len() - 1))
        && !compact_is_older
    {
        let mut result = full[..full.len() - 1].to_vec();
        let mut merged = last.clone();
        if let (Some(target), Some(source)) = (merged.as_object_mut(), compact[index].as_object()) {
            target.extend(source.clone());
        }
        result.push(merged);
        result.extend(tail);
        return result;
    }
    if tail.is_empty() {
        full.to_vec()
    } else {
        let mut result = full.to_vec();
        result.extend(tail);
        result
    }
}
