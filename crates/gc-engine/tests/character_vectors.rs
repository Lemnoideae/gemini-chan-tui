//! Node differential vectors for the character registry, selection and duet triggers.
use gc_engine::{
    clock::LocalClock,
    sources::runtime::parallel_duet_pairs,
    upstream::{
        character::{
            CharacterMode, ModelObservation, SelectionReason, character_for_conversation,
            normalize_character_model,
        },
        role_duet::{
            DuetEvent, DuetObservation, DuetTracker, Inference, Scene, exhausted_families,
            resolve_duet_film,
        },
    },
};
use gc_frames::characters::{
    CLAUDE_CORE_ACTIONS, CLAUDE_FALLBACK, CharacterId, claude_media_action,
};
use jiff::tz::TimeZone;
use serde_json::{Value, json};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn vectors() -> Result<Value, serde_json::Error> {
    serde_json::from_str(include_str!("vectors/character.json"))
}

fn rows<'a>(data: &'a Value, key: &str) -> Result<&'a Vec<Value>, String> {
    data[key].as_array().ok_or_else(|| key.to_owned())
}

fn character(value: &Value) -> Option<CharacterId> {
    value.as_str().and_then(CharacterId::parse)
}

fn reason(value: &Value) -> Option<SelectionReason> {
    [
        SelectionReason::Fixed,
        SelectionReason::Hook,
        SelectionReason::Conversation,
        SelectionReason::Fallback,
        SelectionReason::OtherModel,
    ]
    .into_iter()
    .find(|reason| value == reason.as_str())
}

#[test]
fn registry_should_match_node() -> TestResult {
    let data = vectors()?;
    let registry = &data["registry"];
    assert_eq!(registry["coreActions"], json!(CLAUDE_CORE_ACTIONS));
    let fallback: serde_json::Map<String, Value> = CLAUDE_FALLBACK
        .iter()
        .map(|(id, target)| ((*id).to_owned(), json!(target)))
        .collect();
    assert_eq!(registry["fallback"], Value::Object(fallback));
    for id in CharacterId::ALL {
        assert_eq!(registry["names"][id.id()], id.name());
        let variants = &registry["workVariants"][id.id()];
        let expected = variants.as_object().ok_or("variants")?;
        assert_eq!(expected.len(), id.work_variants().len());
        for (variant, parent) in id.work_variants() {
            assert_eq!(expected[*variant], *parent);
        }
    }
    let compiled = rows(registry, "compiled")?;
    assert_eq!(compiled.len(), 37);
    for row in compiled {
        let id = row["id"].as_str().ok_or("id")?;
        let media = CharacterId::Claude.media_id(id);
        let action = claude_media_action(media);
        assert_eq!(row["mediaId"], media, "{id}");
        assert_eq!(row["frames"], json!(action.frames), "{id}");
        assert_eq!(row["video"], format!("{media}.webm"), "{id}");
    }
    Ok(())
}

#[test]
fn selection_should_match_node() -> TestResult {
    let data = vectors()?;
    for row in rows(&data, "normalized")? {
        if let Some(value) = row["value"].as_str() {
            assert_eq!(
                json!(normalize_character_model(value)),
                row["result"],
                "{row}"
            );
        }
    }
    let conversations = rows(&data, "conversations")?;
    assert!(conversations.len() >= 800);
    for row in conversations {
        let config = &row["config"];
        let selected = character_for_conversation(
            config["characterMode"]
                .as_str()
                .and_then(CharacterMode::parse)
                .ok_or("mode")?,
            character(&config["defaultCharacter"]).ok_or("default")?,
            ModelObservation {
                conversation_id: row["context"]["conversationId"].as_str(),
                model: row["context"]["model"].as_str(),
            },
            ModelObservation {
                conversation_id: row["hook"]["conversationId"].as_str(),
                model: row["hook"]["modelSlug"].as_str(),
            },
            row["conversationId"].as_str(),
        );
        assert_eq!(
            json!({"id":selected.id.id(),"reason":selected.reason.as_str()}),
            row["result"],
            "{row}"
        );
    }
    Ok(())
}

fn observation(state: &Value) -> Result<DuetObservation, Box<dyn std::error::Error>> {
    let parallel = match state["parallelDuet"].as_str() {
        Some(text) => serde_json::from_str::<Vec<(String, bool)>>(text)?,
        None => Vec::new(),
    };
    Ok(DuetObservation {
        character: character(&state["characterId"]).ok_or("character")?,
        mode: state["characterMode"]
            .as_str()
            .and_then(CharacterMode::parse)
            .ok_or("mode")?,
        evidence: reason(&state["characterEvidence"]),
        conversation_id: state["conversationId"].as_str().map(str::to_owned),
        child_conversation: state["duetChildConversation"] == true,
        parallel,
        inference: Inference {
            conversation: state["duetInferredConversation"] == true,
            work: state["duetInferredWork"] == true,
        },
        exhausted: state["exhaustedDuetFamilies"]
            .as_str()
            .map(|list| list.split(',').filter_map(CharacterId::parse).collect()),
        parallel_film: state["combinedDuets"]["parallel"].is_string(),
    })
}

fn event_json(event: &DuetEvent) -> Value {
    let mut value = json!({"scene":event.scene.as_str()});
    if let Some(departing) = event.departing {
        value["departing"] = json!(departing.id());
    }
    if let Some(key) = &event.pair_key {
        value["pairKey"] = json!(key);
    }
    value
}

#[test]
fn duet_tracker_should_match_node() -> TestResult {
    let data = vectors()?;
    let mut scenes = std::collections::HashSet::new();
    for (run, steps) in rows(&data, "trackers")?.iter().enumerate() {
        let mut tracker = DuetTracker::default();
        for (step, row) in steps.as_array().ok_or("steps")?.iter().enumerate() {
            let event = tracker.observe(
                observation(&row["state"])?,
                row["eligible"] == true,
                row["now"].as_f64().ok_or("now")?,
            );
            scenes.extend(event.as_ref().map(|event| event.scene.as_str()));
            let actual = event.as_ref().map_or(Value::Null, event_json);
            assert_eq!(actual, row["result"], "run {run} step {step}: {row}");
        }
    }
    assert_eq!(scenes.len(), 3, "every scene is exercised");
    Ok(())
}

#[test]
fn duet_films_should_match_node() -> TestResult {
    let data = vectors()?;
    for row in rows(&data, "films")? {
        let scene = [Scene::Highfive, Scene::Parallel, Scene::Relief]
            .into_iter()
            .find(|scene| row["scene"] == scene.as_str())
            .ok_or("scene")?;
        let event = DuetEvent {
            scene,
            departing: character(&row["departing"]),
            pair_key: None,
        };
        let available = row["available"].as_array().ok_or("available")?;
        let (scene, film) = resolve_duet_film(&event, |name| available.iter().any(|a| a == name));
        assert_eq!(
            json!({"scene":scene.as_str(),"film":film}),
            row["result"],
            "{row}"
        );
    }
    Ok(())
}

#[test]
fn exhausted_families_and_work_pairs_should_match_node() -> TestResult {
    let data = vectors()?;
    let clock = LocalClock::new(TimeZone::UTC);
    for row in rows(&data, "exhausted")? {
        let pools: Vec<Value> = [
            ("gemini5h", "gemini:5h"),
            ("geminiWeekly", "gemini:weekly"),
            ("claude5h", "claude:5h"),
            ("claudeWeekly", "claude:weekly"),
        ]
        .into_iter()
        .filter_map(|(key, id)| {
            let window = row["windows"].get(key)?;
            Some(json!({"id":id,"fraction":window["fraction"],"resetTime":window["resetTime"]}))
        })
        .collect();
        let families: Vec<_> =
            exhausted_families(&pools, row["now"].as_f64().ok_or("now")?, &clock)
                .into_iter()
                .map(CharacterId::id)
                .collect();
        assert_eq!(json!(families.join(",")), row["result"], "{row}");
    }
    let mut found = 0;
    for row in rows(&data, "pairs")? {
        let actual = parallel_duet_pairs(
            &row["stored"],
            row["conversationId"].as_str(),
            row["now"].as_f64().ok_or("now")?,
        );
        // Upstream orders by `localeCompare`; here by bytes, which agrees for these ids.
        assert_eq!(json!(actual), row["result"], "{row}");
        found += usize::from(!actual.is_empty());
    }
    assert!(found > 20, "{found}");
    Ok(())
}

#[cfg(feature = "oracle")]
#[test]
fn character_vectors_should_match_fresh_node_output_when_oracle_enabled() -> TestResult {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let status = std::process::Command::new("node")
        .arg(root.join("tests/oracle/upstream/gen-character.mjs"))
        .arg("--check")
        .status()?;
    assert!(status.success());
    Ok(())
}
