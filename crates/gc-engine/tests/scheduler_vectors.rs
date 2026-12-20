//! Differential vectors for work scheduling.
use gc_engine::upstream::pose_scheduler::{
    PoseScheduler, WorkRotation, hook_work_phase, is_work_phase, is_work_recovering, leased_work,
    tool_work_phase,
};
use serde_json::Value;
#[test]
fn scheduler_should_match_node_phases_leases_and_sequences() {
    let data: Value = serde_json::from_str(include_str!("vectors/scheduler.json")).unwrap();
    for row in data["phases"].as_array().unwrap() {
        assert_eq!(
            tool_work_phase(row["tool"].as_str().unwrap()),
            row["result"].as_str().unwrap()
        );
    }
    for row in data["hooks"].as_array().unwrap() {
        let hook = &row["hook"];
        assert_eq!(
            hook_work_phase(hook).unwrap().unwrap_or(Value::Null),
            row["phase"],
            "{row}"
        );
        assert_eq!(
            leased_work(hook, 180_000.0).unwrap().unwrap_or(Value::Null),
            row["leased"],
            "{row}"
        );
        assert_eq!(
            is_work_recovering(hook, 180_000.0).unwrap(),
            row["recovering"].as_bool().unwrap(),
            "{row}"
        );
    }
    for row in data["coercions"].as_array().unwrap() {
        let result = hook_work_phase(&row["hook"]);
        if row["error"].as_bool().unwrap() {
            assert!(result.is_err(), "{row}");
        } else {
            assert_eq!(
                result.unwrap().unwrap_or(Value::Null),
                row["phase"],
                "{row}"
            );
        }
    }
    for row in data["rawStates"].as_array().unwrap() {
        let phase = hook_work_phase(&row["hook"]);
        let lease = leased_work(&row["hook"], 180_000.0);
        if row["error"].as_bool().unwrap() {
            assert!(phase.is_err() && lease.is_err(), "{row}");
        } else {
            assert_eq!(phase.unwrap().unwrap_or(Value::Null), row["phase"], "{row}");
            assert_eq!(
                lease.unwrap().unwrap_or(Value::Null),
                row["leased"],
                "{row}"
            );
        }
    }
    for row in data["rawTiming"].as_array().unwrap() {
        let result = match row["kind"].as_str().unwrap() {
            "lease" => leased_work(&row["hook"], 180_000.0).map(|v| v.unwrap_or(Value::Null)),
            "recovery" => is_work_recovering(&row["hook"], 180_000.0).map(Value::Bool),
            other => panic!("unexpected timing vector: {other}"),
        };
        if row["error"].as_bool().unwrap() {
            assert!(result.is_err(), "{row}");
        } else {
            assert_eq!(result.unwrap(), row["value"], "{row}");
        }
    }
    for script in data["scripts"].as_array().unwrap() {
        let mut scheduler = PoseScheduler::default();
        for row in script.as_array().unwrap() {
            let next = row["next"].as_str().unwrap();
            let work = is_work_phase(next).then_some(next);
            assert_eq!(
                scheduler.advance(next, row["now"].as_f64().unwrap(), work, false, false),
                row["result"].as_str().unwrap(),
                "{row}"
            );
        }
    }
}
#[test]
fn scheduler_should_match_node_work_variation_rotation() {
    let data: Value = serde_json::from_str(include_str!("vectors/scheduler.json")).unwrap();
    let rotations = data["rotations"].as_array().unwrap();
    assert_eq!(rotations.len(), 3);
    for script in rotations {
        let rotation = WorkRotation::new(script["media"].as_array().unwrap().iter().map(|pair| {
            (
                pair[0].as_str().unwrap().to_owned(),
                pair[1].as_str().unwrap().to_owned(),
            )
        }));
        let mut scheduler = PoseScheduler::default();
        for row in script["rows"].as_array().unwrap() {
            let next = row["next"].as_str().unwrap();
            let work = is_work_phase(next).then_some(next);
            // A covered tick restarts the cycle and passes the foreground pose through.
            let actual = if row["covered"].as_bool().unwrap() {
                scheduler.cover();
                next.to_owned()
            } else {
                scheduler
                    .advance_rotating(
                        next,
                        row["now"].as_f64().unwrap(),
                        work,
                        false,
                        false,
                        Some(&rotation),
                    )
                    .to_owned()
            };
            assert_eq!(actual, row["result"], "{} {row}", script["name"]);
        }
    }
}
#[cfg(feature = "oracle")]
#[test]
fn scheduler_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-scheduler.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}
