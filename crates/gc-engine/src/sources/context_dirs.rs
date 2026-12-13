//! Discovery of host context app-data directories.
use std::path::{Component, Path, PathBuf};
fn absolute(path: &Path) -> Option<PathBuf> {
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    let mut normalized = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                normalized.pop();
            }
            Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }
    Some(normalized)
}
/// Find an ancestor containing `brain`, or the parent of `sidecar_data`.
#[must_use]
pub fn find_host_app_data(data_dir: Option<&Path>) -> Option<PathBuf> {
    let dir = data_dir.filter(|p| !p.as_os_str().is_empty())?;
    let mut dir = absolute(dir)?;
    loop {
        if dir.join("brain").is_dir() {
            return Some(dir);
        }
        if dir.file_name().is_some_and(|name| name == "sidecar_data") {
            return dir.parent().map(Path::to_path_buf);
        }
        if !dir.pop() {
            return None;
        }
    }
}
/// Prefer the host directory when its `brain` exists; otherwise list sorted local installations.
#[must_use]
pub fn find_app_data_dirs(data_dir: Option<&Path>, home: &Path) -> Vec<PathBuf> {
    if let Some(host) = find_host_app_data(data_dir)
        && host.join("brain").is_dir()
    {
        return vec![host];
    }
    let root = home.join(".gemini");
    let mut dirs = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.to_str().is_some() && path.join("brain").is_dir())
        .collect::<Vec<_>>();
    dirs.sort_by(|a, b| {
        a.to_string_lossy()
            .encode_utf16()
            .cmp(b.to_string_lossy().encode_utf16())
    });
    dirs
}
