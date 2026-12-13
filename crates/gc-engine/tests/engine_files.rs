//! File refresh behavior compared with the original JavaScript companion.
use gc_engine::engine::files::{EngineFilePaths, EngineFiles};
use serde_json::{Value, json};
#[test]
fn engine_files_should_match_node_refresh_and_hint_sequences() {
    let dir = std::env::temp_dir().join(format!("gc-engine-files-rust-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut state = EngineFiles::new(
        EngineFilePaths {
            hook: dir.join("hook"),
            active_conversation: dir.join("active"),
            telemetry: dir.join("telemetry"),
            quota_snapshot: Some(dir.join("snapshot")),
            hint: dir.join("hint"),
        },
        500.0,
    );
    let steps: Vec<Value> =
        serde_json::from_str(include_str!("vectors/engine-files.json")).unwrap();
    for step in steps {
        match step["op"].as_str().unwrap() {
            "write" => {
                let dest = dir.join(step["file"].as_str().unwrap());
                let tmp = dest.with_extension("tmp");
                std::fs::write(&tmp, serde_json::to_string(&step["data"]).unwrap()).unwrap();
                std::fs::rename(tmp, dest).unwrap();
            }
            "remove" => {
                std::fs::remove_file(dir.join(step["file"].as_str().unwrap())).unwrap();
            }
            "refresh" | "tick" => {
                let now = step["now"].as_f64().unwrap();
                let refresh = state.refresh(now);
                if step["op"] == "tick" {
                    state.refresh_hint(now);
                }
                let actual = json!({"hook":state.hook,"telemetry":state.telemetry,"snapshot":state.quota_snapshot,"hint":state.active_hint,"activity":state.last_activity,"refresh":refresh});
                assert_eq!(
                    gc_core::json::to_js_string(&actual),
                    gc_core::json::to_js_string(&step["result"]),
                    "step {step}"
                );
            }
            _ => panic!("bad step {step}"),
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}
#[cfg(feature = "oracle")]
#[test]
fn engine_files_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-engine-files.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}
