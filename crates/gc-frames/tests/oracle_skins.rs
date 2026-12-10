//! Oracle check: the committed skin vectors must equal a fresh run of the Node generator against
//! the installed upstream plugin (`GEMINI_CHAN_PLUGIN_DIR` or the default location).
//!
//! Runs only with `--features oracle` because it needs `node` and the plugin.
#![cfg(feature = "oracle")]

use std::path::Path;
use std::process::Command;

#[test]
fn committed_skin_vectors_should_match_fresh_node_output() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle/p1/gen-skins.mjs");
    let output = Command::new("node").arg(&script).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        include_str!("vectors/skins.json"),
        "regenerate with: node tests/oracle/p1/gen-skins.mjs > crates/gc-frames/tests/vectors/skins.json"
    );
}
