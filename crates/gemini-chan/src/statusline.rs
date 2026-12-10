//! `gemini-chan statusline`: isolated stdin and runtime-file bridge.

use gc_core::{
    js,
    json::{self, WriteStyle},
    paths::Paths,
    runtime::{RuntimeFile, telemetry_record},
    statusline::format_line,
};
use serde_json::Value;
use std::io::{Read as _, Write as _};
use std::os::unix::fs::DirBuilderExt as _;
use std::time::{SystemTime, UNIX_EPOCH};

/// Runs the command and always returns zero, matching the JavaScript bridge.
pub fn run(_args: &[String]) -> i32 {
    let _ = process();
    0
}
fn process() -> Option<()> {
    let mut bytes = Vec::new();
    std::io::stdin().read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let text = js::trim(&text);
    if text.is_empty() {
        return None;
    }
    let value = json::parse_js_json(text)?;
    let payload = value.as_object()?;
    let paths = Paths::from_env()?;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&paths.runtime_dir)
        .ok()?;
    let now = (SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs_f64()
        * 1000.0)
        .floor();
    let telemetry = Value::Object(telemetry_record(now, payload));
    let _ = json::write_json_atomic(
        RuntimeFile::Telemetry.path(&paths),
        &telemetry,
        WriteStyle::Tui,
    );
    if std::env::var_os("GEMINI_CHAN_STATUSLINE_SILENT").is_some_and(|v| v == "1") {
        return Some(());
    }
    let state = json::read_json(RuntimeFile::HookState.path(&paths));
    if let Ok(line) = format_line(payload, state.as_ref(), now) {
        let _ = writeln!(std::io::stdout().lock(), "{line}");
    }
    Some(())
}
