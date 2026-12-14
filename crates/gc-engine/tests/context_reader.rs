//! Context reader integration and polling behavior.
#![cfg(feature = "oracle")]
use gc_engine::sources::{
    context::{
        reader::{ContextReader, NoDatabase},
        selection::{ContextSelector, ContextTarget},
    },
    runtime::ConversationSelection,
};
use serde_json::{Value, json};
use std::{io, path::Path};
fn put(path: &Path, text: &str, seconds: u64) -> io::Result<()> {
    std::fs::write(path, text)?;
    let status=std::process::Command::new("node").arg("-e").arg("require('node:fs').utimesSync(process.argv[1],Number(process.argv[2]),Number(process.argv[2]))").arg(path).arg(seconds.to_string()).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other("utimes failed"))
    }
}
#[test]
fn context_reader_should_match_node_poll_and_activity_behavior() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("gc-context-reader-{}", std::process::id()));
    let home = dir.join("home");
    let app = dir.join("app");
    let brain = app.join("brain");
    let logs = brain.join("conv/.system_generated/logs");
    std::fs::create_dir_all(&logs).unwrap();
    let file = logs.join("transcript.jsonl");
    let state = app.join("antigravity_state.pbtxt");
    std::fs::write(&state, "last_selected_agent_model: MODEL_PLACEHOLDER_M16\n").unwrap();
    let initial = "{\"type\":\"USER_INPUT\",\"content\":\"hello\"}\n";
    let changed = "{\"type\":\"USER_INPUT\",\"content\":\"hello world\"}\n{\"type\":\"PLANNER_RESPONSE\",\"input_tokens\":30000,\"cache_read_tokens\":1000}\n";
    let altered = changed.replace("hello world", "{:::}::::::");
    let ledger = gc_engine::sources::context::ledger::summarize_ledger;
    let parse = gc_engine::sources::context::transcript::parse_steps;
    assert_ne!(ledger(&parse(changed)), ledger(&parse(&altered)));
    let input = json!({"home":home,"appData":app,"initial":initial,"changed":changed});
    let node = std::process::Command::new("node")
        .arg(root.join("tests/oracle/upstream/context-reader-probe.mjs"))
        .arg(input.to_string())
        .output()
        .unwrap();
    assert!(
        node.status.success(),
        "{}",
        String::from_utf8_lossy(&node.stderr)
    );
    let expected: Vec<Value> = serde_json::from_slice(&node.stdout).unwrap();
    put(&file, initial, 1_700_000_000).unwrap();
    put(
        &state,
        "last_selected_agent_model: MODEL_PLACEHOLDER_M16\n",
        1_700_000_000,
    )
    .unwrap();
    let target = ContextTarget {
        conversation: ConversationSelection::Id("conv".into()),
        brain: Some(brain),
        app_data_dir: Some(app),
    };
    let mut reader = ContextReader::new(home, 1200.0, NoDatabase);
    let mut rows = vec![reader.read(&target, Some(&json!("a")), 100.0, false)];
    put(&file, changed, 1_700_000_100).unwrap();
    rows.push(reader.read(&target, Some(&json!("a")), 500.0, false));
    rows.push(reader.read(&target, Some(&json!("b")), 600.0, false));
    rows.push(reader.read(&target, Some(&json!("b")), 700.0, false));
    put(&file, &altered, 1_700_000_100).unwrap();
    put(
        &state,
        "last_selected_agent_model: MODEL_PLACEHOLDER_M16\n\n",
        1_700_000_200,
    )
    .unwrap();
    rows.push(reader.read(&target, Some(&json!("c")), 800.0, false));
    assert_eq!(rows[2]["usedTokens"], rows[4]["usedTokens"]);
    assert_eq!(
        gc_core::json::to_js_string(&json!(rows)),
        gc_core::json::to_js_string(&json!(expected))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

fn selection_json(target: &ContextTarget) -> Value {
    let id = match &target.conversation {
        ConversationSelection::Id(id) => Some(id),
        _ => None,
    };
    json!({"conversation":id,"unspecified":matches!(target.conversation,ConversationSelection::Unspecified),"brain":target.brain,"appData":target.app_data_dir})
}
#[test]
fn context_selector_should_match_node_cached_scan() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("gc-context-selector-{}", std::process::id()));
    let home = dir.join("home");
    let app = dir.join("app");
    let brain = app.join("brain");
    let node = std::process::Command::new("node")
        .arg(root.join("tests/oracle/upstream/context-selector-probe.mjs"))
        .arg(json!({"home":home,"appData":app}).to_string())
        .output()
        .unwrap();
    assert!(
        node.status.success(),
        "{}",
        String::from_utf8_lossy(&node.stderr)
    );
    let expected: Vec<Value> = serde_json::from_slice(&node.stdout).unwrap();
    let mut selector = ContextSelector::new(Some(brain.clone()), None, home, 1200.0);
    let unspecified = ConversationSelection::Unspecified;
    let mut rows = vec![selection_json(&selector.select(
        &unspecified,
        Some(&app),
        Some(&json!("a")),
        100.0,
    ))];
    let logs = brain.join("two/.system_generated/logs");
    std::fs::create_dir_all(&logs).unwrap();
    put(&logs.join("transcript.jsonl"), "{}\n", 1_700_000_200).unwrap();
    rows.push(selection_json(&selector.select(
        &unspecified,
        Some(&app),
        Some(&json!("a")),
        500.0,
    )));
    rows.push(selection_json(&selector.select(
        &unspecified,
        Some(&app),
        Some(&json!("b")),
        600.0,
    )));
    rows.push(selection_json(&selector.select(
        &ConversationSelection::Id("one".into()),
        Some(&app),
        Some(&json!("b")),
        650.0,
    )));
    std::fs::remove_dir_all(brain.join("two")).unwrap();
    rows.push(selection_json(&selector.select(
        &unspecified,
        Some(&app),
        Some(&json!("b")),
        700.0,
    )));
    rows.push(selection_json(&selector.select(
        &unspecified,
        Some(&app),
        Some(&json!("b")),
        1800.0,
    )));
    assert_eq!(rows, expected);
    std::fs::remove_dir_all(dir).unwrap();
}
