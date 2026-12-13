//! Work pipeline projection of the committed transition trace; not a full engine trace.
use gc_engine::engine::{
    fast_scheduler::{FastSchedulerConfig, Work},
    files::EngineFilePaths,
    work_pipeline::WorkPipeline,
};
use serde_json::{Value, json};

#[test]
fn work_pipeline_follows_transition_trace() {
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../tests/oracle/scenarios/transition-immediate.json"
    ))
    .unwrap();
    let vectors: Value = serde_json::from_str(include_str!("vectors/trace.json")).unwrap();
    for trace in vectors["traces"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|trace| trace["scenario"] == "transition-immediate.json")
    {
        let seed = trace["seed"].as_u64().unwrap();
        let root =
            std::env::temp_dir().join(format!("gc-work-pipeline-{}-{seed}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let paths = EngineFilePaths {
            hook: root.join("state.json"),
            active_conversation: root.join("active.json"),
            telemetry: root.join("telemetry.json"),
            quota_snapshot: None,
            hint: root.join("hint.json"),
        };
        let initial = fixture["events"][0]["at"].as_f64().unwrap();
        let mut work = WorkPipeline::new(paths.clone(), initial, FastSchedulerConfig::default());
        let rows: Vec<Value> = trace["ndjson"]
            .as_str()
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .filter(|row: &Value| row.get("call").is_none())
            .collect();
        let mut index = 0;
        for event in fixture["events"].as_array().unwrap() {
            let now = event["at"].as_f64().unwrap();
            match event["type"].as_str().unwrap() {
                "hook" => {
                    let mut hook =
                        json!({"conversationId":"conv", "bubbleEvents":[], "updatedAt":now});
                    hook.as_object_mut()
                        .unwrap()
                        .extend(event["value"].as_object().unwrap().clone());
                    let document = json!({"latestConversationId":"conv", "sessions":{"conv":hook}});
                    let temporary = root.join("state.new");
                    std::fs::write(&temporary, serde_json::to_vec(&document).unwrap()).unwrap();
                    std::fs::rename(temporary, &paths.hook).unwrap();
                }
                "tick" => {
                    let observation = work.refresh(now, &mut |_, _| false).unwrap();
                    let phase = observation
                        .hook_work
                        .as_ref()
                        .and_then(Value::as_str)
                        .or(observation.telemetry_pose);
                    let next = phase.unwrap_or("idle");
                    let pose = work
                        .schedule(
                            next,
                            now,
                            phase
                                .filter(|p| *p != "error")
                                .map_or(Work::None, Work::Phase),
                            observation.hook_work.is_some() && observation.recovering,
                        )
                        .to_owned();
                    let expected = &rows[index];
                    for (key, actual) in [
                        ("pose", json!(pose)),
                        ("working", json!(observation.working)),
                        ("activeWorkCategory", json!(observation.category)),
                    ] {
                        assert_eq!(
                            actual, expected[key],
                            "scenario transition-immediate.json seed {seed}, row {index}, field {key}"
                        );
                    }
                    index += 1;
                }
                other => panic!("unexpected fixture event {other}"),
            }
        }
        assert_eq!(index, rows.len());
        let hook_at = fixture["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|event| event["type"] == "hook")
            .unwrap()["at"]
            .as_f64()
            .unwrap();
        let expiry = hook_at + gc_engine::upstream::pose_scheduler::WORK_LEASE_MS;
        let expired = work.refresh(expiry, &mut |_, _| false).unwrap();
        assert!(
            !expired.working,
            "seed {seed}: work must expire at lease boundary"
        );
        assert_eq!(work.schedule("idle", expiry, Work::None, false), "idle");
        std::fs::remove_dir_all(root).unwrap();
    }
}
