//! Differential context selection over real filesystem fixtures.
#![cfg(feature = "oracle")]
use gc_engine::sources::{context::selection::select_context, runtime::ConversationSelection};
use serde_json::{Value, json};
use std::path::Path;
#[test]
fn selection_should_match_node() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("gc-context-select-{}", std::process::id()));
    let home = dir.join("home");
    let first = home.join(".gemini/a");
    let second = home.join(".gemini/b");
    std::fs::create_dir_all(first.join("brain/alpha")).unwrap();
    let logs = second.join("brain/beta/.system_generated/logs");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(logs.join("transcript.jsonl"), "{}\n").unwrap();
    let scoped = dir.join("pending");
    for (selection, directory, app) in [
        (ConversationSelection::Unspecified, None, None),
        (ConversationSelection::Id("beta".into()), None, None),
        (ConversationSelection::Id("missing".into()), None, None),
        (ConversationSelection::Id("bad/id".into()), None, None),
        (ConversationSelection::Empty, None, None),
        (
            ConversationSelection::Unspecified,
            Some(first.join("brain")),
            None,
        ),
        (
            ConversationSelection::Id("alpha".into()),
            Some(first.join("brain")),
            None,
        ),
        (
            ConversationSelection::Unspecified,
            None,
            Some(scoped.clone()),
        ),
        (ConversationSelection::Id("beta".into()), None, Some(scoped)),
    ] {
        let actual = select_context(
            &selection,
            directory.as_deref(),
            app.as_deref(),
            None,
            &home,
        );
        let (id, unspecified) = match &actual.conversation {
            ConversationSelection::Unspecified => (None, true),
            ConversationSelection::Empty => (None, false),
            ConversationSelection::Id(id) => (Some(id), false),
        };
        let output = json!({"conversation":id,"unspecified":unspecified,"brain":actual.brain,"appData":actual.app_data_dir});
        let requested = match &selection {
            ConversationSelection::Id(id) => Some(id.as_str()),
            _ => None,
        };
        let input = json!({"directory":directory,"home":home,"appData":app,"id":requested,"hasId":selection!=ConversationSelection::Unspecified});
        let node = std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/context-select-probe.mjs"))
            .arg(input.to_string())
            .output()
            .unwrap();
        assert!(
            node.status.success(),
            "{}",
            String::from_utf8_lossy(&node.stderr)
        );
        let expected: Value = serde_json::from_slice(&node.stdout).unwrap();
        assert_eq!(output, expected, "input {input}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
