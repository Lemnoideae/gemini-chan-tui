//! Node filesystem vectors and mixed-process tests for greeting claims.
use gc_engine::sources::greeting::claim_greeting;
use serde_json::Value;
#[test]
fn greeting_claim_should_match_node_file_history() {
    let data: Value = serde_json::from_str(include_str!("vectors/greeting.json")).unwrap();
    let dir = std::env::temp_dir().join(format!("gc-p3-greeting-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("greeting.json");
    for row in data["rows"].as_array().unwrap() {
        let claimed = claim_greeting(
            &path,
            row["surface"].as_str().unwrap(),
            row["day"].as_str().unwrap(),
            row["scene"].as_str().unwrap(),
        );
        assert_eq!(claimed, row["output"].as_bool().unwrap(), "{row}");
        assert_eq!(
            gc_core::json::read_json(&path).unwrap_or(Value::Null),
            row["stored"],
            "{row}"
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn stale_and_live_locks_should_preserve_exclusion() {
    let dir = std::env::temp_dir().join(format!("gc-p3-greeting-lock-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("greeting.json");
    let lock = dir.join("greeting.json.lock");
    std::fs::write(&lock, format!("{}:1", std::process::id())).unwrap();
    assert!(!claim_greeting(&path, "desktop", "2026-01-01", "morning"));
    assert!(lock.exists());
    std::fs::write(&lock, "invalid:1").unwrap();
    assert!(claim_greeting(&path, "desktop", "2026-01-01", "morning"));
    assert!(!lock.exists());
    std::fs::write(&lock, "2147483647:1").unwrap();
    assert!(claim_greeting(&path, "desktop", "2026-01-02", "morning"));
    assert!(!lock.exists());
    std::fs::remove_dir_all(dir).unwrap();
}
#[cfg(feature = "oracle")]
#[test]
fn mixed_node_and_rust_claims_should_have_one_winner() {
    use std::process::{Command, Stdio};
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = root.join("tests/oracle/upstream/gen-greeting.mjs");
    let dir = std::env::temp_dir().join(format!("gc-p3-greeting-mixed-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("greeting.json");
    let mut nodes = Vec::new();
    for _ in 0..6 {
        nodes.push(
            Command::new("node")
                .arg(&script)
                .arg("--claim")
                .arg(&path)
                .args(["desktop", "2026-01-01", "morning"])
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
    }
    let mut threads = Vec::new();
    for _ in 0..6 {
        let path = path.clone();
        threads.push(std::thread::spawn(move || {
            claim_greeting(&path, "desktop", "2026-01-01", "morning")
        }));
    }
    let mut wins = threads
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .filter(|claimed| *claimed)
        .count();
    for node in nodes {
        let output = node.wait_with_output().unwrap();
        assert!(output.status.success());
        if output.stdout == b"true\n" {
            wins += 1;
        }
    }
    assert_eq!(wins, 1);
    std::fs::remove_dir_all(dir).unwrap();
}
#[cfg(feature = "oracle")]
#[test]
fn node_held_lock_should_block_rust_claim_until_release() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("gc-p3-greeting-held-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("greeting.json");
    let marker = dir.join("ready");
    let release = dir.join("release");
    let mut node = std::process::Command::new("node")
        .arg(root.join("tests/oracle/upstream/gen-greeting.mjs"))
        .arg("--hold")
        .arg(&path)
        .arg(&marker)
        .arg(&release)
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !marker.exists() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(marker.exists());
    let blocked = !claim_greeting(&path, "desktop", "2026-01-01", "morning");
    std::fs::write(&release, "release").unwrap();
    assert!(node.wait().unwrap().success());
    assert!(blocked);
    assert!(claim_greeting(&path, "desktop", "2026-01-01", "morning"));
    std::fs::remove_dir_all(dir).unwrap();
}
#[cfg(feature = "oracle")]
#[test]
fn greeting_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-greeting.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}
