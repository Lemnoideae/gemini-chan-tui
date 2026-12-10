//! Atomic JSON file writes in the format of the file's JavaScript owner (P1 plan §3.2, P1-D3).

use std::ffi::OsString;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::to_js_string;

/// Which JavaScript writer produced the file, and therefore its exact bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WriteStyle {
    /// Files owned by the TUI (`writeJsonAtomic`, `src/paths.mjs`): `JSON.stringify(value) + '\n'`.
    Tui,
    /// Files owned by the upstream plugin (`writeJson`, `scripts/runtime-paths.mjs`):
    /// `JSON.stringify(value)` with no trailing newline.
    Upstream,
}

/// Writes `value` to `path` through a temporary file in the same directory and a rename.
///
/// Missing parent directories are created with mode 0700 and the file with mode 0600 (both
/// before the umask), as both JavaScript writers do. A failed write removes the temporary file.
/// Like the JavaScript writers, this does not fsync.
///
/// The temporary name is `<path>.<pid>.<ms>.<seq>.tmp`, opened with `O_CREAT | O_EXCL`: the
/// upstream scheme, used for both styles because the name never outlives the call.
///
/// # Errors
///
/// Returns the I/O error of the directory creation, temporary file write or rename.
pub fn write_json_atomic(path: &Path, value: &Value, style: WriteStyle) -> io::Result<()> {
    let mut bytes = to_js_string(value);
    if style == WriteStyle::Tui {
        bytes.push('\n');
    }
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    }
    let temporary = temporary_path(path);
    let result =
        write_new(&temporary, bytes.as_bytes()).and_then(|()| fs::rename(&temporary, path));
    if result.is_err() {
        // Best effort, as in JavaScript: the original error is the one worth reporting.
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)
}

fn temporary_path(path: &Path) -> PathBuf {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    let sequence = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let mut name = OsString::from(path.as_os_str());
    name.push(format!(".{}.{millis}.{sequence}.tmp", std::process::id()));
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use serde_json::json;

    use super::*;

    fn mode(path: &Path) -> u32 {
        fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    fn entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn tui_style_should_end_with_newline() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tui-config.json");
        write_json_atomic(&path, &json!({"scale": 1.0}), WriteStyle::Tui).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"{\"scale\":1}\n");
    }

    #[test]
    fn upstream_style_should_have_no_trailing_newline() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        write_json_atomic(&path, &json!([1e21]), WriteStyle::Upstream).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"[1e+21]");
    }

    #[test]
    fn write_should_create_private_parent_dirs_and_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a/b/f.json");
        write_json_atomic(&path, &json!({}), WriteStyle::Tui).unwrap();
        let modes = [dir.path().join("a"), dir.path().join("a/b"), path].map(|p| mode(&p));
        assert_eq!(modes, [0o700, 0o700, 0o600]);
    }

    #[test]
    fn write_should_replace_existing_file_and_leave_no_temporary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.json");
        fs::write(&path, "old contents").unwrap();
        write_json_atomic(&path, &json!(true), WriteStyle::Upstream).unwrap();
        assert_eq!(
            (fs::read_to_string(&path).unwrap(), entries(dir.path())),
            ("true".to_owned(), vec!["f.json".to_owned()])
        );
    }

    #[test]
    fn failed_rename_should_remove_temporary_and_keep_target() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("target");
        fs::create_dir(&path).unwrap();
        fs::write(path.join("keep"), "x").unwrap();
        let error = write_json_atomic(&path, &json!(1), WriteStyle::Tui).unwrap_err();
        assert_eq!(
            (error.kind(), entries(dir.path()), entries(&path)),
            (
                io::ErrorKind::IsADirectory,
                vec!["target".to_owned()],
                vec!["keep".to_owned()]
            )
        );
    }
}
