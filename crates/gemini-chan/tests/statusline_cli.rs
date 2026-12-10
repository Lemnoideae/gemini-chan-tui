//! End-to-end Rust CLI checks against isolated, committed Node vectors.
#[cfg(test)]
mod tests {
    use gc_core::{js, json::parse_js_json};
    use serde_json::Value;
    use std::{
        fs,
        io::Write as _,
        process::{Command, Stdio},
    };

    fn bytes(case: &Value) -> Vec<u8> {
        if let Some(hex) = case["stdin_hex"].as_str() {
            hex.as_bytes()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
                .collect()
        } else {
            case["stdin"].as_str().unwrap().as_bytes().to_vec()
        }
    }
    fn run(
        input: &[u8],
        dir: &std::path::Path,
        data: &std::path::Path,
        silent: &str,
    ) -> std::process::Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_gemini-chan"))
            .args(["statusline", "ignored"])
            .env("HOME", dir)
            .env("GEMINI_CHAN_DATA_DIR", data)
            .env("GEMINI_CHAN_CACHE_DIR", dir.join("cache"))
            .env("GEMINI_CHAN_PLUGIN_DIR", dir.join("plugin"))
            .env("GEMINI_CHAN_STATUSLINE_SILENT", silent)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    }
    #[test]
    fn real_cli_matches_clock_independent_vectors() {
        let root: Value =
            serde_json::from_str(include_str!("../../gc-core/tests/vectors/statusline.json"))
                .unwrap();
        let cases = root["cases"].as_array().unwrap();
        let mut count = 0;
        for (i, case) in cases
            .iter()
            .enumerate()
            .filter(|(_, c)| c["cliSafe"] == true)
        {
            count += 1;
            let temp = tempfile::tempdir().unwrap();
            let data = temp.path().join("data");
            let input = bytes(case);
            let result = run(&input, temp.path(), &data, case["silent"].as_str().unwrap());
            assert!(result.status.success(), "case {i}: {result:?}");
            assert_eq!(
                result.stdout,
                case["stdout"].as_str().unwrap().as_bytes(),
                "stdout case {i}: {case}"
            );
            let path = data.join("cli-telemetry.json");
            if case["telemetry"].is_null() {
                assert!(!path.exists(), "unexpected telemetry case {i}");
                continue;
            }
            assert!(path.exists(), "missing telemetry case {i}");
            if case["lonely"] == true {
                continue;
            }
            let actual_bytes = fs::read(&path).unwrap();
            let mut actual: Value = serde_json::from_slice(&actual_bytes).unwrap();
            assert_eq!(
                actual_bytes,
                format!("{}\n", gc_core::json::to_js_string(&actual)).as_bytes(),
                "file format case {i}"
            );
            let expected: Value =
                serde_json::from_str(case["telemetry"].as_str().unwrap()).unwrap();
            let text = String::from_utf8_lossy(&input);
            let payload = parse_js_json(js::trim(&text)).unwrap();
            if payload.get("updatedAt").is_none() {
                actual["updatedAt"] = expected["updatedAt"].clone();
            }
            assert_eq!(
                format!("{}\n", gc_core::json::to_js_string(&actual)),
                case["telemetry"].as_str().unwrap(),
                "telemetry case {i}"
            );
        }
        assert!(count >= 50, "only {count} eligible cases");
    }
    #[test]
    fn mkdir_failure_is_silent_and_rename_failure_still_prints() {
        let temp = tempfile::tempdir().unwrap();
        let blocked = temp.path().join("file");
        fs::write(&blocked, b"file").unwrap();
        let result = run(b"{}", temp.path(), &blocked, "");
        assert!(result.status.success());
        assert_eq!(result.stdout, [0_u8; 0]);
        let data = temp.path().join("data");
        fs::create_dir_all(data.join("cli-telemetry.json")).unwrap();
        let result = run(b"{}", temp.path(), &data, "");
        assert!(result.status.success());
        assert_ne!(result.stdout, [0_u8; 0]);
    }
}
