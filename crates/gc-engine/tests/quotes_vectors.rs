//! Node differential vectors for quote bags and merges.
use gc_engine::{
    random::Mulberry32,
    upstream::quotes::{QuotePicker, merge_localized_quotes, merge_quotes},
};
use serde_json::Value;
#[test]
fn quote_picker_should_match_node_merges_and_draw_counts() {
    let data: Value = serde_json::from_str(include_str!("vectors/quotes.json")).unwrap();
    let ids: Vec<String> = serde_json::from_value(data["ids"].clone()).unwrap();
    assert_eq!(
        merge_quotes(&ids, &data["builtin"], &data["custom"]),
        data["merged"]
    );
    assert_eq!(
        merge_localized_quotes(&ids, &data["builtin"], &data["localized"], &data["custom"]),
        data["mergedLocalized"]
    );
    for row in data["rawMerges"].as_array().unwrap() {
        assert_eq!(
            merge_quotes(&ids, &row["builtin"], &row["custom"]),
            row["result"],
            "{row}"
        );
    }
    for row in data["rawLocalized"].as_array().unwrap() {
        assert_eq!(
            merge_localized_quotes(&ids, &row["builtin"], &row["localized"], &row["custom"]),
            row["result"],
            "{row}"
        );
    }
    for script in data["filePickers"].as_array().unwrap() {
        let mut rng = Mulberry32::new(u32::try_from(script["seed"].as_u64().unwrap()).unwrap());
        let mut pickers = std::collections::HashMap::<String, QuotePicker>::new();
        for event in script["events"].as_array().unwrap() {
            if event["reload"].as_bool().unwrap() {
                pickers.clear();
            }
            let language = event["language"].as_str().unwrap();
            let picker = pickers.entry(language.to_owned()).or_default();
            let before = rng.calls();
            let actual = picker
                .pick(
                    event["id"].as_str().unwrap(),
                    true,
                    &data["fileBooks"][language],
                    &mut rng,
                )
                .unwrap();
            assert_eq!(actual.unwrap_or(Value::Null), event["value"], "{event}");
            assert_eq!(
                rng.calls() - before,
                event["calls"].as_u64().unwrap(),
                "{event}"
            );
        }
    }
    for (field, id) in [("oddPools", "coding"), ("oddAmbient", "idle")] {
        for script in data[field].as_array().unwrap() {
            let mut rng = Mulberry32::new(u32::try_from(script["seed"].as_u64().unwrap()).unwrap());
            let mut picker = QuotePicker::default();
            for event in script["events"].as_array().unwrap() {
                let before = rng.calls();
                let result = picker.pick(id, true, &script["book"], &mut rng);
                if event["error"].as_bool().unwrap() {
                    assert!(result.is_err(), "{event}");
                } else {
                    assert_eq!(
                        result.unwrap().unwrap_or(Value::Null),
                        event["value"],
                        "{event}"
                    );
                }
                assert_eq!(
                    rng.calls() - before,
                    event["calls"].as_u64().unwrap(),
                    "{event}"
                );
            }
        }
    }
    for (field, book) in [("draws", "merged"), ("rawDraws", "rawBook")] {
        for script in data[field].as_array().unwrap() {
            let mut rng = Mulberry32::new(u32::try_from(script["seed"].as_u64().unwrap()).unwrap());
            let mut picker = QuotePicker::default();
            for event in script["events"].as_array().unwrap() {
                let before = rng.calls();
                let result =
                    picker.pick(event["id"].as_str().unwrap(), true, &data[book], &mut rng);
                assert_eq!(
                    result.unwrap().unwrap_or(Value::Null),
                    event["value"],
                    "{event}"
                );
                assert_eq!(
                    rng.calls() - before,
                    event["calls"].as_u64().unwrap(),
                    "{event}"
                );
            }
        }
    }
}
#[cfg(feature = "oracle")]
#[test]
fn quote_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/upstream/gen-quotes.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}
