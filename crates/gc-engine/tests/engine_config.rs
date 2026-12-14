//! Differential startup and persistence configuration vectors.
use gc_engine::engine::config::initial_config;
use serde_json::{Value, json};
#[test]
fn initial_config_should_match_node_startup_and_persistence() {
    let data: Value = serde_json::from_str(include_str!("vectors/engine-config.json")).unwrap();
    let ids: Vec<String> = data["actionIds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap().to_owned())
        .collect();
    for row in data["rows"].as_array().unwrap() {
        let result = initial_config(&row["saved"], &row["opts"], &json!({}), &ids);
        assert_eq!(
            gc_core::json::to_js_string(&result.config),
            gc_core::json::to_js_string(&row["config"]),
            "{row}"
        );
        let disk = if result.persist_initial {
            result.persisted(&row["saved"])
        } else {
            row["saved"].clone()
        };
        assert_eq!(
            gc_core::json::to_js_string(&disk),
            gc_core::json::to_js_string(&row["disk"]),
            "{row}"
        );
    }
}
