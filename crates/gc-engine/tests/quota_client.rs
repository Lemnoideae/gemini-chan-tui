//! Quota client integration against executable fixtures and the pinned Node implementation.
#![cfg(all(unix, feature = "oracle"))]
use gc_engine::sources::{QuotaFetcher, quota_client::AgyQuotaFetcher, quota_exec::run_command};
use serde_json::{Value, json};
use std::{collections::BTreeMap, os::unix::fs::PermissionsExt, time::Duration};
#[test]
fn quota_client_should_match_node_with_real_child_processes() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let dir = std::env::temp_dir().join(format!("gc-quota-client-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let exe = dir.join("agy");
    let node = std::env::split_paths(&std::env::var_os("PATH").unwrap())
        .map(|path| path.join("node"))
        .find(|path| path.is_file())
        .unwrap()
        .canonicalize()
        .unwrap();
    let host_env = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        .collect::<BTreeMap<_, _>>();
    let probe = root.join("tests/oracle/upstream/quota-client-probe.mjs");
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
    let available = json!({"available":true,"windows":{"geminiWeekly":{"fraction":0.5,"resetTime":"2024-01-01T00:00:00.000Z"}}});
    let unavailable = json!({"available":false,"windows":{}});
    // Ordinary functional cases are not latency benchmarks; allow scheduling slack.
    // The dedicated sleeping child retains the short deadline and explicit assertion.
    let cases = [
        (success, 2_000, available.clone()),
        (fallback, 2_000, available.clone()),
        (
            "printf '%s' 'unknown command other' >&2; exit 2".into(),
            2_000,
            unavailable.clone(),
        ),
        ("printf not-json".into(), 2_000, unavailable.clone()),
        ("yes x | head -c 270000".into(), 2_000, unavailable.clone()),
        ("sleep 1".into(), 200, unavailable),
        (
            format!("[ -z \"$PRIVATE_TOKEN\" ] || exit 8; printf '%s' '{payload}'"),
            2_000,
            available,
        ),
    ];
    for (script, timeout_ms, expected) in cases {
        std::fs::write(&exe, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let timeout = Duration::from_millis(timeout_ms);
        let mut client = AgyQuotaFetcher::new(
            env.clone(),
            &dir,
            Some(exe.clone()),
            jiff::tz::TimeZone::UTC,
            Some(timeout),
        );
        let rust = client.fetch().unwrap();
        let input = json!({"executable":exe,"env":env,"home":dir,"timeoutMs":timeout_ms});
        // The probe is independently bounded: a stalled Node process must not hang the suite.
        let output = run_command(
            &node,
            &[probe.to_str().unwrap(), &input.to_string()],
            &host_env,
            Duration::from_secs(10),
            1024 * 1024,
        )
        .unwrap_or_else(|error| panic!("Node probe failed for {script}: {error:?}"));
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let node: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(rust, expected, "Rust fixture {script}");
        assert_eq!(node, expected, "Node fixture {script}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}
