//! Byte-level runtime differential tests against committed Node output.
#[cfg(test)]
mod tests {
    use gc_core::{
        json::{read_json, to_js_string, write_json_atomic},
        runtime::*,
    };
    use serde_json::Value;
    const DATA: &str = include_str!("vectors/runtime.json");
    fn data() -> Value {
        serde_json::from_str(DATA).unwrap()
    }
    fn file(name: &str) -> RuntimeFile {
        match name {
            "TuiConfig" => RuntimeFile::TuiConfig,
            "OverlayConfig" => RuntimeFile::OverlayConfig,
            "HookHint" => RuntimeFile::HookHint,
            "Telemetry" => RuntimeFile::Telemetry,
            "HookState" => RuntimeFile::HookState,
            "RoutineGreetings" => RuntimeFile::RoutineGreetings,
            "QuotaSnapshot" => RuntimeFile::QuotaSnapshot,
            "CustomQuotes" => RuntimeFile::CustomQuotes,
            _ => panic!("unknown file"),
        }
    }
    #[test]
    fn runtime_files_roundtrip_to_node_bytes() {
        let dir = tempfile::tempdir().unwrap();
        for (i, case) in data()["roundtrip"].as_array().unwrap().iter().enumerate() {
            let input = dir.path().join(format!("{i}-in"));
            let output = dir.path().join(format!("{i}-out"));
            std::fs::write(&input, case["text"].as_str().unwrap()).unwrap();
            let raw = read_json(&input).unwrap();
            write_json_atomic(
                &output,
                &raw,
                file(case["file"].as_str().unwrap()).owner_style(),
            )
            .unwrap();
            assert_eq!(
                std::fs::read_to_string(output).unwrap(),
                case["expected"].as_str().unwrap(),
                "case {i}: {}",
                case["file"]
            );
        }
    }
    fn matches(case: &Value, map: serde_json::Map<String, Value>, index: usize, kind: &str) {
        assert_eq!(
            to_js_string(&Value::Object(map)),
            case["expected"].as_str().unwrap(),
            "{kind} case {index}: {case}"
        );
    }
    #[test]
    fn runtime_merge_helpers_match_node_bytes() {
        let d = data();
        for (i, c) in d["spread"].as_array().unwrap().iter().enumerate() {
            let sources: Vec<_> = c["sources"].as_array().unwrap().iter().collect();
            matches(c, js_spread(&sources), i, "spread");
        }
        for (i, c) in d["validate"].as_array().unwrap().iter().enumerate() {
            matches(
                c,
                validate_overlay_patch(&c["raw"], c["current"].as_object().unwrap()),
                i,
                "validate",
            );
        }
        for (i, c) in d["tui"].as_array().unwrap().iter().enumerate() {
            matches(
                c,
                merge_tui_config(
                    Some(&c["saved"]),
                    c["persisted"].as_object().unwrap(),
                    &c["scale"],
                    &c["skin"],
                ),
                i,
                "tui",
            );
        }
        for (i, c) in d["saved"].as_array().unwrap().iter().enumerate() {
            matches(c, overlay_saved(Some(&c["raw"])), i, "saved");
        }
        for (i, c) in d["apply"].as_array().unwrap().iter().enumerate() {
            matches(
                c,
                apply_overlay_patch(
                    c["saved"].as_object().unwrap(),
                    c["patch"].as_object().unwrap(),
                ),
                i,
                "apply",
            );
        }
        for (i, c) in d["reset"].as_array().unwrap().iter().enumerate() {
            matches(
                c,
                reset_overlay_positions(c["saved"].as_object().unwrap()),
                i,
                "reset",
            );
        }
        for (i, c) in d["telemetry"].as_array().unwrap().iter().enumerate() {
            matches(
                c,
                telemetry_record(
                    c["updatedAt"].as_f64().unwrap(),
                    c["payload"].as_object().unwrap(),
                ),
                i,
                "telemetry",
            );
        }
    }
    #[cfg(feature = "oracle")]
    #[test]
    fn node_generator_reproduces_committed_vectors() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("runtime.json");
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let status = std::process::Command::new("node")
            .arg(repo.join("tests/oracle/p1/gen-runtime.mjs"))
            .arg("--output")
            .arg(&output)
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(std::fs::read_to_string(output).unwrap(), DATA);
    }
}
