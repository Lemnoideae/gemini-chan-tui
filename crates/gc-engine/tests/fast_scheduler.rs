//! Differential state scripts for the fast companion pose scheduler.
use gc_engine::engine::fast_scheduler::{
    FastPoseScheduler, FastSchedulerConfig, ScheduleOptions, Work,
};
use gc_engine::upstream::pose_scheduler::WorkRotation;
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
                scheduler.peek(next, now, options).into_owned()
            } else {
                scheduler.advance(next, now, options).to_owned()
            };
            assert_eq!(actual, call["result"].as_str().unwrap(), "{call}");
            assert_eq!(call["rngCalls"], 0);
        }
    }
}

#[test]
fn peek_should_dwell_like_advance_before_leaving_work() {
    let mut scheduler = FastPoseScheduler::new(FastSchedulerConfig {
        min_pose_dwell_ms: 5000.0,
        ..FastSchedulerConfig::default()
    });
    scheduler.set_rotation(WorkRotation::new([(
        "coding".to_owned(),
        "coding.webm".to_owned(),
    )]));
    let idle = ScheduleOptions {
        work: Work::None,
        ..ScheduleOptions::default()
    };
    scheduler.advance("coding", 0.0, ScheduleOptions::default());
    for now in [100.0, 4999.0, 5000.0] {
        let expected = if now < 5000.0 { "coding" } else { "idle" };
        assert_eq!(scheduler.peek("idle", now, idle), expected, "peek {now}");
        // A terminal pose never dwells.
        assert_eq!(scheduler.peek("done", now, idle), "done", "peek {now}");
    }
    assert_eq!(scheduler.advance("idle", 4999.0, idle), "coding");
    assert_eq!(scheduler.advance("idle", 5000.0, idle), "idle");
}
