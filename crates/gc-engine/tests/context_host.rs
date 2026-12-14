//! Host model choice and customization count fixtures.
#![cfg(feature = "oracle")]
use gc_engine::sources::context::{counts::customization_counts, model::choose_model};
use serde_json::{Value, json};
#[test]
fn host_customization_and_model_fallback_match_node() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("gc-context-host-{}", std::process::id()));
    let home = dir.join("home");
    let app = dir.join("app");
    let config = home.join(".gemini/config");
    for relative in [
        "skills/alpha",
        "skills/duplicate",
        "plugins/plugin/skills/duplicate",
        "plugins/plugin/skills/beta",
    ] {
        let path = config.join(relative);
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("SKILL.md"), "fixture").unwrap();
    }
    let path = app.join("builtin/skills/builtin");
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join("SKILL.md"), "fixture").unwrap();
    std::fs::create_dir_all(app.join("mcp/local")).unwrap();
    std::fs::create_dir_all(app.join("mcp/disabled")).unwrap();
    let models = json!([
     {"database":"gemini-db","selected":"claude-selected","steps":[{"type":"PLANNER_RESPONSE","input_tokens":10,"model":"GPT Fallback"}]},
     {"database":"","selected":"claude-selected","steps":[{"type":"PLANNER_RESPONSE","input_tokens":10,"model":"GPT Fallback"}]},
     {"database":"","selected":"","steps":[{"type":"PLANNER_RESPONSE","input_tokens":10,"model":"Claude 4.5 Sonnet"},{"type":"PLANNER_RESPONSE","input_tokens":0,"model":"ignored"}]},
     {"database":"","selected":"","steps":[{"type":"PLANNER_RESPONSE","cache_read_tokens":12,"model":"Gemini 3.5 Flash (High)"}]},
     {"database":"","selected":"","steps":[]}
    ]);
    for data in [
        r#"{"mcpServers":{"local":{},"disabled":{"disabled":true},"remote":{},"soft":{"disabled":false}}}"#,
        "not-json",
    ] {
        std::fs::write(config.join("mcp_config.json"), data).unwrap();
        let counts = customization_counts(&app, &home);
        let actual_models: Vec<String> = models
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                choose_model(
                    m["database"].as_str().unwrap(),
                    m["selected"].as_str().unwrap(),
                    m["steps"].as_array().unwrap(),
                )
            })
            .collect();
        let input = json!({"home":home,"appData":app,"models":models});
        let result = std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/context-host-probe.mjs"))
            .arg(input.to_string())
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let expected: Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(
            json!({"skillsCount":counts.skills_count,"mcpCount":counts.mcp_count}),
            expected["counts"]
        );
        assert_eq!(json!(actual_models), expected["models"]);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
