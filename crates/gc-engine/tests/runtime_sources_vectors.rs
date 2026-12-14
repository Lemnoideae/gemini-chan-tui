//! Node filesystem fixture vectors for hook and conversation sources.
use gc_engine::sources::runtime::{
    ConversationSelection, count_running_hook_sessions, read_active_conversation,
    read_conversation_app_data, read_hook_state,
};
use serde_json::Value;
#[test]
fn runtime_readers_should_match_node_filesystem_fixtures() {
    let data: Value = serde_json::from_str(include_str!("vectors/runtime-sources.json")).unwrap();
    let dir = std::env::temp_dir().join(format!("gc-p3-runtime-source-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let active = dir.join("active.json");
    let state = dir.join("state.json");
    for row in data["conversations"].as_array().unwrap() {
        std::fs::write(&active, serde_json::to_vec(&row["active"]).unwrap()).unwrap();
        let expected = match row["selected"]["kind"].as_str().unwrap() {
            "id" => ConversationSelection::Id(row["selected"]["id"].as_str().unwrap().to_owned()),
            "empty" => ConversationSelection::Empty,
            _ => ConversationSelection::Unspecified,
        };
        assert_eq!(
            read_active_conversation(&active, row.get("hook"), row["now"].as_f64().unwrap()),
            expected,
            "{row}"
        );
        assert_eq!(
            read_conversation_app_data(&active)
                .as_deref()
                .and_then(std::path::Path::to_str),
            row["appData"].as_str(),
            "{row}"
        );
    }
    for row in data["sessions"].as_array().unwrap() {
        std::fs::write(&state, serde_json::to_vec(&row["stored"]).unwrap()).unwrap();
        let now = row["now"].as_f64().unwrap();
        assert_eq!(
            u64::try_from(count_running_hook_sessions(&row["stored"], now)).unwrap(),
            row["count"].as_u64().unwrap(),
            "{row}"
        );
        for selection in row["selections"].as_array().unwrap() {
            let id = match selection["kind"].as_str().unwrap() {
                "id" => ConversationSelection::Id(selection["id"].as_str().unwrap().to_owned()),
                "empty" => ConversationSelection::Empty,
                _ => ConversationSelection::Unspecified,
            };
            assert_eq!(
                read_hook_state(&state, &id, now).unwrap_or(Value::Null),
                selection["output"],
                "{row}"
            );
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}
#[cfg(feature = "oracle")]
#[test]
fn runtime_source_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-runtime-sources.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}
