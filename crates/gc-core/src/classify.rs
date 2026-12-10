//! Pure port of `src/tool-classifier.mjs`; paths and commands are never returned.

use crate::js::{self, is_whitespace};
use serde_json::Value;

/// What `classifyToolCall` returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolClass {
    /// Normalized tool name.
    pub tool: String,
    /// Fixed work phase.
    pub phase: &'static str,
    /// Fixed classification category.
    pub category: &'static str,
}

const WRITES: &str = "write_file edit_file write_to_file replace_file_content multi_replace_file_content create_file delete_file delete_files write edit patch notebook_edit";
const READS: &str = "read_file view_file read list_dir list_files view_code_item view_file_outline lookup_skills get_skill_resources quick_outline open_url open_page read_url_content webfetch browse";
const COMMANDS: &str = "run_command bash exec shell terminal command_status send_command_input";
const SEARCHES: &str =
    "grep_search find_by_name search_web grep glob find search query call_mcp_tool";
const TASKS: &str = "invoke_subagent run_workflow manage_task schedule";
const DOC_EXT: &str = ".md .mdx .markdown .txt .rst .adoc .org .tex .rtf .log .csv .tsv";
const CONFIG_EXT: &str = ".json .jsonc .yaml .yml .toml .ini .cfg .conf .xml .properties .gradle .nix .tf .hcl .lock .editorconfig";
const CMD_SEARCH: &str = "rg ripgrep grep egrep fgrep ag ack find fd fdfind which whereis";
const CMD_READ: &str =
    "cat head tail less more bat ls ll tree stat wc file jq yq ps ss lsof df du date pwd";
const CMD_RUN: &str = "node npx tsc eslint prettier vitest jest pytest python python3 gradle gradlew mvn mvnw make cmake ninja gcc g++ clang javac java kotlinc rustc deno";
const CMD_WRENCH: &str = "apt apt-get pacman yay paru dnf brew gh docker podman kubectl systemctl chmod chown ln mkdir rm mv cp tar unzip curl wget";

fn has(words: &str, word: &str) -> bool {
    words.split(' ').any(|w| w == word)
}

/// Normalize a JSON string tool name, or return an empty string for invalid values.
///
/// JS patterns: `/^(?:(?:client:|default_api:|mcp:[^:]+:)|cortex_step_type_)+/`
/// and `/^[a-z0-9_-]{1,128}$/`.
#[must_use]
pub fn normalize_tool_name(raw: Option<&Value>) -> String {
    let Some(name) = raw.and_then(Value::as_str) else {
        return String::new();
    };
    let name = js::to_lower_case(js::trim(name));
    let mut rest = name.as_str();
    loop {
        let simple = ["client:", "default_api:", "cortex_step_type_"]
            .iter()
            .find_map(|prefix| rest.strip_prefix(prefix));
        let mcp = rest
            .strip_prefix("mcp:")
            .and_then(|s| s.find(':').filter(|n| *n > 0).map(|n| &s[n + 1..]));
        match simple.or(mcp) {
            Some(next) => rest = next,
            None => break,
        }
    }
    if (1..=128).contains(&rest.len())
        && rest
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    {
        rest.to_owned()
    } else {
        String::new()
    }
}

fn get_arg<'a>(args: Option<&'a Value>, keys: &[&str]) -> &'a str {
    args.and_then(Value::as_object)
        .and_then(|obj| {
            keys.iter()
                .find_map(|key| obj.get(*key).and_then(Value::as_str))
        })
        .unwrap_or("")
}

/// JS patterns `/\\/g`, `/^(readme|changelog|history|license|contributing|todo|notes)/`,
/// and `/^(dockerfile|containerfile|\.env)/`.
fn path_kind(path: &str) -> &'static str {
    let normalized = path.replace('\\', "/");
    let name = js::to_lower_case(js::posix_basename(&normalized));
    let ext = js::posix_extname(&name);
    if has(DOC_EXT, ext)
        || [
            "readme",
            "changelog",
            "history",
            "license",
            "contributing",
            "todo",
            "notes",
        ]
        .iter()
        .any(|p| name.starts_with(p))
    {
        "doc"
    } else if has(CONFIG_EXT, ext)
        || ["dockerfile", "containerfile", ".env"]
            .iter()
            .any(|p| name.starts_with(p))
        || has(
            "makefile gnumakefile cmakelists.txt justfile .gitignore .npmrc",
            &name,
        )
    {
        "config"
    } else {
        "code"
    }
}

/// Consume a nonempty run satisfying the predicate.
fn run(s: &str, predicate: impl Fn(char) -> bool) -> Option<&str> {
    let end = s
        .char_indices()
        .find(|(_, c)| !predicate(*c))
        .map_or(s.len(), |(i, _)| i);
    (end > 0).then(|| &s[end..])
}

/// Strip the first alternative of
/// `/^(?:[A-Za-z_][A-Za-z0-9_]*=\S+\s+|env\s+|sudo\s+|nohup\s+|nice(?:\s+-n\s+\S+)?\s+|timeout\s+\S+\s+)/`.
fn strip_prefix(input: &str) -> Option<&str> {
    let bytes = input.as_bytes();
    if bytes
        .first()
        .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'_')
    {
        let end = bytes
            .iter()
            .position(|b| !b.is_ascii_alphanumeric() && *b != b'_')
            .unwrap_or(bytes.len());
        if bytes.get(end) == Some(&b'=')
            && let Some(next) =
                run(&input[end + 1..], |c| !is_whitespace(c)).and_then(|s| run(s, is_whitespace))
        {
            return Some(next);
        }
    }
    for word in ["env", "sudo", "nohup"] {
        if let Some(next) = input.strip_prefix(word).and_then(|s| run(s, is_whitespace)) {
            return Some(next);
        }
    }
    if let Some(s) = input.strip_prefix("nice") {
        let short = run(s, is_whitespace);
        let long = short
            .and_then(|s| s.strip_prefix("-n"))
            .and_then(|s| run(s, is_whitespace))
            .and_then(|s| run(s, |c| !is_whitespace(c)))
            .and_then(|s| run(s, is_whitespace));
        if long.is_some() {
            return long;
        }
        if short.is_some() {
            return short;
        }
    }
    input
        .strip_prefix("timeout")
        .and_then(|s| run(s, is_whitespace))
        .and_then(|s| run(s, |c| !is_whitespace(c)))
        .and_then(|s| run(s, is_whitespace))
}

/// JS `/^(?:\S*\/)?(?:bash|sh)\s+-c\s+(['"])([\s\S]*)\1\s*$/`.
fn unwrap_shell(input: &str) -> Option<&str> {
    let end = input
        .char_indices()
        .find(|(_, c)| is_whitespace(*c))
        .map_or(input.len(), |(i, _)| i);
    let executable = &input[..end];
    let base = executable.rsplit('/').next()?;
    if base != "bash" && base != "sh" {
        return None;
    }
    let args = run(&input[end..], is_whitespace)?.strip_prefix("-c")?;
    let body = run(args, is_whitespace)?;
    let quote = body.chars().next()?;
    if quote != '\'' && quote != '"' {
        return None;
    }
    let content = &body[1..];
    let closing = content.rfind(quote)?;
    if !content[closing + 1..].chars().all(is_whitespace) {
        return None;
    }
    Some(&content[..closing])
}

/// JS token `/\s+/` and sed flag `/^-.*i/`.
fn classify_command(command: &str) -> (&'static str, &'static str) {
    let mut input = js::trim(command);
    for _ in 0..12 {
        if let Some(next) = strip_prefix(input) {
            input = next;
            continue;
        }
        if let Some(inner) = unwrap_shell(input) {
            input = inner;
            continue;
        }
        break;
    }
    // `split(/\s+/)` preserves one empty token at either end, unlike split_whitespace.
    let mut tokens = Vec::new();
    let mut start = 0;
    let mut in_space = false;
    for (i, c) in input.char_indices() {
        if is_whitespace(c) {
            if !in_space {
                tokens.push(&input[start..i]);
            }
            in_space = true;
            start = i + c.len_utf8();
        } else {
            in_space = false;
        }
    }
    tokens.push(&input[start..]);
    let cmd = js::to_lower_case(js::posix_basename(tokens.first().copied().unwrap_or("")));
    let sub = js::to_lower_case(tokens.get(1).copied().unwrap_or(""));
    if cmd == "ast-grep" {
        return if tokens.contains(&"--update-all") {
            ("wrench", "cmd-wrench")
        } else {
            ("searching", "cmd-search")
        };
    }
    if cmd == "sed"
        && tokens
            .iter()
            .any(|t| t.starts_with('-') && t[1..].contains('i'))
    {
        return ("wrench", "cmd-wrench");
    }
    if has(CMD_SEARCH, &cmd) || (cmd == "git" && has("grep log blame", &sub)) {
        return ("searching", "cmd-search");
    }
    if has(CMD_READ, &cmd) || (cmd == "git" && has("status diff show branch tag", &sub)) {
        return ("reading", "cmd-read");
    }
    if has(CMD_WRENCH, &cmd)
        || (cmd == "git"
            && has(
                "add commit push pull fetch merge rebase cherry-pick checkout switch reset stash worktree",
                &sub,
            ))
        || (has("npm pnpm yarn bun", &cmd) && has("install ci add remove update", &sub))
        || (has("pip uv poetry", &cmd) && sub == "install")
    {
        return ("wrench", "cmd-wrench");
    }
    if has(CMD_RUN, &cmd)
        || (has("npm pnpm yarn bun", &cmd) && has("test run exec", &sub))
        || (cmd == "cargo" && has("test build check run clippy", &sub))
        || (cmd == "go" && has("test build run", &sub))
    {
        return ("running", "cmd-run");
    }
    ("running", "cmd-generic")
}

/// Classify a tool call. `None` represents JavaScript `undefined`.
#[must_use]
pub fn classify_tool_call(tool_name: Option<&Value>, args: Option<&Value>) -> ToolClass {
    let tool = normalize_tool_name(tool_name);
    let path = get_arg(
        args,
        &[
            "Path",
            "path",
            "TargetFile",
            "target_file",
            "AbsolutePath",
            "file_path",
            "filePath",
            "FilePath",
            "filename",
        ],
    );
    let kind = path_kind(path);
    let (phase, category) = if has(WRITES, &tool) {
        match kind {
            "doc" => ("notes", "write-doc"),
            "config" => ("wrench", "write-config"),
            _ => ("coding", "write-code"),
        }
    } else if has(READS, &tool) {
        (
            "reading",
            if kind == "doc" || has("open_url open_page read_url_content webfetch browse", &tool) {
                "read-doc"
            } else {
                "read-code"
            },
        )
    } else if has(COMMANDS, &tool) {
        classify_command(get_arg(
            args,
            &["CommandLine", "command", "cmd", "script", "Input"],
        ))
    } else if has(SEARCHES, &tool) {
        ("searching", "search")
    } else if has(TASKS, &tool) {
        ("running", "task")
    } else {
        ("thinking", "thinking")
    };
    ToolClass {
        tool,
        phase,
        category,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalization_and_path_order() {
        assert_eq!(
            normalize_tool_name(Some(&json!(" client:mcp:a:cortex_step_type_\u{212a} "))),
            "k"
        );
        assert_eq!(normalize_tool_name(Some(&json!("mcp::write"))), "");
        assert_eq!(path_kind("/w/CMakeLists.txt"), "doc");
        assert_eq!(path_kind("C:\\w\\README.md\\"), "doc");
    }
    #[test]
    fn command_prefix_and_shell_backtracking() {
        assert_eq!(classify_command("env=1 rg"), ("searching", "cmd-search"));
        assert_eq!(classify_command("nice -n5 rg"), ("running", "cmd-generic"));
        assert_eq!(classify_command("nice -n 5"), ("running", "cmd-generic"));
        assert_eq!(
            classify_command("nice -n 5 rg"),
            ("searching", "cmd-search")
        );
        assert_eq!(unwrap_shell("bash -c 'git log' 'x' "), Some("git log' 'x"));
        assert_eq!(
            classify_command("bash -c ' git log'"),
            ("running", "cmd-generic")
        );
        assert_eq!(
            classify_command(&format!("{}rg", "env ".repeat(12))),
            ("searching", "cmd-search")
        );
        assert_eq!(
            classify_command(&format!("{}rg", "env ".repeat(13))),
            ("running", "cmd-generic")
        );
        assert_eq!(
            classify_command(&format!("{}sh -c 'rg'", "env ".repeat(11))),
            ("searching", "cmd-search")
        );
        assert_eq!(
            classify_command(&format!("{}sh -c 'rg'", "env ".repeat(12))),
            ("running", "cmd-generic")
        );
        assert_eq!(classify_command("sed -ni x"), ("wrench", "cmd-wrench"));
    }
}
