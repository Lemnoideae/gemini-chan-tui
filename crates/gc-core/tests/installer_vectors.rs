//! Replays `tests/vectors/installer.json` (what `installUserHook` and `uninstallUserHook` did in
//! Node) against `gc_core::installer`, in the same temporary layout.
#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    use std::path::Path;

    use gc_core::installer::{self, InstallError};
    use serde_json::Value;

    fn hex(text: &str) -> Vec<u8> {
        (0..text.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
            .collect()
    }

    /// Builds the case's starting state, runs `action` and checks the outcome against `expected`.
    fn replay(
        case: &Value,
        expected: &Value,
        action: impl FnOnce(&Path) -> Result<(), InstallError>,
    ) {
        let name = case["name"].as_str().unwrap();
        let home = tempfile::tempdir().unwrap();
        let path = installer::hooks_path(home.path());
        let config = path.parent().unwrap();
        let setup = case["setup"].as_str().unwrap();
        let before = case["before"].as_str().map(hex);
        if setup != "no-parent" {
            fs::create_dir_all(config).unwrap();
        }
        match setup {
            "file" => fs::write(&path, before.as_deref().unwrap()).unwrap(),
            "dir" => fs::create_dir(&path).unwrap(),
            "dangling" => symlink("missing-target.json", &path).unwrap(),
            _ => {}
        }

        let error = action(&path).err().map(|error| error.to_string());
        assert_eq!(
            error.as_deref(),
            expected["error"].as_str(),
            "{name}: error"
        );

        let metadata = fs::symlink_metadata(&path).ok();
        let kind = metadata.as_ref().map(|m| {
            if m.file_type().is_symlink() {
                "symlink"
            } else if m.is_dir() {
                "dir"
            } else {
                "file"
            }
        });
        assert_eq!(kind, expected["kind"].as_str(), "{name}: kind");
        if kind != Some("file") {
            return;
        }
        let after = fs::read(&path).unwrap();
        let expected_after = hex(expected["after"].as_str().unwrap());
        assert!(
            after == expected_after,
            "{name}: content\n  rust: {}\n  node: {}",
            String::from_utf8_lossy(&after),
            String::from_utf8_lossy(&expected_after)
        );
        // Only a written file has a mode set by the writer; an untouched one keeps the umask default.
        if before.as_deref() != Some(after.as_slice()) {
            let mode = metadata.unwrap().permissions().mode() & 0o777;
            assert_eq!(
                Some(u64::from(mode)),
                expected["mode"].as_u64(),
                "{name}: mode"
            );
        }
        if let Some(config_mode) = expected["configMode"].as_u64() {
            let mode = fs::metadata(config).unwrap().permissions().mode() & 0o777;
            assert_eq!(
                u64::from(mode),
                config_mode,
                "{name}: config directory mode"
            );
        }
    }

    fn cases() -> Vec<Value> {
        let vectors: Value = serde_json::from_str(include_str!("vectors/installer.json")).unwrap();
        let cases = vectors["cases"].as_array().unwrap().clone();
        assert!(cases.len() >= 100, "too few installer vectors");
        cases
    }

    /// The Node outcome, or for a documented parser difference the outcome Rust must have instead.
    fn expected<'a>(case: &'a Value, operation: &str) -> &'a Value {
        case.get("rust")
            .map_or(&case[operation], |rust| &rust[operation])
    }

    #[test]
    fn install_should_match_node_for_every_vector() {
        for case in cases() {
            let node = case["node"].as_str().unwrap();
            let command = installer::hook_command(&[node, case["script"].as_str().unwrap()]);
            replay(&case, expected(&case, "install"), |path| {
                installer::install_user_hook(path, Path::new(node), &command)
            });
        }
    }

    #[test]
    fn uninstall_should_match_node_for_every_vector() {
        for case in cases() {
            replay(
                &case,
                expected(&case, "uninstall"),
                installer::uninstall_user_hook,
            );
        }
    }

    #[test]
    fn divergences_should_be_only_the_documented_parser_cases() {
        let names: Vec<String> = cases()
            .iter()
            .filter(|case| case.get("divergence").is_some())
            .map(|case| case["name"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(
            names,
            ["number overflow", "deep nesting", "lone surrogate escape"]
        );
    }

    #[test]
    fn install_should_be_idempotent() {
        let home = tempfile::tempdir().unwrap();
        let path = installer::hooks_path(home.path());
        let command = installer::hook_command(&["/bin/gemini-chan", "hook"]);
        installer::install_user_hook(&path, Path::new("/bin/gemini-chan"), &command).unwrap();
        let first = fs::read(&path).unwrap();
        installer::install_user_hook(&path, Path::new("/bin/gemini-chan"), &command).unwrap();
        assert_eq!(fs::read(&path).unwrap(), first);
    }
}
