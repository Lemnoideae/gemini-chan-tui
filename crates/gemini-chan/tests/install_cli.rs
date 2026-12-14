//! End-to-end tests of `gemini-chan install-hook` and `uninstall-hook` in a temporary `HOME`.
//! With the `oracle` feature they are also compared with the Node TUI's `--install-hook` and
//! `--uninstall-hook` (which needs the upstream plugin, read only).
#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output, Stdio};

    fn hooks_path(home: &Path) -> PathBuf {
        home.join(".gemini/config/hooks.json")
    }

    fn rust(home: &Path, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_gemini-chan"))
            .args(args)
            .env("HOME", home)
            .output()
            .unwrap()
    }

    fn put(home: &Path, bytes: &[u8]) {
        let path = hooks_path(home);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }

    /// What `install-hook` must write into an empty `HOME`, spelled out rather than computed.
    fn installed_file() -> String {
        let exe = fs::canonicalize(env!("CARGO_BIN_EXE_gemini-chan")).unwrap();
        let quoted = format!("'{}'", exe.to_str().unwrap().replace('\'', r"'\''"));
        let command = serde_json::to_string(&format!("{quoted} 'hook'")).unwrap();
        let hook = format!(r#"{{"type":"command","command":{command},"timeout":5}}"#);
        let tool = format!(r#"[{{"matcher":"*","hooks":[{hook}]}}]"#);
        format!(
            r#"{{"gemini-chan-tui":{{"SessionStart":[{hook}],"PreInvocation":[{hook}],"PreToolUse":{tool},"PostToolUse":{tool},"PostInvocation":[{hook}],"Stop":[{hook}]}}}}"#
        ) + "\n"
    }

    #[test]
    fn install_should_write_the_hook_command_for_this_binary() {
        let home = tempfile::tempdir().unwrap();
        let output = rust(home.path(), &["install-hook"]);
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(output.stdout, b"User hook installed.\n");
        assert_eq!(output.stderr, b"");
        let path = hooks_path(home.path());
        assert_eq!(fs::read_to_string(&path).unwrap(), installed_file());
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn uninstall_should_restore_the_other_keys_in_order() {
        let home = tempfile::tempdir().unwrap();
        put(home.path(), br#"{"b":1,"gemini-chan-tui":0,"a":2}"#);
        assert_eq!(rust(home.path(), &["install-hook"]).status.code(), Some(0));
        let output = rust(home.path(), &["uninstall-hook"]);
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(output.stdout, b"User hook removed.\n");
        assert_eq!(
            fs::read_to_string(hooks_path(home.path())).unwrap(),
            "{\"b\":1,\"a\":2}\n"
        );
    }

    #[test]
    fn uninstall_should_not_create_a_missing_file() {
        let home = tempfile::tempdir().unwrap();
        let output = rust(home.path(), &["uninstall-hook"]);
        assert_eq!(output.status.code(), Some(0));
        assert_eq!(output.stdout, b"User hook removed.\n");
        assert!(!home.path().join(".gemini").exists());
    }

    #[test]
    fn install_should_fail_without_touching_an_invalid_file() {
        let home = tempfile::tempdir().unwrap();
        put(home.path(), b"{");
        let output = rust(home.path(), &["install-hook"]);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(output.stdout, b"");
        assert_eq!(
            output.stderr,
            b"gemini-chan: Cannot read valid hooks JSON\n"
        );
        assert_eq!(fs::read(hooks_path(home.path())).unwrap(), b"{");
    }

    /// Starts `tui` without a controlling terminal, so it fails when it reaches the terminal setup
    /// and cannot switch the developer's terminal to raw mode.
    fn start_tui(home: &Path) -> Output {
        Command::new("setsid")
            .arg("--wait")
            .arg(env!("CARGO_BIN_EXE_gemini-chan"))
            .arg("tui")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", home)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    #[test]
    fn tui_start_should_migrate_a_node_hook() {
        let home = tempfile::tempdir().unwrap();
        put(
            home.path(),
            br#"{"b":1,"gemini-chan-tui":{"Stop":[{"type":"command","command":"'node' '/x/tui-hook.mjs'"}]},"a":2}"#,
        );
        let output = start_tui(home.path());
        let installed = installed_file();
        let hook = installed.trim_end().strip_prefix('{').unwrap();
        let hook = hook.strip_suffix('}').unwrap();
        assert_eq!(
            fs::read_to_string(hooks_path(home.path())).unwrap(),
            format!("{{\"b\":1,{hook},\"a\":2}}\n")
        );
        assert!(!String::from_utf8_lossy(&output.stderr).contains("migration"));
    }

    #[test]
    fn tui_start_should_not_touch_other_hooks() {
        let home = tempfile::tempdir().unwrap();
        let bytes: &[u8] = br#"{ "gemini-chan-tui": { "Stop": [{ "command": "mine" }] } }"#;
        put(home.path(), bytes);
        start_tui(home.path());
        assert_eq!(fs::read(hooks_path(home.path())).unwrap(), bytes);
    }

    #[test]
    fn unknown_option_should_exit_2_without_writing() {
        let home = tempfile::tempdir().unwrap();
        for command in ["install-hook", "uninstall-hook"] {
            let output = rust(home.path(), &[command, "--bogus"]);
            assert_eq!(output.status.code(), Some(2));
            assert_eq!(output.stderr, b"Unknown option: --bogus\n");
        }
        assert!(!home.path().join(".gemini").exists());
    }

    #[cfg(feature = "oracle")]
    mod oracle {
        use super::*;
        use serde_json::Value;

        fn node(home: &Path, flag: &str) -> Output {
            let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
            let plugin = std::env::var_os("GEMINI_CHAN_PLUGIN_DIR").map_or_else(
                || {
                    std::env::home_dir()
                        .unwrap()
                        .join(".gemini/config/plugins/gemini-chan")
                },
                PathBuf::from,
            );
            Command::new("node")
                .arg(repo.join("bin/gemini-chan-tui.mjs"))
                .arg(flag)
                .env("HOME", home)
                .env("GEMINI_CHAN_PLUGIN_DIR", plugin)
                .output()
                .unwrap()
        }

        /// The file with every hook command replaced, since the two register different programs.
        fn normalized(home: &Path) -> Option<String> {
            fn walk(value: &mut Value) {
                match value {
                    Value::Object(map) => {
                        for (key, item) in map.iter_mut() {
                            if key == "command" && item.is_string() {
                                *item = Value::from("<command>");
                            } else {
                                walk(item);
                            }
                        }
                    }
                    Value::Array(items) => items.iter_mut().for_each(walk),
                    _ => {}
                }
            }
            let bytes = fs::read(hooks_path(home)).ok()?;
            let Some(mut value) = gc_core::json::parse_js_json(&String::from_utf8_lossy(&bytes))
            else {
                return Some(String::from_utf8_lossy(&bytes).into_owned());
            };
            walk(&mut value);
            Some(gc_core::json::to_js_string(&value))
        }

        #[test]
        fn install_and_uninstall_should_match_the_node_tui() {
            let starts: [Option<&[u8]>; 6] = [
                None,
                Some(b"{}"),
                Some(br#"{"z":1,"gemini-chan-tui":{"Stop":[]},"2":true,"a":[null]}"#),
                Some(b"{"),
                Some(b"[]"),
                Some(b"\xef\xbb\xbf{}"),
            ];
            for start in starts {
                for (flag, command) in [
                    ("--install-hook", "install-hook"),
                    ("--uninstall-hook", "uninstall-hook"),
                ] {
                    let (js_home, rs_home) =
                        (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
                    if let Some(bytes) = start {
                        put(js_home.path(), bytes);
                        put(rs_home.path(), bytes);
                    }
                    let (js, rs) = (node(js_home.path(), flag), rust(rs_home.path(), &[command]));
                    let context = format!("{command} on {:?}", start.map(String::from_utf8_lossy));
                    assert_eq!(rs.status.code(), js.status.code(), "{context}: exit code");
                    assert_eq!(rs.stdout, js.stdout, "{context}: stdout");
                    assert_eq!(
                        normalized(rs_home.path()),
                        normalized(js_home.path()),
                        "{context}: file"
                    );
                }
            }
        }
    }
}
