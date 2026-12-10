//! Differential tests of `gc_core::hook` against committed Node output (`tests/oracle/p2/gen-hook.mjs`).
#[cfg(test)]
mod tests {
    use gc_core::hook::{build_hint, tasks_path_from_transcript};
    use gc_core::json::to_js_string;
    use serde_json::Value;
    use std::sync::LazyLock;

    static DATA: LazyLock<Value> =
        LazyLock::new(|| serde_json::from_str(include_str!("vectors/hook.json")).unwrap());

    fn cases(name: &str) -> &'static [Value] {
        DATA[name].as_array().unwrap()
    }

    /// What the generator records for a `buildHint` outcome.
    fn outcome(payload: &Value, previous: &Value, now: f64) -> Value {
        let previous = (!previous.is_null()).then_some(previous);
        match build_hint(payload, previous, now) {
            Err(_) => "TypeError".into(),
            Ok(None) => Value::Null,
            Ok(Some(hint)) => to_js_string(&hint).into(),
        }
    }

    #[test]
    fn build_hint_should_match_node_for_every_vector() {
        let hints = cases("hints");
        assert!(hints.len() >= 1000, "{} hint vectors", hints.len());
        let failures: Vec<String> = hints
            .iter()
            .enumerate()
            .filter_map(|(i, case)| {
                let now = case["now"].as_f64().unwrap();
                let actual = outcome(&case["payload"], &case["previous"], now);
                (actual != case["expected"]).then(|| {
                    format!(
                        "#{i} payload={} previous={}\n  node: {}\n  rust: {}",
                        case["payload"], case["previous"], case["expected"], actual
                    )
                })
            })
            .collect();
        assert!(
            failures.is_empty(),
            "{} of {} differ:\n{}",
            failures.len(),
            hints.len(),
            failures[..failures.len().min(5)].join("\n")
        );
    }

    #[test]
    fn vectors_should_cover_every_outcome() {
        let count = |pred: fn(&Value) -> bool| {
            cases("hints")
                .iter()
                .filter(|case| pred(&case["expected"]))
                .count()
        };
        assert!(count(|e| e == "TypeError") >= 10);
        assert!(count(Value::is_null) >= 100);
        assert!(count(|e| e.as_str().is_some_and(|s| s.starts_with('{'))) >= 1000);
    }

    #[test]
    fn tasks_path_should_match_node_for_every_vector() {
        for case in cases("transcripts") {
            assert_eq!(
                tasks_path_from_transcript(Some(&case["value"])).map(Value::String),
                Some(case["expected"].clone()).filter(|e| !e.is_null()),
                "{}",
                case["value"]
            );
        }
    }
}
