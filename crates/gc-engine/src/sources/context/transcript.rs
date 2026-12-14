//! Parsing and merging host transcript JSONL files.
use super::safe_integer;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// Key of the sentinel object that replaces compacted text with its precomputed estimate.
const ESTIMATE_KEY: &str = "\0gc_internal_est_v1";

/// Key leading the object that replaces a compacted tool call.
const CALL_KEY: &str = "\0gc_call_est_v1";
/// How that object starts once serialized, which is what the ledger estimates.
const CALL_PREFIX: &str = "{\"\\u0000gc_call_est_v1\":";

/// Keys read from a transcript row by this module, the ledger, the summary and model selection.
const RETAINED_KEYS: [&str; 16] = [
    "type",
    "step_index",
    "created_at",
    "model",
    "input_tokens",
    "cache_read_tokens",
    "output_tokens",
    "context_limit",
    "context_window",
    "max_context_tokens",
    "source",
    "tool_name",
    "content",
    "thinking",
    "media",
    "tool_calls",
];

/// Parse independently valid JSONL rows that have a string `type` field.
#[must_use]
pub fn parse_steps(text: &str) -> Vec<Value> {
    text.split('\n')
        .filter_map(gc_core::json::parse_js_json)
        .filter(|value| value.get("type").is_some_and(Value::is_string))
        .collect()
}
/// Drop transcript data that no consumer reads, keeping estimates and summaries identical.
///
/// Rows without a valid `step_index` are returned untouched because merging identifies
/// them by their complete serialization.
pub(crate) fn compact_step(step: Value) -> Value {
    if step.get("step_index").and_then(safe_integer).is_none() {
        return step;
    }
    let Value::Object(map) = step else {
        return step;
    };
    let mut compact = serde_json::Map::new();
    for (key, value) in map {
        if !RETAINED_KEYS.contains(&key.as_str()) {
            continue;
        }
        // Keys stay present even when their value is useless, so that a compact row still
        // overrides the same key of the full row when the two are merged.
        let value = match key.as_str() {
            "content" | "thinking" => match value {
                Value::String(text) => {
                    let mut sentinel = serde_json::Map::new();
                    sentinel.insert(ESTIMATE_KEY.into(), estimate_str(&text).into());
                    Value::Object(sentinel)
                }
                _ => Value::Null,
            },
            "tool_calls" => match value {
                Value::Array(calls) => Value::Array(calls.iter().map(compact_call).collect()),
                other => other,
            },
            "media" => match value {
                Value::Array(items) => Value::Array(vec![Value::Null; items.len()]),
                _ => Value::Null,
            },
            _ => value,
        };
        compact.insert(key, value);
    }
    Value::Object(compact)
}
/// Keep what the ledger reads from a tool call: its name and the estimate of
/// its serialization.
fn compact_call(call: &Value) -> Value {
    let mut compact = serde_json::Map::new();
    // First, so that the serialization starts with the recognisable prefix.
    compact.insert(
        CALL_KEY.into(),
        estimate_str(&gc_core::json::to_js_string(call)).into(),
    );
    if let Some(name) = call.get("name").and_then(Value::as_str) {
        compact.insert("name".into(), name.into());
    }
    Value::Object(compact)
}
/// The estimate carried by a serialized compacted call, if `text` is exactly one.
fn call_estimate(text: &str) -> Option<usize> {
    let rest = text.strip_prefix(CALL_PREFIX)?;
    let digits = rest.find(|c: char| !c.is_ascii_digit())?;
    let (number, tail) = rest.split_at(digits);
    let complete = tail == "}"
        || tail
            .strip_prefix(",\"name\":")
            .and_then(|name| name.strip_suffix('}'))
            .is_some_and(|name| serde_json::from_str::<String>(name).is_ok());
    complete.then(|| number.parse().ok()).flatten()
}

/// Shared storage for the few distinct values of rows' string fields.
pub(crate) type Interner = HashSet<Arc<str>>;

fn intern(interner: &mut Interner, value: &str) -> Arc<str> {
    if let Some(known) = interner.get(value) {
        return Arc::clone(known);
    }
    let fresh: Arc<str> = Arc::from(value);
    interner.insert(Arc::clone(&fresh));
    fresh
}

/// A compacted text field.
#[derive(Debug, Clone, Copy)]
enum Text {
    Absent,
    /// Present without being a string.
    Other,
    Estimate(u32),
}

/// A compacted tool call.
#[derive(Debug, Clone)]
pub(crate) struct Call {
    estimate: u32,
    name: Option<Arc<str>>,
}

/// A compacted row whose fields all have their usual types.
#[derive(Debug, Clone)]
pub(crate) struct Packed {
    step_index: i64,
    input_tokens: Option<u32>,
    cache_read_tokens: Option<u32>,
    output_tokens: Option<u32>,
    content: Text,
    thinking: Text,
    media: Text,
    kind: Arc<str>,
    source: Option<Arc<str>>,
    model: Option<Arc<str>>,
    tool_name: Option<Arc<str>>,
    created_at: Option<Box<str>>,
    calls: Option<Box<[Call]>>,
}

/// A cached transcript row, a fraction of the size of the equivalent [`Value`].
#[derive(Debug, Clone)]
pub(crate) enum ParsedStep {
    Packed(Packed),
    /// A row the fixed fields cannot represent exactly.
    Raw(Box<Value>),
}

impl Packed {
    /// Pack an already compacted row; `None` if anything would be lost.
    fn new(step: &Value, interner: &mut Interner) -> Option<Self> {
        let map = step.as_object()?;
        let mut packed = Self {
            step_index: step.get("step_index")?.as_i64()?,
            input_tokens: None,
            cache_read_tokens: None,
            output_tokens: None,
            content: Text::Absent,
            thinking: Text::Absent,
            media: Text::Absent,
            kind: intern(interner, step.get("type")?.as_str()?),
            source: None,
            model: None,
            tool_name: None,
            created_at: None,
            calls: None,
        };
        let count = |value: &Value| value.as_u64().and_then(|n| u32::try_from(n).ok());
        let text = |value: &Value| match value {
            Value::Null => Some(Text::Other),
            other => count(other.get(ESTIMATE_KEY)?).map(Text::Estimate),
        };
        for (key, value) in map {
            match key.as_str() {
                "step_index" | "type" => {}
                "input_tokens" => packed.input_tokens = Some(count(value)?),
                "cache_read_tokens" => packed.cache_read_tokens = Some(count(value)?),
                "output_tokens" => packed.output_tokens = Some(count(value)?),
                "content" => packed.content = text(value)?,
                "thinking" => packed.thinking = text(value)?,
                "media" => {
                    packed.media = match value {
                        Value::Null => Text::Other,
                        other => Text::Estimate(u32::try_from(other.as_array()?.len()).ok()?),
                    };
                }
                "source" => packed.source = Some(intern(interner, value.as_str()?)),
                "model" => packed.model = Some(intern(interner, value.as_str()?)),
                "tool_name" => packed.tool_name = Some(intern(interner, value.as_str()?)),
                "created_at" => packed.created_at = Some(value.as_str()?.into()),
                "tool_calls" => {
                    let calls = value.as_array()?.iter().map(|call| {
                        Some(Call {
                            estimate: count(call.get(CALL_KEY)?)?,
                            name: call
                                .get("name")
                                .and_then(Value::as_str)
                                .map(|name| intern(interner, name)),
                        })
                    });
                    packed.calls = Some(calls.collect::<Option<_>>()?);
                }
                _ => return None,
            }
        }
        Some(packed)
    }

    fn to_value(&self) -> Value {
        let mut map = serde_json::Map::new();
        let mut put = |key: &str, value: Value| {
            map.insert(key.to_owned(), value);
        };
        put("type", (&*self.kind).into());
        put("step_index", self.step_index.into());
        for (key, value) in [
            ("input_tokens", self.input_tokens),
            ("cache_read_tokens", self.cache_read_tokens),
            ("output_tokens", self.output_tokens),
        ] {
            if let Some(value) = value {
                put(key, value.into());
            }
        }
        for (key, value) in [("content", self.content), ("thinking", self.thinking)] {
            match value {
                Text::Absent => {}
                Text::Other => put(key, Value::Null),
                Text::Estimate(estimate) => {
                    let mut sentinel = serde_json::Map::new();
                    sentinel.insert(ESTIMATE_KEY.into(), estimate.into());
                    put(key, Value::Object(sentinel));
                }
            }
        }
        match self.media {
            Text::Absent => {}
            Text::Other => put("media", Value::Null),
            Text::Estimate(length) => {
                put("media", Value::Array(vec![Value::Null; length as usize]));
            }
        }
        for (key, value) in [
            ("source", &self.source),
            ("model", &self.model),
            ("tool_name", &self.tool_name),
        ] {
            if let Some(value) = value {
                put(key, (&**value).into());
            }
        }
        if let Some(created_at) = &self.created_at {
            put("created_at", (&**created_at).into());
        }
        if let Some(calls) = &self.calls {
            let calls = calls.iter().map(|call| {
                let mut compact = serde_json::Map::new();
                compact.insert(CALL_KEY.into(), call.estimate.into());
                if let Some(name) = &call.name {
                    compact.insert("name".into(), (&**name).into());
                }
                Value::Object(compact)
            });
            put("tool_calls", Value::Array(calls.collect()));
        }
        Value::Object(map)
    }

    /// Heap owned by this row, without the interned strings it shares.
    fn heap_bytes(&self) -> usize {
        // Sixteen bytes of allocator overhead per block.
        let created = self.created_at.as_ref().map_or(0, |s| s.len() + 16);
        let calls = self
            .calls
            .as_ref()
            .map_or(0, |calls| calls.len() * size_of::<Call>() + 16);
        created + calls
    }
}

impl ParsedStep {
    fn new(row: Value, interner: &mut Interner) -> Self {
        let row = compact_step(row);
        Packed::new(&row, interner).map_or_else(|| Self::Raw(Box::new(row)), Self::Packed)
    }

    /// The row as consumers of [`parse_steps`] expect it.
    pub(crate) fn to_value(&self) -> Value {
        match self {
            Self::Packed(packed) => packed.to_value(),
            Self::Raw(value) => (**value).clone(),
        }
    }

    /// Collect the shared strings this row refers to.
    pub(crate) fn interned<'a>(&'a self, shared: &mut HashSet<&'a str>) {
        let Self::Packed(row) = self else {
            return;
        };
        shared.insert(&row.kind);
        let names = row.calls.iter().flatten().map(|call| &call.name);
        for text in [&row.source, &row.model, &row.tool_name]
            .into_iter()
            .chain(names)
            .flatten()
        {
            shared.insert(text);
        }
    }

    /// Heap owned by this row; `raw` measures an unpacked value.
    pub(crate) fn heap_bytes(&self, raw: impl Fn(&Value) -> usize) -> usize {
        match self {
            Self::Packed(packed) => packed.heap_bytes(),
            Self::Raw(value) => size_of::<Value>() + 16 + raw(value),
        }
    }
}

/// Append the rows of `reader` to `steps`, like [`parse_steps`] but without
/// holding the whole transcript in memory.
///
/// Returns how many bytes and rows belong to newline-terminated lines.
pub(crate) fn read_rows<R: std::io::BufRead>(
    reader: &mut R,
    steps: &mut Vec<ParsedStep>,
) -> std::io::Result<(u64, usize)> {
    let mut interner = Interner::new();
    let mut line = Vec::new();
    let mut bytes = 0;
    let mut complete = steps.len();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            return Ok((bytes, complete));
        }
        let terminated = line.ends_with(b"\n");
        let row = line.strip_suffix(b"\n").unwrap_or(&line);
        if let Some(value) = gc_core::json::parse_js_json(&String::from_utf8_lossy(row))
            && value.get("type").is_some_and(Value::is_string)
        {
            steps.push(ParsedStep::new(value, &mut interner));
        }
        if terminated {
            bytes += line.len() as u64;
            complete = steps.len();
        }
    }
}
/// Estimate tokens in producer text using the upstream UTF-16 length and punctuation heuristic.
#[must_use]
pub fn estimate_text(value: &Value) -> usize {
    if let Some(estimate) = value
        .as_object()
        .filter(|map| map.len() == 1)
        .and_then(|map| map.get(ESTIMATE_KEY))
        .and_then(Value::as_u64)
        .and_then(|estimate| usize::try_from(estimate).ok())
    {
        return estimate;
    }
    let Some(text) = value.as_str() else {
        return 0;
    };
    call_estimate(text).unwrap_or_else(|| estimate_str(text))
}
#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "JavaScript uses floating point for text length and the nonnegative result"
)]
fn estimate_str(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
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
    merge_steps_owned(full.to_vec(), compact.to_vec(), compact_is_older)
}
/// [`merge_steps`] without copying the rows it keeps.
pub(crate) fn merge_steps_owned(
    mut full: Vec<Value>,
    compact: Vec<Value>,
    compact_is_older: bool,
) -> Vec<Value> {
    if full.is_empty() {
        return compact;
    }
    if compact.is_empty() {
        return full;
    }
    let positions: HashMap<_, _> = full.iter().enumerate().map(|(i, s)| (key(s), i)).collect();
    let anchor = compact
        .iter()
        .rposition(|s| positions.contains_key(&key(s)));
    let merge_last = anchor.is_some_and(|index| {
        positions.get(&key(&compact[index])) == Some(&(full.len() - 1)) && !compact_is_older
    });
    let Some(last) = full.last() else {
        return compact;
    };
    let tail: Vec<Value> = compact
        .iter()
        .skip(anchor.map_or(0, |index| index + 1))
        .filter(|step| is_newer(step, last, compact_is_older))
        .cloned()
        .collect();
    if merge_last
        && let Some(index) = anchor
        && let Some(merged) = full.last_mut()
        && let (Some(target), Some(source)) = (merged.as_object_mut(), compact[index].as_object())
    {
        target.extend(source.clone());
    }
    full.extend(tail);
    full
}
