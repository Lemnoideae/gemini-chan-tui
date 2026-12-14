//! Context directory discovery tests.
#[cfg(feature = "oracle")]
use gc_engine::sources::context_dirs::find_app_data_dirs;
use gc_engine::sources::context_dirs::find_host_app_data;
#[test]
fn sidecar_scope_should_be_found_before_brain_exists() {
    let dir = std::env::temp_dir().join(format!("gc-context-scope-{}", std::process::id()));
    let path = dir.join("sidecar_data/deep/file");
    assert_eq!(find_host_app_data(Some(&path)), Some(dir));
    assert_eq!(find_host_app_data(None), None);
}
#[cfg(feature = "oracle")]
#[test]
fn directory_discovery_should_match_node() {
    use serde_json::{Value, json};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("gc-context-dirs-{}", std::process::id()));
    let home = dir.join("home");
    let host = dir.join("host");
    for path in [
        home.join(".gemini/z/brain"),
        home.join(".gemini/a/brain"),
        host.join("brain"),
    ] {
        std::fs::create_dir_all(path).unwrap();
    }
    for data in [
        host.join("sidecar_data/deep"),
        dir.join("other/sidecar_data/deep"),
        dir.join("unknown"),
        host.join("brain/subdir"),
    ] {
        let input = json!({"dataDir":data,"home":home});
        let output = std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/context-dirs-probe.mjs"))
            .arg(input.to_string())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let node: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(json!(find_host_app_data(Some(&data))), node["host"]);
        assert_eq!(json!(find_app_data_dirs(Some(&data), &home)), node["dirs"]);
    }
    std::fs::remove_dir_all(dir).unwrap();
}
