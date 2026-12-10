//! Regenerate statusline vectors with Node when the oracle feature is enabled.
#[cfg(feature = "oracle")]
#[test]
fn statusline_vectors_match_current_node() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let status = std::process::Command::new("node")
        .arg(repo.join("tests/oracle/p2/gen-statusline.mjs"))
        .arg("--check")
        .status()
        .unwrap();
    assert!(status.success(), "gen-statusline.mjs --check failed");
}
