//! Structural checks for WP-A's committed JavaScript traces. Rust parity arrives in WP-G.
#[cfg(test)]
mod tests {
    use serde_json::Value;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn trace_vectors_should_cover_each_scenario_with_three_seeds() {
        let data: Value = serde_json::from_str(include_str!("vectors/trace.json")).unwrap();
        assert_eq!(data["pluginVersion"], "1.2.0");
        let mut scenarios: BTreeMap<&str, BTreeSet<u64>> = BTreeMap::new();
        for trace in data["traces"].as_array().unwrap() {
            let name = trace["scenario"].as_str().unwrap();
            scenarios
                .entry(name)
                .or_default()
                .insert(trace["seed"].as_u64().unwrap());
            let text = trace["ndjson"].as_str().unwrap();
            assert!(text.ends_with('\n'));
            assert!(
                !text.contains("gchan-oracle-"),
                "temporary path leaked: {name}"
            );
            let rows: Vec<Value> = text
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(rows[0]["call"], "createCompanionEngine");
            assert!(rows.iter().all(|row| row["randomCalls"].is_u64()));
            assert!(rows.iter().any(|row| row.get("pose").is_some()));
        }
        assert!(scenarios.len() >= 12);
        for (scenario, seeds) in scenarios {
            assert_eq!(seeds, BTreeSet::from([1, 42, 0xDEAD_BEEF]), "{scenario}");
        }
    }

    #[test]
    fn full_traces_should_exercise_sleep_skin_language_and_controls() {
        let data: Value = serde_json::from_str(include_str!("vectors/trace.json")).unwrap();
        let rows = |name: &str| -> Vec<Value> {
            data["traces"]
                .as_array()
                .unwrap()
                .iter()
                .find(|t| t["scenario"] == name && t["seed"] == 1)
                .unwrap()["ndjson"]
                .as_str()
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect()
        };
        let sleep = rows("p3-sleep-taps.json");
        assert!(sleep.iter().any(|r| r["pose"] == "sleeping"));
        assert!(sleep.iter().any(|r| r["pose"] == "wave"));
        let reward = rows("p3-token-reward.json");
        assert!(reward.iter().any(|r| r["pose"] == "eat_tokens"));
        let quota = rows("p3-quota-rewards.json");
        assert!(quota.iter().any(|r| r["quota"]["tier"] == "low"));
        assert!(quota.iter().any(|r| r["quota"]["tier"] == "half"));
        assert!(quota.iter().any(|r| r["quota"]["tier"] == "normal"));
        assert!(
            quota.iter().any(|r| r["call"] == "setQuotaSelection"
                && r["result"]["quotaSelection"] == "gemini:5h")
        );
        assert!(quota.iter().any(|r| r["call"] == "cycleQuotaPool"));
        let skin = rows("p3-sleep-play.json");
        assert!(skin.iter().any(|r| r["activeSkinId"] == "pajamas"));
        let controls = rows("p3-controls.json");
        for language in ["en", "ja", "zh", "zh-TW", "ko"] {
            assert!(
                controls
                    .iter()
                    .any(|r| r["call"] == "setLanguage" && r["result"]["language"] == language)
            );
        }
        for method in [
            "beginGrab",
            "endGrab",
            "refreshGrabBubble",
            "setPlayerName",
            "setSkin",
            "selectPose",
            "setToy",
            "setEdgeDocked",
            "setAlwaysShow",
            "showNotice",
            "popBubble",
            "getFirstFramePaths",
            "flushPersist",
        ] {
            assert!(
                controls.iter().any(|r| r["call"] == method),
                "missing {method}"
            );
        }
    }

    #[cfg(feature = "oracle")]
    #[test]
    fn trace_vectors_should_match_fresh_node_output_when_oracle_enabled() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let status = std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-trace.mjs"))
            .arg("--check")
            .status()
            .unwrap();
        assert!(status.success(), "gen-trace.mjs --check failed");
    }
}
