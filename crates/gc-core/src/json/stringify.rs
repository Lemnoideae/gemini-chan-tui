//! `JSON.stringify(value)` reproduced byte for byte for values read with [`super::parse_js_json`].
//!
//! Rules (ECMA-262, `SerializeJSONProperty`, `QuoteJSONString`, `Number::toString` and
//! `OrdinaryOwnPropertyKeys`):
//!
//! - Every number is an IEEE 754 double, printed with the shortest round-trip digits: integral
//!   values without a fraction (`1`, not `1.0`), plain notation while the decimal exponent is in
//!   `-7 < e < 21`, otherwise `1e+21` / `1.5e-7` style. `-0` prints as `0`.
//! - Strings escape `"`, `\`, `\b \f \n \r \t`, other code units below U+0020 as lowercase
//!   `\u00xx`, and nothing else (U+2028, U+2029 and U+007F stay raw). JavaScript also escapes a
//!   lone surrogate, which a Rust `String` cannot hold.
//! - Object keys that are array indices (canonical decimal integers up to 2^32 - 2) come first in
//!   ascending numeric order, then the other keys in insertion order.

use std::fmt::Write as _;

use serde_json::{Map, Value};

/// Serializes `value` exactly as `JSON.stringify(value)` does in JavaScript.
#[must_use]
pub fn to_js_string(value: &Value) -> String {
    let mut out = String::new();
    write_value(&mut out, value);
    out
}

fn write_value(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        // `as_f64` converts integers with round-to-nearest, as JSON.parse does with their digits.
        Value::Number(number) => write_number(out, number.as_f64().unwrap_or(f64::NAN)),
        Value::String(text) => write_string(out, text),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_value(out, item);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            for (index, (key, item)) in js_entries(map).into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_string(out, key);
                out.push(':');
                write_value(out, item);
            }
            out.push('}');
        }
    }
}

/// Returns the entries of `map` in the order JavaScript enumerates the own properties of the
/// object `JSON.parse` would build (`Object.entries`, `for...in`, `JSON.stringify`).
#[must_use]
pub fn js_entries(map: &Map<String, Value>) -> Vec<(&String, &Value)> {
    let mut indexed: Vec<(u32, &String, &Value)> = map
        .iter()
        .filter_map(|(key, value)| array_index(key).map(|index| (index, key, value)))
        .collect();
    indexed.sort_unstable_by_key(|&(index, _, _)| index);
    let mut ordered: Vec<(&String, &Value)> = indexed
        .into_iter()
        .map(|(_, key, value)| (key, value))
        .collect();
    ordered.extend(map.iter().filter(|(key, _)| array_index(key).is_none()));
    ordered
}

/// Returns the index when `key` is an array index: `ToString(ToUint32(key)) == key` and the value
/// is below 2^32 - 1.
pub(crate) fn array_index(key: &str) -> Option<u32> {
    let canonical = key == "0" || (!key.starts_with('0') && !key.is_empty());
    if !canonical || key.len() > 10 || !key.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    key.parse::<u32>().ok().filter(|&index| index != u32::MAX)
}

/// Writes `Number::toString(x)` for radix 10, or `null` for non-finite values as `JSON.stringify`
/// does.
pub(crate) fn write_number(out: &mut String, x: f64) {
    if !x.is_finite() {
        out.push_str("null");
        return;
    }
    if x == 0.0 {
        out.push('0');
        return;
    }
    if x < 0.0 {
        out.push('-');
    }
    // Rust's `{:e}` prints the shortest digits that round-trip, as Number::toString requires,
    // in the form `d[.ddd]e<exp>`.
    let scientific = format!("{:e}", x.abs());
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    // `n` is the position of the decimal point relative to the digits (ECMA-262 notation).
    let n = exponent.parse::<i32>().unwrap_or(0) + 1;
    let k = i32::try_from(digits.len()).unwrap_or(i32::MAX);
    if k <= n && n <= 21 {
        out.push_str(&digits);
        push_zeros(out, n - k);
    } else if 0 < n && n <= 21 {
        let (whole, fraction) = digits.split_at(n.unsigned_abs() as usize);
        out.push_str(whole);
        out.push('.');
        out.push_str(fraction);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        push_zeros(out, -n);
        out.push_str(&digits);
    } else {
        let (first, rest) = digits.split_at(1);
        out.push_str(first);
        if !rest.is_empty() {
            out.push('.');
            out.push_str(rest);
        }
        let shown = n - 1;
        out.push('e');
        out.push(if shown < 0 { '-' } else { '+' });
        let _ = write!(out, "{}", shown.unsigned_abs());
    }
}

fn push_zeros(out: &mut String, count: i32) {
    for _ in 0..count {
        out.push('0');
    }
}

fn write_string(out: &mut String, text: &str) {
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            control if control < ' ' => {
                let _ = write!(out, "\\u{:04x}", u32::from(control));
            }
            other => out.push(other),
        }
    }
    out.push('"');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn number(x: f64) -> String {
        let mut out = String::new();
        write_number(&mut out, x);
        out
    }

    #[test]
    fn exponent_sign_should_be_inserted_between_e_and_digits() {
        assert_eq!(number(1e21), "1e+21");
    }

    #[test]
    fn non_finite_numbers_should_serialize_as_null() {
        assert_eq!([f64::NAN, f64::INFINITY].map(number), ["null", "null"]);
    }

    #[test]
    fn array_index_should_accept_only_canonical_indices_below_u32_max() {
        let accepted: Vec<_> = ["0", "7", "4294967294", "00", "-1", "1.0", "4294967295", ""]
            .into_iter()
            .filter(|key| array_index(key).is_some())
            .collect();
        assert_eq!(accepted, ["0", "7", "4294967294"]);
    }
}
