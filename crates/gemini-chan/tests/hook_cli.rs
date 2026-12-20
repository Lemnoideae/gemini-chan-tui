//! End-to-end tests of `gemini-chan hook` against the Node script's recorded behavior
//! (`cli` in `crates/gc-core/tests/vectors/hook.json`, recorded from the Node hook).
#[cfg(test)]
mod tests {
    use serde_json::Value;
    use std::io::Write as _;
    use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _, PermissionsExt as _};
    use std::process::{Command, Stdio};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    fn now_ms() -> u64 {
        u64::try_from(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis(),
        )
        .unwrap()
    }

    /// Replaces the run's own timestamp with the one Node ran with, when the file was rewritten
    /// (its top-level `updatedAt` falls inside the run).
    fn normalize(bytes: Vec<u8>, from: u64, to: u64, node_now: u64) -> Vec<u8> {
        let written = serde_json::from_slice::<Value>(&bytes)
            .ok()
            .and_then(|v| v["updatedAt"].as_u64())
            .filter(|t| (from..=to).contains(t));
        match written {
            Some(t) => String::from_utf8(bytes)
                .unwrap()
                .replace(&t.to_string(), &node_now.to_string())
                .into_bytes(),
            None => bytes,
        }
    }

    /// The Node hook's recorded `{"decision":"ask"}` for `PreToolUse` is an intended difference:
    /// in agy 1.6.1 it put a permission step in front of `ask_question`, and the answer picker
    /// then never appeared. The Rust hook answers `{}` and leaves the decision to agy.
    fn expected_stdout(recorded: &str) -> &str {
        if recorded == "{\"decision\":\"ask\"}\n" {
            "{}\n"
        } else {
            recorded
        }
    }

    /// Runs `gemini-chan hook` on `stdin` with an empty data directory and returns its stdout.
    fn hook_stdout(stdin: &[u8]) -> Vec<u8> {
        let home = tempfile::tempdir().unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_gemini-chan"))
            .arg("hook")
            .env_clear()
            .env("HOME", home.path())
            .env("GEMINI_CHAN_DATA_DIR", home.path().join("data"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin).unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(0));
        output.stdout
    }

    #[test]
    fn pre_tool_use_should_leave_the_permission_decision_to_antigravity() {
        // Any `decision` here (even "ask") makes agy add a permission step, which hid the
        // `ask_question` answer picker. Both payload key spellings are covered.
        for event_key in ["hookEventName", "hook_event_name"] {
            for tool in ["ask_question", "run_command", "view_file"] {
                let stdin = serde_json::json!({ event_key: "PreToolUse", "toolName": tool });
                let stdout = hook_stdout(stdin.to_string().as_bytes());
                let response: Value = serde_json::from_slice(&stdout).unwrap();
                assert_eq!(
                    response,
                    serde_json::json!({}),
                    "{event_key} PreToolUse {tool}: {}",
                    String::from_utf8_lossy(&stdout)
                );
            }
        }
    }

    /// Runs one vector and returns a description of every difference.
    fn replay(case: &Value, node_now: u64) -> Vec<String> {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("data");
        let path = data.join("tui-hook-hint.json");
        let setup = case["setup"].as_str().unwrap();
        if setup != "no-data-dir" {
            std::fs::DirBuilder::new()
                .mode(0o700)
                .create(&data)
                .unwrap();
        }
        if let (Some(before), "file") = (case["before"].as_str(), setup) {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&path)
                .unwrap()
                .write_all(&hex(before))
                .unwrap();
        }
        if setup == "dir" {
            std::fs::create_dir(&path).unwrap();
        }
        let from = now_ms();
        let mut child = Command::new(env!("CARGO_BIN_EXE_gemini-chan"))
            .arg("hook")
            .env_clear()
            .env("HOME", home.path())
            .env("GEMINI_CHAN_DATA_DIR", &data)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&hex(case["stdin"].as_str().unwrap()))
            .unwrap();
        let output = child.wait_with_output().unwrap();
        let to = now_ms();
        let expected = &case["expected"];
        let mut diffs = Vec::new();
        if output.status.code()
            != expected["status"]
                .as_i64()
                .and_then(|c| i32::try_from(c).ok())
        {
            diffs.push(format!("status {:?}", output.status.code()));
        }
        if output.stdout != expected_stdout(expected["stdout"].as_str().unwrap()).as_bytes() {
            diffs.push(format!(
                "stdout {:?}",
                String::from_utf8_lossy(&output.stdout)
            ));
        }
        if !output.stderr.is_empty() {
            diffs.push(format!(
                "stderr {:?}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        let file = if setup == "dir" {
            None
        } else {
            std::fs::read(&path).ok()
        };
        let after = file.map(|bytes| normalize(bytes, from, to, node_now));
        if after != expected["after"].as_str().map(hex) {
            diffs.push(format!(
                "file {:?}",
                after.map(|b| String::from_utf8_lossy(&b).into_owned())
            ));
        }
        if let Some(mode) = expected["mode"].as_u64() {
            let actual = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            if u64::from(actual) != mode {
                diffs.push(format!("mode {actual:o}"));
            }
        }
        if setup == "dir" && !path.is_dir() {
            diffs.push("hint directory replaced".into());
        }
        diffs
    }

    #[test]
    fn hook_should_match_node_for_every_cli_vector() {
        let data: Value =
            serde_json::from_str(include_str!("../../gc-core/tests/vectors/hook.json")).unwrap();
        let node_now = data["now"].as_u64().unwrap();
        let cases = data["cli"].as_array().unwrap();
        assert!(cases.len() >= 50, "{} CLI vectors", cases.len());
        let failures: Vec<String> = cases
            .iter()
            .filter_map(|case| {
                let diffs = replay(case, node_now);
                (!diffs.is_empty()).then(|| format!("{}: {}", case["name"], diffs.join("; ")))
            })
            .collect();
        assert!(
            failures.is_empty(),
            "{} of {} differ:\n{}",
            failures.len(),
            cases.len(),
            failures.join("\n")
        );
    }
}
