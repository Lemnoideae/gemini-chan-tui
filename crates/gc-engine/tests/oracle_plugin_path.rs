//! Ensure P3 oracle scripts use the application plugin-path precedence.
#![cfg(feature = "oracle")]

#[test]
fn oracle_plugin_path_should_cover_default_empty_and_override() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let status = std::process::Command::new("node")
        .arg("--test")
        .arg(root.join("tests/oracle/upstream/plugin-path.test.mjs"))
        .status()
        .unwrap();
    assert!(status.success());
}
