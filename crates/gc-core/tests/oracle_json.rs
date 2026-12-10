//! Oracle check: the committed vectors must equal a fresh run of the Node generator.
//!
//! Runs only with `--features oracle` because it needs `node` on `PATH`.
#![cfg(feature = "oracle")]

use std::path::Path;
use std::process::Command;

#[test]
fn committed_vectors_should_match_fresh_node_output() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/oracle/p1/gen-json.mjs");
    let output = Command::new("node").arg(&script).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        include_str!("vectors/json_stringify.json"),
        "regenerate with: node tests/oracle/p1/gen-json.mjs > crates/gc-core/tests/vectors/json_stringify.json"
    );
}
