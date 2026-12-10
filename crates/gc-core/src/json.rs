//! Runtime JSON files shared with the JavaScript implementation.
//!
//! Reading follows `readJson` in `src/paths.mjs` (any failure yields `None`), serializing follows
//! `JSON.stringify` byte for byte ([`to_js_string`]) and writing keeps the format of the file's
//! JavaScript owner ([`write_json_atomic`], P1 plan §3.2).
//!
//! Known differences from `JSON.parse`, none of which the JavaScript writers produce for runtime
//! files:
//!
//! - A lone UTF-16 surrogate escape (`"\ud800"`) becomes U+FFFD; JavaScript keeps the lone
//!   surrogate. Without this the whole file would read as missing.
//! - Nesting deeper than the `serde_json` recursion limit (128) and numbers outside the `f64` range
//!   (`1e400`, which JavaScript reads as `Infinity`) make the document invalid.

mod stringify;
mod write;

use std::path::Path;

use serde_json::Value;

pub(crate) use stringify::{array_index, write_number};
pub use stringify::{js_entries, to_js_string};
pub use write::{WriteStyle, write_json_atomic};

/// Reads and parses a JSON file, returning `None` when it is missing, unreadable or invalid.
///
/// Invalid UTF-8 is replaced with U+FFFD before parsing, as `readFileSync(path, 'utf8')` does. A
/// byte order mark makes the file invalid, as it does for `JSON.parse`.
#[must_use]
pub fn read_json(path: &Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    parse_js_json(&String::from_utf8_lossy(&bytes))
}

/// Parses JSON text like `JSON.parse`, returning `None` where it would throw.
///
/// Object keys keep their first position and take their last value on duplicates. See the module
/// documentation for the cases that differ from JavaScript.
#[must_use]
pub fn parse_js_json(text: &str) -> Option<Value> {
    serde_json::from_str(text)
        .ok()
        .or_else(|| serde_json::from_str(&replace_lone_surrogate_escapes(text)?).ok())
}

/// Rewrites `\uXXXX` escapes of unpaired UTF-16 surrogates inside strings to `\ufffd`, or returns
/// `None` when there is none (so a document that is invalid for another reason is not re-parsed).
fn replace_lone_surrogate_escapes(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let surrogate_at = |at: usize, range: std::ops::Range<u32>| {
        let escape = bytes.get(at..at + 6)?;
        let hex = std::str::from_utf8(escape.strip_prefix(b"\\u")?).ok()?;
        u32::from_str_radix(hex, 16)
            .ok()
            .filter(|unit| range.contains(unit))
    };
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut in_string = false;
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'"' => {
                in_string = !in_string;
                at += 1;
            }
            b'\\' if in_string => {
                if surrogate_at(at, 0xD800..0xDC00).is_some()
                    && surrogate_at(at + 6, 0xDC00..0xE000).is_some()
                {
                    at += 12;
                } else if surrogate_at(at, 0xD800..0xE000).is_some() {
                    out.push_str(&text[copied..at]);
                    out.push_str("\\ufffd");
                    at += 6;
                    copied = at;
                } else {
                    at += 2;
                }
            }
            _ => at += 1,
        }
    }
    (copied > 0).then(|| {
        out.push_str(&text[copied..]);
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_bytes(bytes: &[u8]) -> Option<Value> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.json");
        std::fs::write(&path, bytes).unwrap();
        read_json(&path)
    }

    #[test]
    fn missing_file_should_read_as_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_json(&dir.path().join("absent.json")), None);
    }

    #[test]
    fn invalid_json_should_read_as_none() {
        assert_eq!(read_bytes(b"{\"a\":"), None);
    }

    #[test]
    fn byte_order_mark_should_read_as_none_like_json_parse() {
        assert_eq!(read_bytes(b"\xEF\xBB\xBF{}"), None);
    }

    #[test]
    fn invalid_utf8_should_become_replacement_character() {
        assert_eq!(read_bytes(b"\"a\xFFb\""), Some(Value::from("a\u{FFFD}b")));
    }

    #[test]
    fn duplicate_key_should_keep_first_position_and_last_value() {
        let value = read_bytes(br#"{"a":1,"b":2,"a":3}"#).unwrap();
        assert_eq!(serde_json::to_string(&value).unwrap(), r#"{"a":3,"b":2}"#);
    }

    #[test]
    fn lone_surrogate_escapes_should_become_replacement_characters() {
        let parsed = parse_js_json(r#"{"\udc00k":["a\ud800", "\ud83d\ude00\ud83d"]}"#);
        assert_eq!(
            parsed,
            Some(serde_json::json!({"\u{FFFD}k": ["a\u{FFFD}", "\u{1F600}\u{FFFD}"]}))
        );
    }

    #[test]
    fn escaped_backslash_before_u_should_not_be_treated_as_surrogate_escape() {
        assert_eq!(replace_lone_surrogate_escapes(r#"["\\ud800", "x"]"#), None);
    }

    #[test]
    fn document_invalid_for_other_reasons_should_stay_invalid() {
        assert_eq!(parse_js_json(r#"["\ud800","#), None);
    }

    #[test]
    fn out_of_range_number_should_read_as_none() {
        assert_eq!(parse_js_json("1e400"), None);
    }
}
