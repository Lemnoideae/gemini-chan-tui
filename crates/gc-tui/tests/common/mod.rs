//! Helpers to read the committed Node vectors.
use anyhow::Context;
use serde_json::Value;

/// An array member.
pub fn list<'a>(value: &'a Value, key: &str) -> anyhow::Result<&'a [Value]> {
    value[key]
        .as_array()
        .map(Vec::as_slice)
        .with_context(|| format!("{key} is not an array"))
}

/// A string.
pub fn string(value: &Value) -> anyhow::Result<&str> {
    value
        .as_str()
        .with_context(|| format!("not a string: {value}"))
}

/// A signed integer.
pub fn int<T: TryFrom<i64>>(value: &Value) -> anyhow::Result<T> {
    value
        .as_i64()
        .and_then(|number| T::try_from(number).ok())
        .with_context(|| format!("not an integer in range: {value}"))
}

// Not every test binary reads strings.
const _: fn(&Value) -> anyhow::Result<&str> = string;
