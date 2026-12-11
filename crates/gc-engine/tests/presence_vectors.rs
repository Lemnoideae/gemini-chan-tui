//! Differential script vectors for process presence.
use gc_engine::sources::{
    PresenceSource,
    presence::{AntigravityDetector, ProcessInfo},
};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
#[test]
fn presence_detector_should_match_node_scans_and_fallback() {
    let data: Value = serde_json::from_str(include_str!("vectors/presence.json")).unwrap();
    let entries = Rc::new(RefCell::new(None::<Vec<ProcessInfo>>));
    let calls = Rc::new(Cell::new(0_u64));
    let mut detector = AntigravityDetector::new(
        {
            let entries = Rc::clone(&entries);
            let calls = Rc::clone(&calls);
            move || {
                calls.set(calls.get() + 1);
                entries.borrow().clone()
            }
        },
        &[42],
    );
    for row in data["rows"].as_array().unwrap() {
        let scan = row["scan"].as_array().map(|list| {
            list.iter()
                .map(|entry| ProcessInfo {
                    pid: u32::try_from(entry["pid"].as_u64().unwrap()).unwrap(),
                    comm: entry["comm"].as_str().unwrap().to_owned(),
                    argv: entry["argv"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|s| s.as_str().unwrap().to_owned())
                        .collect(),
                })
                .collect()
        });
        *entries.borrow_mut() = scan;
        let output = detector.is_present(
            row["now"].as_f64().unwrap(),
            row.get("hook"),
            row.get("telemetry"),
        );
        assert_eq!(output, row["output"].as_bool().unwrap(), "{row}");
        assert_eq!(calls.get(), row["calls"].as_u64().unwrap(), "{row}");
    }
}
#[cfg(feature = "oracle")]
#[test]
fn presence_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-presence.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}
