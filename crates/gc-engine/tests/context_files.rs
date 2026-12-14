//! Filesystem transcript and selected-model integration tests.
#![cfg(feature = "oracle")]
use gc_engine::sources::{
    context::{
        files::{read_selected_model, read_transcripts},
        selection::ContextTarget,
    },
    runtime::ConversationSelection,
};
use serde_json::{Value, json};
#[test]
fn transcript_files_should_match_node() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("gc-context-files-{}", std::process::id()));
    let brain = dir.join("brain");
    let logs = brain.join("conv/.system_generated/logs");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(logs.join("transcript_full.jsonl"),"{\"type\":\"USER_INPUT\",\"step_index\":1}\n{\"type\":\"PLANNER_RESPONSE\",\"step_index\":2,\"content\":\"old\"}\n").unwrap();
    std::fs::write(logs.join("transcript.jsonl"),"{\"type\":\"PLANNER_RESPONSE\",\"step_index\":2,\"content\":\"new\"}\n{\"type\":\"USER_INPUT\",\"step_index\":3}\n{\"type\":").unwrap();
    std::fs::write(
        dir.join("antigravity_state.pbtxt"),
        "last_selected_agent_model: MODEL_PLACEHOLDER_M16\n",
    )
    .unwrap();
    let target = ContextTarget {
        conversation: ConversationSelection::Id("conv".into()),
        brain: Some(brain.clone()),
        app_data_dir: Some(dir.clone()),
    };
    for (full_time, compact_time) in [
        (1_700_000_000, 1_700_000_100),
        (1_700_000_100, 1_700_000_000),
    ] {
        let input = json!({"brain":brain,"id":"conv","appData":dir,"fullTime":full_time,"compactTime":compact_time});
        let output = std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/context-files-probe.mjs"))
            .arg(input.to_string())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let node: Value = serde_json::from_slice(&output.stdout).unwrap();
        let read = read_transcripts(&target).unwrap();
        assert_eq!(json!(read.steps), node["steps"]);
        assert_eq!(
            json!(read.updated_at),
            json!(node["updatedAt"].as_f64().unwrap())
        );
        assert_eq!(json!(read_selected_model(&dir).unwrap()), node["model"]);
    }
    let invalid = ContextTarget {
        conversation: ConversationSelection::Id("../brain/conv".into()),
        brain: Some(brain),
        app_data_dir: Some(dir.clone()),
    };
    assert_eq!(
        read_transcripts(&invalid).unwrap().steps,
        Vec::<Value>::new()
    );
    std::fs::remove_dir_all(dir).unwrap();
}
