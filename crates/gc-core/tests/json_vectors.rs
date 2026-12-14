//! `JSON.stringify` vectors recorded from Node.
//!
//! Each source is parsed with `parse_js_json` and must serialize to the bytes Node produced.

use gc_core::json::{parse_js_json, to_js_string};
use serde_json::Value;

const VECTORS: &str = include_str!("vectors/json_stringify.json");

#[expect(
    clippy::unwrap_used,
    reason = "test helper: a malformed vectors file must fail the test"
)]
fn cases() -> Vec<Value> {
    let document: Value = serde_json::from_str(VECTORS).unwrap();
    document["cases"].as_array().unwrap().clone()
}

#[test]
fn every_vector_should_serialize_to_javascript_bytes() {
    let cases = cases();
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|case| {
            let source = case["source"].as_str().unwrap();
            let expected = case["expected"].as_str().unwrap();
            let actual = parse_js_json(source).map(|value| to_js_string(&value));
            (actual.as_deref() != Some(expected))
                .then(|| format!("{source:?}: expected {expected:?}, got {actual:?}"))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} vectors differ:\n{}",
        failures.len(),
        cases.len(),
        failures.join("\n")
    );
}

#[test]
fn vectors_should_include_at_least_200_numbers() {
    let numbers = cases()
        .iter()
        .filter(|case| case["kind"].as_str().unwrap().starts_with("number"))
        .count();
    assert!(numbers >= 200, "only {numbers} number vectors");
}
