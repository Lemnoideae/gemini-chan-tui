//! Count configured skills and enabled MCP servers.
use serde_json::Value;
use std::{collections::HashSet, ffi::OsString, path::Path};

/// Counts shown in the context summary.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CustomizationCounts {
    /// Distinct skill names with a `SKILL.md` file.
    pub skills_count: usize,
    /// Distinct discovered or configured MCP names, excluding disabled entries.
    pub mcp_count: usize,
}
fn entries(path: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    std::fs::read_dir(path)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
}
/// Read host and user customization counts without caching.
///
/// Entries with non-Unicode names are ignored rather than Node's replacement-character decoding.
#[must_use]
pub fn customization_counts(app_data: &Path, home: &Path) -> CustomizationCounts {
    let config = home.join(".gemini/config");
    let mut roots = vec![config.join("skills"), app_data.join("builtin/skills")];
    roots.extend(entries(&config.join("plugins")).map(|entry| entry.path().join("skills")));
    let mut skills = HashSet::<OsString>::new();
    for root in roots {
        for entry in entries(&root) {
            let name = entry.file_name();
            if name.to_str().is_some() && entry.path().join("SKILL.md").is_file() {
                skills.insert(name);
            }
        }
    }
    let configured = gc_core::json::read_json(&config.join("mcp_config.json"))
        .and_then(|value| value.get("mcpServers").and_then(Value::as_object).cloned())
        .unwrap_or_default();
    let mut servers = HashSet::<String>::new();
    for entry in entries(&app_data.join("mcp")) {
        if entry.file_type().is_ok_and(|kind| kind.is_dir())
            && let Some(name) = entry.file_name().to_str()
        {
            servers.insert(name.to_owned());
        }
    }
    servers.extend(configured.keys().cloned());
    let enabled = servers
        .iter()
        .filter(|name| {
            configured
                .get(*name)
                .and_then(|value| value.get("disabled"))
                != Some(&Value::Bool(true))
        })
        .count();
    CustomizationCounts {
        skills_count: skills.len(),
        mcp_count: enabled,
    }
}
