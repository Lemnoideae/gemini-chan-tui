//! Quota client integration against executable fixtures and the pinned Node implementation.
#![cfg(all(unix, feature = "oracle"))]
use gc_engine::sources::{QuotaFetcher, quota_client::AgyQuotaFetcher};
use serde_json::{Value, json};
use std::{collections::BTreeMap, os::unix::fs::PermissionsExt, time::Duration};
#[test]
fn quota_client_should_match_node_with_real_child_processes() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("gc-quota-client-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("agy");
    let env = BTreeMap::from([
        ("PATH".to_owned(), "/usr/bin:/bin".to_owned()),
        ("HOME".into(), dir.display().to_string()),
        ("TZ".into(), "UTC".into()),
        ("PRIVATE_TOKEN".into(), "must-not-leak".into()),
    ]);
    let payload = r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[{"buckets":[{"id":"gemini-weekly","remaining_fraction":0.5,"reset_time":"2024-01-01T00:00:00Z"}]}]}}}"#;
    let success = format!("printf '%s' '{payload}'");
    let fallback = format!(
        "if [ \"$1\" = usage ]; then printf '%s' 'unknown command usage' >&2; exit 2; fi; {success}"
    );
    let cases = [
        success,
        fallback,
        "printf '%s' 'unknown command other' >&2; exit 2".into(),
        "printf not-json".into(),
        "yes x | head -c 270000".into(),
        "sleep 1".into(),
        "[ -z \"$PRIVATE_TOKEN\" ] || exit 8; printf '{}'".into(),
    ];
    for script in cases {
        std::fs::write(&exe, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let timeout = Duration::from_millis(200);
        let mut client = AgyQuotaFetcher::new(
            env.clone(),
            &dir,
            Some(exe.clone()),
            jiff::tz::TimeZone::UTC,
            Some(timeout),
        );
        let rust = client.fetch().unwrap();
        let input = json!({"executable":exe,"env":env,"home":dir,"timeoutMs":200});
        let output = std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/quota-client-probe.mjs"))
            .arg(input.to_string())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let node: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(rust, node, "fixture {script}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
