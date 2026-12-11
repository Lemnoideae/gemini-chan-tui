//! Scripted Node vectors for background monitor lifecycle.
use gc_engine::sources::{BackgroundTaskSource, background::BackgroundMonitor};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
#[test]
fn background_monitor_should_match_node_probe_schedule() {
    let data: Value = serde_json::from_str(include_str!("vectors/background.json")).unwrap();
    let calls = Rc::new(RefCell::new(Vec::<Value>::new()));
    let result = Rc::new(Cell::new(false));
    let mut monitor = BackgroundMonitor::new({
        let calls = Rc::clone(&calls);
        let result = Rc::clone(&result);
        move |hint: Option<&str>, start: f64, now: f64| {
            calls
                .borrow_mut()
                .push(json!({"tasksDirHint":hint,"backgroundStartedAt":start,"now":now}));
            result.get()
        }
    });
    for row in data["rows"].as_array().unwrap() {
        calls.borrow_mut().clear();
        result.set(row["probe"].as_bool().unwrap());
        let output = monitor.is_active(
            row.get("hint"),
            row["running"].as_bool().unwrap(),
            row["now"].as_f64().unwrap(),
        );
        assert_eq!(output, row["output"].as_bool().unwrap(), "{row}");
        let actual = Value::Array(calls.borrow().clone());
        assert_eq!(
            gc_core::json::to_js_string(&actual),
            gc_core::json::to_js_string(&row["probes"]),
            "{row}"
        );
    }
}
#[test]
fn host_probe_should_check_task_log_mtime_window() {
    use gc_engine::sources::background::probe_background_tasks;
    let dir = std::env::temp_dir().join(format!("gc-p3-background-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("task-test.log"), b"active").unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
        * 1000.0;
    let hint = dir.to_str().unwrap();
    assert!(probe_background_tasks(Some(hint), now + 1000.0));
    assert!(!probe_background_tasks(Some(hint), now + 61_000.0));
    std::fs::remove_file(dir.join("task-test.log")).unwrap();
    let target = std::fs::File::create(dir.join("target")).unwrap();
    target
        .set_times(
            std::fs::FileTimes::new()
                .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(120)),
        )
        .unwrap();
    drop(target);
    std::os::unix::fs::symlink(dir.join("target"), dir.join("task-link.log")).unwrap();
    assert!(!probe_background_tasks(Some(hint), now + 1000.0));
    std::fs::remove_dir_all(dir).unwrap();
}
#[cfg(target_os = "linux")]
#[test]
fn host_probe_should_find_open_stale_task_log_in_proc() {
    use gc_engine::sources::background::probe_background_tasks;
    let root = std::env::temp_dir().join(format!("gc-p3-proc-{}", std::process::id()));
    let tasks = root.join(".system_generated/tasks");
    std::fs::create_dir_all(&tasks).unwrap();
    let tasks = tasks.canonicalize().unwrap();
    let log = std::fs::File::create(tasks.join("task-open.log")).unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
        * 1000.0
        + 61_000.0;
    let hint = tasks.to_str().unwrap();
    #[cfg(feature = "oracle")]
    let node_probe = || {
        let script = "import {probeBackgroundTasks} from './src/background-tasks.mjs'; console.log(probeBackgroundTasks({tasksDirHint: process.argv[1], now: Number(process.argv[2])}))";
        let output = std::process::Command::new("node")
            .current_dir(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
            .args(["--input-type=module", "-e", script, hint, &now.to_string()])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim() == "true"
    };
    assert!(probe_background_tasks(Some(hint), now));
    #[cfg(feature = "oracle")]
    assert!(node_probe());
    drop(log);
    assert!(!probe_background_tasks(Some(hint), now));
    #[cfg(feature = "oracle")]
    assert!(!node_probe());
    std::fs::remove_dir_all(root).unwrap();
}
#[cfg(feature = "oracle")]
#[test]
fn background_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-background.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}
