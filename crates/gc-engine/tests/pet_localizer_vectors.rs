//! Node differential scripts for the Korean pet/poke wrapper.
use gc_engine::{
    l10n::{
        pet_pokes::{PetPokeLocalizer, inner_language},
        player_name::format_sanitized_dialogue,
    },
    random::Mulberry32,
};
use serde_json::Value;

#[test]
fn pet_localizer_should_match_node_results_and_random_draws() {
    let data: Value = serde_json::from_str(include_str!("vectors/pet-localizer.json")).unwrap();
    for script in data["scripts"].as_array().unwrap() {
        let mut rng = Mulberry32::new(u32::try_from(script["seed"].as_u64().unwrap()).unwrap());
        let mut localizer = PetPokeLocalizer::default();
        for row in script["rows"].as_array().unwrap() {
            let lang = row["language"].as_str().unwrap();
            assert_eq!(
                inner_language(lang),
                row["innerLang"].as_str().unwrap(),
                "{row}"
            );
            let before = rng.calls();
            let input = (!row["result"].is_null()).then(|| row["result"].clone());
            let result = localizer.localize(
                lang,
                row["state"].as_str().unwrap(),
                input,
                &data["koQuotes"],
                &mut rng,
                &|s| format_sanitized_dialogue(s, "민수"),
            );
            assert_eq!(result.unwrap_or(Value::Null), row["output"], "{row}");
            assert_eq!(
                rng.calls() - before,
                row["calls"].as_u64().unwrap(),
                "{row}"
            );
        }
    }
}
#[cfg(feature = "oracle")]
#[test]
fn pet_localizer_vectors_should_match_fresh_node_output_when_oracle_enabled() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-pet-localizer.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}
