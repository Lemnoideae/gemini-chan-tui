//! Differential vectors for the private companion context parser.
use gc_engine::engine::telemetry::parse_context;
use serde_json::Value;
#[test]
fn telemetry_context_should_match_node_vectors() {
    let vectors: Vec<Value> =
        serde_json::from_str(include_str!("vectors/telemetry-context.json")).unwrap();
    for row in vectors {
        assert_eq!(
            gc_core::json::to_js_string(&parse_context(&row["input"]).unwrap_or(Value::Null)),
            gc_core::json::to_js_string(&row["result"]),
            "{row}"
        );
    }
}
