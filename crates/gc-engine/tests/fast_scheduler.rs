//! Differential state scripts for the fast companion pose scheduler.
use gc_engine::engine::fast_scheduler::{
    FastPoseScheduler, FastSchedulerConfig, ScheduleOptions, Work,
};
use serde_json::Value;
#[test]
fn fast_scheduler_should_match_node_scripts() {
    let scripts: Vec<Value> =
        serde_json::from_str(include_str!("vectors/fast-scheduler.json")).unwrap();
    for script in scripts {
        let config = &script["config"];
        let mut scheduler = FastPoseScheduler::new(FastSchedulerConfig {
            min_pose_dwell_ms: config["minPoseDwellMs"].as_f64().unwrap_or(0.0),
            work_to_idle_hold_ms: config["workToIdleHoldMs"].as_f64().unwrap_or(0.0),
            work_pose_ms: config["workPoseMs"].as_f64().unwrap_or(5000.0),
        });
        for call in script["calls"].as_array().unwrap() {
            let options = &call["opts"];
            let work = match options.get("work") {
                None => Work::Auto,
                Some(Value::Null) => Work::None,
                Some(value) => Work::Phase(value.as_str().unwrap()),
            };
            let options = ScheduleOptions {
                work,
                immediate: options["immediate"].as_bool().unwrap_or(false),
                recovering: options["recovering"].as_bool().unwrap_or(false),
            };
            let next = call["next"].as_str().unwrap();
            let now = call["now"].as_f64().unwrap();
            let actual = if call["peek"].as_bool().unwrap_or(false) {
                scheduler.peek(next, now, options)
            } else {
                scheduler.advance(next, now, options)
            };
            assert_eq!(actual, call["result"].as_str().unwrap(), "{call}");
            assert_eq!(call["rngCalls"], 0);
        }
    }
}
#[cfg(feature = "oracle")]
#[test]
fn fast_scheduler_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-fast-scheduler.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}
