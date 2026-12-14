//! Hook registration in `hooks.json`, ported from `src/hook-installer.mjs` (P2 WP-E, P2-D7).
//!
//! The file is shared with other tools, so only the `gemini-chan-tui` key is touched: every other
//! key keeps its value and position, and a file that is not a JSON object is left unchanged.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::json::{WriteStyle, parse_js_json, write_json_atomic};

/// The key this crate owns in `hooks.json`; the Node TUI's `--install-hook` writes the same one, so
/// whichever ran last wins.
pub const HOOK_KEY: &str = "gemini-chan-tui";

/// The events registered, in order. Only the tool events take a matcher.
const EVENTS: [&str; 6] = [
    "SessionStart",
    "PreInvocation",
    "PreToolUse",
    "PostToolUse",
    "PostInvocation",
    "Stop",
];

/// Why `hooks.json` was not changed.
#[derive(Debug)]
pub enum InstallError {
    /// The executable path is not absolute (`Hook executable paths must be absolute`).
    NotAbsolute,
    /// The file exists but cannot be read or is not JSON (`Cannot read valid hooks JSON`).
    Unreadable,
    /// The file is JSON but not an object (`Invalid hooks file`).
    NotObject,
    /// Writing the new file failed.
    Write(io::Error),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAbsolute => f.write_str("Hook executable paths must be absolute"),
            Self::Unreadable => f.write_str("Cannot read valid hooks JSON"),
            Self::NotObject => f.write_str("Invalid hooks file"),
            Self::Write(error) => write!(f, "Cannot write hooks file: {error}"),
        }
    }
}

impl std::error::Error for InstallError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Write(error) => Some(error),
            _ => None,
        }
    }
}

/// `~/.gemini/config/hooks.json`, which no environment variable overrides.
#[must_use]
pub fn hooks_path(home: &Path) -> PathBuf {
    home.join(".gemini").join("config").join("hooks.json")
}

/// `quoteShell`: single quotes, with each `'` written as `'\''`.
#[must_use]
pub fn quote_shell(value: &str) -> String {
    format!("'{}'", value.replace('\'', r"'\''"))
}

/// The hook command line: every part quoted, joined by spaces. Node registers
/// `'<node>' '<tui-hook.mjs>'`; the Rust binary registers `'<exe>' 'hook'`.
#[must_use]
pub fn hook_command(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| quote_shell(part))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `readHooks`: `{}` when the path does not exist (or its existence cannot be checked, as with
/// `existsSync`), else the parsed object.
fn read_hooks(path: &Path) -> Result<Map<String, Value>, InstallError> {
    if !path.try_exists().unwrap_or(false) {
        return Ok(Map::new());
    }
    let bytes = std::fs::read(path).map_err(|_| InstallError::Unreadable)?;
    match parse_js_json(&String::from_utf8_lossy(&bytes)) {
        Some(Value::Object(map)) => Ok(map),
        Some(_) => Err(InstallError::NotObject),
        None => Err(InstallError::Unreadable),
    }
}

/// `installUserHook`: sets [`HOOK_KEY`] to the six events, each running `command` with a 5 second
/// timeout. `executable` is the command's program, which must be absolute.
///
/// # Errors
///
/// [`InstallError`]; the file is unchanged unless the final rename succeeded.
pub fn install_user_hook(
    hooks_path: &Path,
    executable: &Path,
    command: &str,
) -> Result<(), InstallError> {
    if !executable.is_absolute() {
        return Err(InstallError::NotAbsolute);
    }
    write_hook(hooks_path, read_hooks(hooks_path)?, command)
}

/// Replaces the Node TUI's `tui-hook.mjs` registration under [`HOOK_KEY`] with `command`, returning
/// whether the file was rewritten. A missing file, a missing key or any other command is left alone.
///
/// # Errors
///
/// [`InstallError`]; the file is unchanged unless the final rename succeeded.
pub fn migrate_legacy_user_hook(
    hooks_path: &Path,
    executable: &Path,
    command: &str,
) -> Result<bool, InstallError> {
    if !executable.is_absolute() {
        return Err(InstallError::NotAbsolute);
    }
    if !hooks_path.try_exists().unwrap_or(false) {
        return Ok(false);
    }
    let value = read_hooks(hooks_path)?;
    if !value.get(HOOK_KEY).is_some_and(runs_node_hook) {
        return Ok(false);
    }
    write_hook(hooks_path, value, command)?;
    Ok(true)
}

/// Whether any `command` string inside `value` names the Node TUI's hook script.
fn runs_node_hook(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(key, item)| {
            (key == "command" && item.as_str().is_some_and(|s| s.contains("tui-hook.mjs")))
                || runs_node_hook(item)
        }),
        Value::Array(items) => items.iter().any(runs_node_hook),
        _ => false,
    }
}

/// The value stored under [`HOOK_KEY`]: each of [`EVENTS`] running `command`.
fn hook_events(command: &str) -> Value {
    let hook = json!({"type": "command", "command": command, "timeout": 5});
    let events: Map<String, Value> = EVENTS
        .iter()
        .map(|&event| {
            let entry = if matches!(event, "PreToolUse" | "PostToolUse") {
                json!([{"matcher": "*", "hooks": [hook]}])
            } else {
                json!([hook])
            };
            (event.to_owned(), entry)
        })
        .collect();
    Value::Object(events)
}

fn write_hook(
    hooks_path: &Path,
    mut value: Map<String, Value>,
    command: &str,
) -> Result<(), InstallError> {
    // An existing key keeps its position, as a JavaScript assignment does.
    value.insert(HOOK_KEY.to_owned(), hook_events(command));
    write_json_atomic(hooks_path, &Value::Object(value), WriteStyle::Tui)
        .map_err(InstallError::Write)
}

/// `uninstallUserHook`: removes [`HOOK_KEY`], writing nothing when the file or the key is absent.
///
/// # Errors
///
/// [`InstallError`]; the file is unchanged unless the final rename succeeded.
pub fn uninstall_user_hook(hooks_path: &Path) -> Result<(), InstallError> {
    if !hooks_path.try_exists().unwrap_or(false) {
        return Ok(());
    }
    let mut value = read_hooks(hooks_path)?;
    // `shift_remove` keeps the order of the remaining keys, as `delete` does.
    if value.shift_remove(HOOK_KEY).is_none() {
        return Ok(());
    }
    write_json_atomic(hooks_path, &Value::Object(value), WriteStyle::Tui)
        .map_err(InstallError::Write)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_shell_should_escape_single_quotes() {
        assert_eq!(quote_shell("/a/it's"), r"'/a/it'\''s'");
        assert_eq!(hook_command(&["/bin/x", "hook"]), "'/bin/x' 'hook'");
    }

    #[test]
    fn install_should_reject_relative_executable_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        let path = hooks_path(dir.path());
        let result = install_user_hook(&path, Path::new("bin/x"), "x");
        assert!(matches!(result, Err(InstallError::NotAbsolute)));
        assert!(!path.exists());
    }

    const LEGACY: &str = r#"{"b":1,"gemini-chan-tui":{"Stop":[{"type":"command","command":"'/usr/bin/node' '/x/bin/tui-hook.mjs'","timeout":5}]},"a":{"command":"keep"}}"#;

    fn migrate(bytes: &str) -> (tempfile::TempDir, Result<bool, InstallError>) {
        let dir = tempfile::tempdir().unwrap();
        let path = hooks_path(dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        let result = migrate_legacy_user_hook(&path, Path::new("/bin/x"), "'/bin/x' 'hook'");
        (dir, result)
    }

    fn contents(dir: &tempfile::TempDir) -> String {
        std::fs::read_to_string(hooks_path(dir.path())).unwrap()
    }

    #[test]
    fn migrate_should_replace_a_node_hook_and_keep_other_keys_in_order() {
        let (dir, result) = migrate(LEGACY);
        assert!(matches!(result, Ok(true)));
        let value = read_hooks(&hooks_path(dir.path())).unwrap();
        assert_eq!(value.keys().collect::<Vec<_>>(), ["b", HOOK_KEY, "a"]);
        assert_eq!(value["b"], json!(1));
        assert_eq!(value["a"], json!({"command": "keep"}));
        assert_eq!(value[HOOK_KEY], hook_events("'/bin/x' 'hook'"));
    }

    #[test]
    fn migrate_should_find_a_node_hook_behind_a_matcher() {
        let (_dir, result) = migrate(
            r#"{"gemini-chan-tui":{"PreToolUse":[{"matcher":"*","hooks":[{"command":"node tui-hook.mjs"}]}]}}"#,
        );
        assert!(matches!(result, Ok(true)));
    }

    #[test]
    fn migrate_should_leave_other_files_byte_identical() {
        for bytes in [
            r#"{"gemini-chan-tui":{"Stop":[{"command":"'/bin/x' 'hook'"}]}}"#,
            r#"{"gemini-chan-tui":{"Stop":[{"command":"my-script","note":"tui-hook.mjs"}]}}"#,
            r#"{"other":{"Stop":[{"command":"node tui-hook.mjs"}]}}"#,
        ] {
            let (dir, result) = migrate(bytes);
            assert!(matches!(result, Ok(false)), "{bytes}");
            assert_eq!(contents(&dir), bytes);
        }
    }

    #[test]
    fn migrate_should_not_create_a_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = hooks_path(dir.path());
        let result = migrate_legacy_user_hook(&path, Path::new("/bin/x"), "x");
        assert!(matches!(result, Ok(false)));
        assert!(!dir.path().join(".gemini").exists());
    }

    #[test]
    fn migrate_should_report_invalid_json_without_writing() {
        let (dir, result) = migrate("{");
        assert!(matches!(result, Err(InstallError::Unreadable)));
        assert_eq!(contents(&dir), "{");
    }

    #[test]
    fn migrate_should_reject_relative_executable_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        let path = hooks_path(dir.path());
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, LEGACY).unwrap();
        let result = migrate_legacy_user_hook(&path, Path::new("bin/x"), "x");
        assert!(matches!(result, Err(InstallError::NotAbsolute)));
        assert_eq!(contents(&dir), LEGACY);
    }
}
