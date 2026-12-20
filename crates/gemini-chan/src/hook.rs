//! `gemini-chan hook`: the Antigravity hook entry point, ported from `bin/tui-hook.mjs` (P2 plan
//! §3.1).
//!
//! The response goes out first and the exit code is always 0; updating the hint file is best
//! effort, as every failure in the JavaScript script is caught and ignored. Arguments are ignored.

use std::io::{Read as _, Write as _};

use gc_core::hook::build_hint;
use gc_core::js::{self, Prop};
use gc_core::json::{WriteStyle, parse_js_json, read_json, write_json_atomic};
use gc_core::paths::Paths;
use serde_json::{Map, Value};

/// Runs the command and returns the process exit code.
pub fn run(_args: &[String]) -> i32 {
    let mut input = Vec::new();
    // A read error leaves the input partial or empty; both parse as `{}` in JavaScript too.
    let _ = std::io::stdin().read_to_end(&mut input);
    let payload =
        parse_js_json(&String::from_utf8_lossy(&input)).unwrap_or(Value::Object(Map::new()));
    let event = match js::get(&payload, "hookEventName") {
        Prop::Undefined | Prop::Value(Value::Null) => js::get(&payload, "hook_event_name"),
        other => other,
    };
    // PreToolUse gets `{}`, which leaves the permission decision to Antigravity. The Node script
    // answered `{"decision":"ask"}`, but in agy 1.6.1 that wraps interactive tools such as
    // `ask_question` in a permission step, after which the answer picker never appears.
    let response: &[u8] = match event {
        Prop::Value(Value::String(s)) if s == "Stop" => b"{\"decision\":\"\"}\n",
        _ => b"{}\n",
    };
    let mut stdout = std::io::stdout().lock();
    // Like `process.stdout.write`, a closed stdout does not stop the hint update.
    let _ = stdout.write_all(response).and_then(|()| stdout.flush());
    if let Some(paths) = Paths::from_env() {
        let previous = read_json(&paths.hook_hint_path);
        if let Ok(Some(hint)) = build_hint(&payload, previous.as_ref(), now_ms()) {
            let _ = write_json_atomic(&paths.hook_hint_path, &hint, WriteStyle::Tui);
        }
    }
    0
}

/// `Date.now()`.
fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| {
            #[expect(
                clippy::cast_precision_loss,
                reason = "milliseconds since 1970 stay far below 2^53"
            )]
            let ms = d.as_millis() as f64;
            ms
        })
}
