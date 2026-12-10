//! Regenerates the JavaScript-semantics vectors with Node and requires them to equal the committed
//! file (`cargo test --features oracle`).
#[cfg(feature = "oracle")]
#[test]
fn js_vectors_should_match_current_node() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let status = std::process::Command::new("node")
        .arg(repo.join("tests/oracle/p2/gen-js.mjs"))
        .arg("--check")
        .status()
        .unwrap();
    assert!(status.success(), "gen-js.mjs --check failed");
}
