//! Runtime JSON files shared with the JavaScript implementation.
//!
//! Reading follows `readJson` in `src/paths.mjs`: any failure yields `None`. Writing (WP-B) will
//! reproduce `JSON.stringify` byte for byte and the owner's file format, see the P1 plan §3.2.

use std::path::Path;

use serde_json::Value;

/// Reads and parses a JSON file, returning `None` when it is missing, unreadable or invalid.
///
/// Invalid UTF-8 is replaced with U+FFFD before parsing, as `readFileSync(path, 'utf8')` does. A
/// byte order mark makes the file invalid, as it does for `JSON.parse`.
#[must_use]
pub fn read_json(path: &Path) -> Option<Value> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_str(&String::from_utf8_lossy(&bytes)).ok()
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
}
