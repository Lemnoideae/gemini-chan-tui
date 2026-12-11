//! Bounded subprocess behavior for quota requests.
#![cfg(unix)]
use gc_engine::sources::quota_exec::{CommandFailure, run_command};
use std::{
    collections::BTreeMap,
    path::Path,
    time::{Duration, Instant},
};
fn run(
    script: &str,
    timeout: Duration,
    limit: usize,
) -> Result<gc_engine::sources::quota_exec::CommandOutput, CommandFailure> {
    run_command(
        Path::new("/bin/sh"),
        &["-c", script],
        &BTreeMap::from([("PATH".into(), "/usr/bin:/bin".into())]),
        timeout,
        limit,
    )
}
#[test]
fn captures_stdout_stderr_and_nonzero_status() {
    let result = run(
        "printf out; printf err >&2; exit 7",
        Duration::from_secs(2),
        100,
    )
    .unwrap();
    assert_eq!(result.stdout, b"out");
    assert_eq!(result.stderr, b"err");
    assert_eq!(result.status.code(), Some(7));
}
#[test]
fn bounds_output_and_rejects_relative_commands() {
    assert!(matches!(
        run("yes x | head -c 4096", Duration::from_secs(2), 100),
        Err(CommandFailure::OutputLimit)
    ));
    assert!(matches!(
        run_command(
            Path::new("relative"),
            &[],
            &BTreeMap::new(),
            Duration::from_secs(1),
            10
        ),
        Err(CommandFailure::Io(_))
    ));
}
#[test]
fn deadline_covers_blocked_child_and_inherited_streams() {
    for script in ["sleep 2", "sleep 2 & exit 0"] {
        let start = Instant::now();
        assert!(matches!(
            run(script, Duration::from_millis(120), 1024),
            Err(CommandFailure::Timeout)
        ));
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
