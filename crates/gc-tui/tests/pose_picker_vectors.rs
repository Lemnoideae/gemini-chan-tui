//! `pose-picker.mjs` parity.
mod common;

use anyhow::{Context, bail};
use common::{int, list, string};
use gc_engine::clock::LocalClock;
use gc_tui::pose_picker::{
    Direction, InsertPosition, OneShotPlayMode, PosePickerActionRef, PosePickerEntry,
    PosePickerEvent, PosePickerEventOutcome, PosePickerFormatOptions, PosePickerHitTest,
    PosePickerKind, PosePickerMode, PosePickerPointer, PosePickerState, apply_pose_picker_event,
    build_pose_picker_items, close_pose_picker, create_pose_picker_state, filter_pose_picker_items,
    format_pose_picker_lines, get_picker_list_rows, hit_test_pose_picker, open_pose_picker,
};
use serde_json::{Value, json};

fn kind(kind: PosePickerKind) -> &'static str {
    match kind {
        PosePickerKind::Auto => "auto",
        PosePickerKind::Pose => "pose",
    }
}

fn play(mode: OneShotPlayMode) -> &'static str {
    match mode {
        OneShotPlayMode::Once => "once",
        OneShotPlayMode::Loop => "loop",
    }
}

fn entry_json(item: &PosePickerEntry) -> Value {
    json!({
        "kind": kind(item.kind), "id": item.id, "icon": item.icon,
        "label": item.label, "oneShot": item.one_shot,
    })
}

fn state_json(state: &PosePickerState) -> Value {
    json!({
        "active": state.active,
        "mode": if state.mode == PosePickerMode::Insert { "insert" } else { "normal" },
        "query": state.query, "cursor": state.cursor,
        "selectedIndex": state.selected_index, "scrollOffset": state.scroll_offset,
        "oneShotMode": play(state.one_shot_mode),
    })
}

fn state_from(value: &Value) -> anyhow::Result<PosePickerState> {
    Ok(PosePickerState {
        active: value["active"] == true,
        mode: if value["mode"] == "insert" {
            PosePickerMode::Insert
        } else {
            PosePickerMode::Normal
        },
        query: string(&value["query"])?.to_owned(),
        cursor: int(&value["cursor"])?,
        selected_index: int(&value["selectedIndex"])?,
        scroll_offset: int(&value["scrollOffset"])?,
        one_shot_mode: if value["oneShotMode"] == "loop" {
            OneShotPlayMode::Loop
        } else {
            OneShotPlayMode::Once
        },
    })
}

fn direction(value: &Value) -> anyhow::Result<Direction> {
    Ok(match string(value)? {
        "up" | "top" => Direction::Up,
        "down" | "bottom" => Direction::Down,
        "left" => Direction::Left,
        "right" => Direction::Right,
        other => bail!("direction {other}"),
    })
}

fn event(value: &Value) -> anyhow::Result<PosePickerEvent> {
    use PosePickerEvent as E;
    Ok(match string(&value["type"])? {
        "quit" => E::Quit,
        "escape" => E::Escape,
        "confirm" => E::Confirm,
        "select_index" => E::SelectIndex {
            index: int(&value["index"])?,
            confirm: value["confirm"] == true,
        },
        "move" => E::Move(direction(&value["dir"])?),
        "cursor" => E::Cursor(direction(&value["dir"])?),
        "page" => E::Page(direction(&value["dir"])?),
        "jump" => E::Jump(direction(&value["target"])?),
        "enter_insert" => E::EnterInsert(match string(&value["position"])? {
            "before" => InsertPosition::Before,
            "after" => InsertPosition::After,
            "start" => InsertPosition::Start,
            "end" => InsertPosition::End,
            other => bail!("position {other}"),
        }),
        "toggle_oneshot_mode" => E::ToggleOneShotMode,
        "clear_query" => E::ClearQuery,
        "backspace" => E::Backspace,
        "delete" => E::Delete,
        "insert" => E::Insert(string(&value["text"])?.to_owned()),
        other => bail!("event {other}"),
    })
}

fn outcome_json(outcome: &PosePickerEventOutcome) -> Value {
    match outcome {
        PosePickerEventOutcome::None => json!({"result": "none"}),
        PosePickerEventOutcome::Close => json!({"result": "close"}),
        PosePickerEventOutcome::Confirm(chosen) => json!({
            "result": "confirm",
            "selection": {"kind": kind(chosen.kind), "id": chosen.id, "mode": play(chosen.mode)},
        }),
    }
}

struct Build {
    items: Vec<PosePickerEntry>,
    translations: Value,
}

fn translator(translations: &Value) -> impl Fn(&str) -> String {
    |key| translations[key].as_str().unwrap_or(key).to_owned()
}

fn builds(vectors: &Value) -> anyhow::Result<Vec<Build>> {
    let mut actions = Vec::new();
    for action in list(vectors, "actions")? {
        actions.push(PosePickerActionRef {
            id: string(&action["id"])?,
            icon: action["icon"].as_str(),
            label: action["label"].as_str(),
            one_shot: action["oneShot"] == true,
        });
    }
    let clock = LocalClock::new(jiff::tz::TimeZone::UTC);
    let mut builds = Vec::new();
    for build in list(vectors, "builds")? {
        let translations = build["translations"].clone();
        let items = build_pose_picker_items(
            &actions,
            string(&build["language"])?,
            &translator(&translations),
            build["now"].as_f64().context("now")?,
            &clock,
        );
        assert_eq!(
            Value::Array(items.iter().map(entry_json).collect()),
            build["items"]
        );
        builds.push(Build {
            items,
            translations,
        });
    }
    Ok(builds)
}

fn vectors() -> anyhow::Result<Value> {
    Ok(serde_json::from_str(include_str!(
        "vectors/pose-picker.json"
    ))?)
}

fn build<'a>(builds: &'a [Build], case: &Value) -> anyhow::Result<&'a Build> {
    builds.get(int::<usize>(&case["b"])?).context("build index")
}

#[test]
fn items_filters_and_interactions_should_match_node() -> anyhow::Result<()> {
    let vectors = vectors()?;
    let builds = builds(&vectors)?;
    for row in list(&vectors, "filters")? {
        let items = &builds
            .get(int::<usize>(&row[0])?)
            .context("build index")?
            .items;
        let ids: Vec<&str> = filter_pose_picker_items(items, string(&row[1])?)
            .iter()
            .map(|item| item.id.as_str())
            .collect();
        assert_eq!(json!(ids), row[2], "{row}");
    }
    for script in list(&vectors, "scripts")? {
        let items = &build(&builds, script)?.items;
        let mut state = create_pose_picker_state();
        let options = &script["options"];
        open_pose_picker(
            &mut state,
            items,
            options["pinnedId"].as_str(),
            options["autoMode"] == true,
        );
        assert_eq!(state_json(&state), script["opened"], "{options}");
        let visible_rows = int(&script["visibleRows"])?;
        for step in list(script, "steps")? {
            if step["close"] == true {
                close_pose_picker(&mut state);
            } else {
                let outcome = apply_pose_picker_event(
                    &mut state,
                    &event(&step["event"])?,
                    items,
                    visible_rows,
                );
                assert_eq!(outcome_json(&outcome), step["outcome"], "{step}");
            }
            assert_eq!(state_json(&state), step["state"], "{step}");
        }
    }
    for (rows, expected) in list(&vectors, "listRows")?.iter().enumerate() {
        assert_eq!(get_picker_list_rows(rows), int::<usize>(expected)?);
    }
    Ok(())
}

#[test]
fn hit_tests_and_lines_should_match_node() -> anyhow::Result<()> {
    let vectors = vectors()?;
    let builds = builds(&vectors)?;
    for case in list(&vectors, "hits")? {
        let pointer = &case["pointer"];
        let hit = hit_test_pose_picker(
            &state_from(&case["state"])?,
            &build(&builds, case)?.items,
            PosePickerPointer {
                cols: int(&pointer["cols"])?,
                rows: int(&pointer["rows"])?,
                sprite_start_row: int(&pointer["spriteStartRow"])?,
                col: int(&pointer["col"])?,
                row: int(&pointer["row"])?,
            },
        );
        let actual = match hit {
            PosePickerHitTest::Outside => json!({"region": "outside"}),
            PosePickerHitTest::Search => json!({"region": "search"}),
            PosePickerHitTest::Chrome => json!({"region": "chrome"}),
            PosePickerHitTest::Item { index, item } => {
                json!({"region": "item", "index": index, "item": entry_json(&item)})
            }
        };
        assert_eq!(actual, case["out"], "{pointer}");
    }
    for case in list(&vectors, "formats")? {
        let build = build(&builds, case)?;
        let options = &case["options"];
        let lines = format_pose_picker_lines(
            &state_from(&case["state"])?,
            &build.items,
            PosePickerFormatOptions {
                cols: int(&options["cols"])?,
                rows: int(&options["rows"])?,
                active_pinned_id: options["activePinnedId"].as_str(),
                auto_mode: options["autoMode"] == true,
                translate: &translator(&build.translations),
            },
        );
        assert_eq!(json!(lines), case["out"], "{options} {}", case["state"]);
    }
    Ok(())
}
