//! Node differential vectors for the real pet controller and Korean wrapper.
use gc_engine::{
    l10n::pet_pokes::{LocalizedPetPokes, LocalizedPokeContext},
    random::Mulberry32,
    upstream::pet_pokes::PokeReaction,
};
use serde_json::{Value, json};
fn reaction(value: Option<&PokeReaction>) -> Value {
    value.map_or(
        Value::Null,
        |v| json!({"id":v.id,"token":v.token,"until":v.until}),
    )
}
#[test]
fn localized_pet_controller_should_match_node_state_and_shared_rng() {
    let data: Value = serde_json::from_str(include_str!("vectors/pet-controller.json")).unwrap();
    for script in data["scripts"].as_array().unwrap() {
        let seed = u32::try_from(script["seed"].as_u64().unwrap()).unwrap();
        let mut rng = Mulberry32::new(seed);
        let mut pet = LocalizedPetPokes::default();
        for row in script["rows"].as_array().unwrap() {
            let state = row["state"].as_str().unwrap();
            let now = row["now"].as_f64().unwrap();
            let output = match row["op"].as_str().unwrap() {
                "react" => pet
                    .react(
                        LocalizedPokeContext {
                            state,
                            now,
                            language: row["language"].as_str().unwrap(),
                            has_pet_nuzzle: row["nuzzle"].as_bool().unwrap(),
                            ko_quotes: &data["quotes"],
                        },
                        &mut rng,
                        &str::to_owned,
                    )
                    .unwrap_or(Value::Null),
                "finish" => Value::Bool(pet.finish(row["token"].as_str().unwrap())),
                "reset" => {
                    pet.reset();
                    Value::Null
                }
                "resolve" => reaction(pet.resolve(state, now)),
                other => panic!("unknown operation {other}"),
            };
            let js = gc_core::json::to_js_string;
            assert_eq!(js(&output), js(&row["output"]), "{row}");
            assert_eq!(
                js(&reaction(pet.resolve(state, now))),
                js(&row["active"]),
                "{row}"
            );
            assert_eq!(rng.calls(), row["calls"].as_u64().unwrap(), "{row}");
        }
    }
}
#[cfg(feature = "oracle")]
#[test]
fn pet_controller_vectors_should_match_fresh_node_output() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(
        std::process::Command::new("node")
            .arg(root.join("tests/oracle/p3/gen-pet-controller.mjs"))
            .arg("--check")
            .status()
            .unwrap()
            .success()
    );
}
