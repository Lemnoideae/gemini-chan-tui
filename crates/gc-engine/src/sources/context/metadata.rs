//! Limited protobuf decoding for host context metadata.
use super::model::{model_id, model_slug};
use std::collections::HashMap;
#[derive(Debug)]
enum Field<'a> {
    Number(u128),
    Bytes(&'a [u8]),
}
fn varint(bytes: &[u8], offset: &mut usize) -> Option<u128> {
    let mut value = 0u128;
    for shift in (0..70).step_by(7) {
        let byte = *bytes.get(*offset)?;
        *offset += 1;
        value |= u128::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}
fn fields(bytes: &[u8]) -> HashMap<u128, Field<'_>> {
    let mut result = HashMap::new();
    let mut offset = 0;
    while offset < bytes.len() {
        let Some(tag) = varint(bytes, &mut offset) else {
            break;
        };
        let field = tag / 8;
        let wire = tag % 8;
        if field == 0 {
            break;
        }
        if wire == 0 {
            let Some(value) = varint(bytes, &mut offset) else {
                break;
            };
            result.entry(field).or_insert(Field::Number(value));
            continue;
        }
        let size = match wire {
            2 => varint(bytes, &mut offset).and_then(|n| usize::try_from(n).ok()),
            1 => Some(8),
            5 => Some(4),
            _ => None,
        };
        let Some(end) = size
            .and_then(|size| offset.checked_add(size))
            .filter(|end| *end <= bytes.len())
        else {
            break;
        };
        if wire == 2 {
            result
                .entry(field)
                .or_insert(Field::Bytes(&bytes[offset..end]));
        }
        offset = end;
    }
    result
}
fn nested<'a>(map: &HashMap<u128, Field<'a>>, field: u128) -> HashMap<u128, Field<'a>> {
    match map.get(&field) {
        Some(Field::Bytes(bytes)) => fields(bytes),
        _ => HashMap::new(),
    }
}
fn number(map: &HashMap<u128, Field<'_>>, field: u128) -> Option<u128> {
    match map.get(&field) {
        Some(Field::Number(value)) => Some(*value),
        _ => None,
    }
}
fn name(map: &HashMap<u128, Field<'_>>, field: u128) -> String {
    match map.get(&field) {
        Some(Field::Bytes(bytes)) => model_slug(&String::from_utf8_lossy(bytes)),
        _ => String::new(),
    }
}
fn recognized(name: &str) -> bool {
    ["gemini-", "claude-", "gpt-"]
        .iter()
        .any(|prefix| name.starts_with(prefix))
}
fn ambiguous(name: &str) -> bool {
    matches!(
        name,
        "gemini-3-flash-agent"
            | "gemini-3-flash-agent-a"
            | "gemini-3-flash-agent-b"
            | "gemini-3-flash-a"
            | "gemini-3-flash-b"
            | "gemini-4-argon-b"
            | "gemini-4-argon-f"
            | "gemini-3.8-flash-n"
    )
}
/// Extract the best model slug from step or generation metadata.
#[must_use]
pub fn metadata_model(bytes: &[u8], is_step: bool) -> Option<String> {
    let root = fields(bytes);
    let data = if is_step { root } else { nested(&root, 1) };
    let fallback = number(&nested(&data, if is_step { 9 } else { 4 }), 1);
    let model = if is_step { nested(&data, 24) } else { data };
    let names = if is_step {
        [name(&model, 12), name(&model, 8)]
    } else {
        [name(&model, 19), name(&model, 21)]
    };
    if let Some(name) = names
        .iter()
        .find(|name| recognized(name) && !ambiguous(name))
    {
        return Some(name.clone());
    }
    let lookup = |id: u128| u32::try_from(id).ok().and_then(model_id);
    let name = number(&model, if is_step { 1 } else { 3 })
        .and_then(lookup)
        .or_else(|| fallback.and_then(lookup));
    if let Some(name) = name {
        return Some(name.to_owned());
    }
    names.into_iter().find(|name| recognized(name))
}
/// Extract a positive, JavaScript-safe context limit from executor metadata.
#[must_use]
pub fn executor_limit(bytes: &[u8]) -> Option<u64> {
    let value = number(&nested(&nested(&fields(bytes), 10), 2), 5)?;
    (value > 0 && value <= 9_007_199_254_740_991)
        .then(|| u64::try_from(value).ok())
        .flatten()
}
