//! Safe command resolution and environment preparation for quota requests.
//!
//! This module currently supports Unix path semantics. Executability checks use
//! permission bits; ACLs and privileged-user access may differ from Node's `accessSync`.
#[cfg(unix)]
use std::collections::HashSet;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

const CHILD_ENV_KEYS: &[&str] = &[
    "HOME",
    "USER",
    "LOGNAME",
    "USERPROFILE",
    "USERNAME",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "SYSTEMROOT",
    "WINDIR",
    "PROGRAMDATA",
    "TMPDIR",
    "TMP",
    "TEMP",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_CACHE_HOME",
    "XDG_STATE_HOME",
    "XDG_RUNTIME_DIR",
    "DBUS_SESSION_BUS_ADDRESS",
    "LANG",
    "LANGUAGE",
    "LC_ALL",
    "LC_CTYPE",
    "LC_COLLATE",
    "LC_MESSAGES",
    "LC_MONETARY",
    "LC_NUMERIC",
    "LC_TIME",
    "LC_ADDRESS",
    "LC_IDENTIFICATION",
    "LC_MEASUREMENT",
    "LC_NAME",
    "LC_PAPER",
    "LC_TELEPHONE",
    "TZ",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "all_proxy",
    "no_proxy",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
];
/// Absolute entries from a Unix PATH, dropping relative and empty entries.
#[must_use]
pub fn absolute_path_entries(path: &str) -> Vec<PathBuf> {
    path.split(':')
        .map(|s| s.trim().trim_matches('"'))
        .filter(|s| Path::new(s).is_absolute())
        .map(PathBuf::from)
        .collect()
}
/// Resolve `agy` without consulting relative PATH entries or the working directory.
#[cfg(unix)]
#[must_use]
pub fn resolve_agy(env: &BTreeMap<String, String>, home: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let mut dirs = Vec::new();
    if home.is_absolute() {
        dirs.push(home.join(".local/bin"));
    }
    dirs.extend(absolute_path_entries(
        env.get("PATH").map_or("", String::as_str),
    ));
    #[cfg(target_os = "macos")]
    dirs.push(PathBuf::from("/opt/homebrew/bin"));
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    dirs.push(PathBuf::from("/usr/local/bin"));
    let mut seen = HashSet::new();
    dirs.into_iter()
        .filter(|dir| seen.insert(dir.clone()))
        .map(|dir| normalize_absolute(&dir.join("agy")))
        .find(|candidate| {
            std::fs::metadata(candidate).is_ok_and(|metadata| {
                metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
            })
        })
}
#[cfg(unix)]
fn normalize_absolute(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut result = PathBuf::from("/");
    for component in path.components() {
        match component {
            Component::Normal(part) => result.push(part),
            Component::ParentDir => {
                result.pop();
            }
            _ => {}
        }
    }
    result
}
/// Build the allowlisted child environment, always providing an absolute-only PATH.
#[must_use]
pub fn child_environment(
    env: &BTreeMap<String, String>,
    command: &Path,
) -> BTreeMap<String, String> {
    let mut child: BTreeMap<String, String> = env
        .iter()
        .filter(|(key, _)| CHILD_ENV_KEYS.contains(&key.as_str()))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let mut dirs = absolute_path_entries(env.get("PATH").map_or("", String::as_str));
    if let Some(dir) = command.parent().filter(|dir| dir.is_absolute())
        && !dirs
            .iter()
            .any(|entry| entry.as_os_str() == dir.as_os_str())
    {
        dirs.push(dir.to_path_buf());
    }
    let path = dirs
        .iter()
        .filter_map(|dir| dir.to_str())
        .collect::<Vec<_>>()
        .join(":");
    child.insert("PATH".into(), path);
    child
}
