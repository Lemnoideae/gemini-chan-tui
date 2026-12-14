//! Tests for safe Unix quota command setup.
#![cfg(unix)]
#[cfg(feature = "oracle")]
use gc_engine::sources::quota_command::resolve_agy;
use gc_engine::sources::quota_command::{absolute_path_entries, child_environment};
#[cfg(feature = "oracle")]
use serde_json::{Value, json};
#[cfg(feature = "oracle")]
use std::os::unix::fs::PermissionsExt;
use std::{collections::BTreeMap, path::PathBuf};

#[test]
fn paths_and_environment_should_reject_relative_and_secret_entries() {
    let paths = absolute_path_entries(".: /opt/bin :\"/quoted/bin\":relative::/usr/bin");
    assert_eq!(
        paths,
        vec![
            PathBuf::from("/opt/bin"),
            PathBuf::from("/quoted/bin"),
            PathBuf::from("/usr/bin")
        ]
    );
    let env = BTreeMap::from([
        ("PATH".into(), ".:/usr/bin".into()),
        ("HOME".into(), "/home/alice".into()),
        ("TOKEN".into(), "secret".into()),
        ("http_proxy".into(), "http://proxy".into()),
    ]);
    let child = child_environment(&env, std::path::Path::new("/opt/agy/bin/agy"));
    assert_eq!(child["PATH"], "/usr/bin:/opt/agy/bin");
    assert_eq!(child["HOME"], "/home/alice");
    assert!(!child.contains_key("TOKEN"));
    assert!(child.contains_key("http_proxy"));
}
#[cfg(feature = "oracle")]
#[test]
fn unix_command_resolution_and_environment_should_match_node() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("gc-quota-command-{}", std::process::id()));
    let home = dir.join("home");
    let preferred = home.join(".local/bin");
    let alternate = dir.join("alternate");
    std::fs::create_dir_all(&preferred).unwrap();
    std::fs::create_dir_all(&alternate).unwrap();
    for file in [preferred.join("agy"), alternate.join("agy")] {
        std::fs::write(&file, "#!/bin/sh\nexit 0\n").unwrap();
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let env = BTreeMap::from([
        (
            "PATH".to_owned(),
            format!("relative:\"{}\":/usr/bin", alternate.display()),
        ),
        ("HOME".into(), home.display().to_string()),
        ("TOKEN".into(), "secret".into()),
        ("LANG".into(), "C".into()),
    ]);
    let command = alternate.join("agy");
    for remove_preferred in [false, true] {
        if remove_preferred {
            std::fs::remove_file(preferred.join("agy")).unwrap();
        }
        let input = json!({"env":env,"home":home,"executable":command});
        let output = std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/quota-command-probe.mjs"))
            .arg(input.to_string())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let node: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(json!(resolve_agy(&env, &home)), node["resolved"]);
        assert_eq!(
            json!(child_environment(&env, &command)),
            node["call"]["env"]
        );
        assert_eq!(node["call"]["args"], json!(["usage", "--json"]));
    }
    std::fs::remove_dir_all(dir).unwrap();
}
