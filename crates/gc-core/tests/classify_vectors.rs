//! Compare the pure classifier with committed Node-generated synthetic vectors.
use gc_core::classify::{classify_tool_call, normalize_tool_name};
use serde_json::{Value, json};

#[test]
fn classifier_matches_node_vectors() {
    let vectors: Value = serde_json::from_str(include_str!("vectors/classify.json")).unwrap();
    let normals = vectors["normalizations"].as_array().unwrap();
    let calls = vectors["classifications"].as_array().unwrap();
    assert!(normals.len() >= 500);
    assert!(calls.len() >= 2000);
    for (i, case) in normals.iter().enumerate() {
        assert_eq!(
            normalize_tool_name(case.get("raw")),
            case["expected"].as_str().unwrap(),
            "normalization {i}: {case}"
        );
    }
    for (i, case) in calls.iter().enumerate() {
        let input = &case["input"];
        let actual = classify_tool_call(input.get("toolName"), input.get("args"));
        let actual = json!({"tool":actual.tool,"phase":actual.phase,"category":actual.category});
        assert_eq!(
            gc_core::json::to_js_string(&actual),
            gc_core::json::to_js_string(&case["expected"]),
            "classification {i}: {case}"
        );
    }
}
