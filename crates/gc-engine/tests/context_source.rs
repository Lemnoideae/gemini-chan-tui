//! Integration of active-conversation selection and the host context reader.
#![cfg(feature = "oracle")]
use gc_engine::sources::{
    ContextSource,
    context::{
        reader::NoDatabase,
        source::{ContextRequest, HostContextSource},
    },
    runtime::ConversationSelection,
};
use serde_json::{Value, json};
#[test]
fn host_context_source_should_match_upstream_wrapper() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("gc-context-source-{}", std::process::id()));
    let home = dir.join("home");
    let app = dir.join("app");
    let other = dir.join("other");
    let active = dir.join("active.json");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(other.join("brain")).unwrap();
    for (id, text) in [("a", "alpha"), ("b", "beta")] {
        let logs = app.join("brain").join(id).join(".system_generated/logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(
            logs.join("transcript.jsonl"),
            format!("{{\"type\":\"USER_INPUT\",\"content\":\"{text}\"}}\n"),
        )
        .unwrap();
        assert!(
            std::process::Command::new("node")
                .args([
                    "-e",
                    "require('node:fs').utimesSync(process.argv[1],1700000000,1700000000)"
                ])
                .arg(logs.join("transcript.jsonl"))
                .status()
                .unwrap()
                .success()
        );
    }
    let paths = json!({"home":home,"app":app,"other":other,"active":active});
    let output = std::process::Command::new("node")
        .arg(root.join("tests/oracle/upstream/context-source-probe.mjs"))
        .arg(paths.to_string())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let steps: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
    let mut source = HostContextSource::new(active.clone(), None, None, home, 1200.0, NoDatabase);
    for step in steps {
        std::fs::write(&active, step["active"].to_string()).unwrap();
        let conversation = match step["kind"].as_str().unwrap() {
            "implicit" => ConversationSelection::Unspecified,
            "empty" => ConversationSelection::Empty,
            "id" => ConversationSelection::Id(step["id"].as_str().unwrap().to_owned()),
            _ => panic!("invalid step"),
        };
        let request = ContextRequest {
            conversation,
            hook: step.get("hook").filter(|v| !v.is_null()).cloned(),
            app_data: step["scope"].as_str().map(Into::into),
        };
        source.set_request(request);
        let summary = source.read(step["now"].as_f64().unwrap()).unwrap();
        let target = source.last_target().unwrap();
        let id = match &target.conversation {
            ConversationSelection::Id(id) => Some(id.as_str()),
            _ => None,
        };
        let actual = json!({"target":{"id":id,"brain":target.brain,"appData":target.app_data_dir},"summary":summary});
        assert_eq!(
            gc_core::json::to_js_string(&actual),
            gc_core::json::to_js_string(&step["result"]),
            "step {step}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}
