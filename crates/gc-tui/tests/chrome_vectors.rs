//! `tui.mjs` layout, chrome and mouse routing parity.
mod common;

use std::{path::PathBuf, sync::Arc};

use anyhow::Context;
use common::{int, list, string, without_api_row};
use gc_engine::{clock::LocalClock, snapshot::Snapshot};
use gc_tui::{
    input::{MouseButton, MouseEventKind, MouseInputEvent},
    pose_picker::{
        Direction, InsertPosition, PosePickerActionRef, PosePickerEntry, PosePickerEvent,
        PosePickerKind, PosePickerMode, PosePickerState, build_pose_picker_items,
        create_pose_picker_state, open_pose_picker,
    },
    render::chrome::{
        HeaderRegionId, MouseContext, NameEditState, ResolvedMouseAction, TuiLayout,
        character_border_color_code, compute_header_hit_regions, compute_layout, format_bubble_box,
        format_footer, format_header, format_help_lines, format_metric_lines, format_metrics,
        format_standby_lines, format_too_small_lines, resolve_mouse_action, state_border_color,
        state_border_color_code, xterm256_to_rgb,
    },
    text::display_width,
};
use serde_json::{Value, json};

fn vectors() -> anyhow::Result<Value> {
    Ok(serde_json::from_str(include_str!("vectors/chrome.json"))?)
}

fn snapshot(vectors: &Value, case: &Value) -> anyhow::Result<Snapshot> {
    let value = list(vectors, "snaps")?
        .get(int::<usize>(&case["snap"])?)
        .context("snapshot index")?;
    let text = |key: &str| value[key].as_str().unwrap_or_default().to_owned();
    let optional = |key: &str| (!value[key].is_null()).then(|| value[key].clone());
    Ok(Snapshot {
        active_skin_id: text("activeSkinId"),
        available_skins: Vec::new(),
        antigravity_running: true,
        visibility_override: String::new(),
        character_visible: true,
        background_tasks_active: false,
        active_work_category: None,
        is_agent_working: value["isAgentWorking"] == true,
        pose: text("pose"),
        pending_pose: None,
        pending_frame_paths: Arc::from(Vec::<PathBuf>::new()),
        pose_layout: Value::Null,
        action: optional("action"),
        pose_label: text("poseLabel"),
        frame_path: None,
        frame_paths: Arc::from(Vec::<PathBuf>::new()),
        frame_index: 0,
        frame_count: 0,
        bubble: optional("bubble"),
        context: optional("context"),
        quota: value["quota"].clone(),
        api_value: Value::Null,
        toy: value["toy"].clone(),
        model_name: text("modelName"),
        tool: value["tool"].as_str().map(str::to_owned),
        character: serde_json::Value::Null,
        config: value["config"].clone(),
        show_help: false,
    })
}

fn layout_json(layout: &TuiLayout) -> Value {
    json!({
        "cols": layout.cols, "rows": layout.rows, "showHeader": layout.show_header,
        "showBubble": layout.show_bubble, "metricsCount": layout.metrics_count,
        "showFooter": layout.show_footer, "topUsed": layout.top_used,
        "bottomUsed": layout.bottom_used, "spriteRows": layout.sprite_rows,
        "spriteStartRow": layout.sprite_start_row,
    })
}

fn name_edit(value: &Value) -> Option<NameEditState> {
    (!value.is_null()).then(|| NameEditState {
        active: value["active"] == true,
        draft: value["draft"].as_str().unwrap_or_default().to_owned(),
    })
}

#[test]
fn layout_and_colors_should_match_node() -> anyhow::Result<()> {
    let vectors = vectors()?;
    for case in list(&vectors, "layouts")? {
        let layout = without_api_row(compute_layout(int(&case["cols"])?, int(&case["rows"])?));
        assert_eq!(layout_json(&layout), case["out"], "{case}");
    }
    for case in list(&vectors, "colors")? {
        let out = state_border_color(string(&case["pose"])?, case["style"].as_str());
        assert_eq!(out, string(&case["out"])?, "{case}");
    }
    for (code, expected) in (0_u8..=255).zip(list(&vectors, "xterm")?) {
        assert_eq!(json!(xterm256_to_rgb(code)), *expected, "{code}");
    }
    Ok(())
}

#[test]
fn bubble_header_and_metrics_should_match_node() -> anyhow::Result<()> {
    let vectors = vectors()?;
    for case in list(&vectors, "bubbles")? {
        let out = format_bubble_box(
            &snapshot(&vectors, case)?,
            int(&case["cols"])?,
            name_edit(&case["nameEdit"]).as_ref(),
            case["now"].as_f64(),
        );
        assert_eq!(json!(out), case["out"], "{case}");
    }
    for case in list(&vectors, "headers")? {
        let snap = snapshot(&vectors, case)?;
        let cols = int(&case["cols"])?;
        let mouse = case["mouse"] == true;
        assert_eq!(
            format_header(&snap, cols, false, mouse),
            string(&case["text"])?,
            "{case}"
        );
        let regions: Vec<Value> = compute_header_hit_regions(&snap, cols, false, mouse)
            .iter()
            .map(|region| {
                let id = match region.id {
                    HeaderRegionId::Toy => "toy",
                    HeaderRegionId::Mode => "mode",
                    HeaderRegionId::Renderer => "renderer",
                    HeaderRegionId::Scale => "scale",
                    HeaderRegionId::Language => "language",
                };
                json!({"id": id, "startCol": region.start_col, "endCol": region.end_col})
            })
            .collect();
        assert_eq!(json!(regions), case["regions"], "{case}");
    }
    for case in list(&vectors, "metrics")? {
        let out = format_metrics(&snapshot(&vectors, case)?, int(&case["cols"])?);
        assert_eq!(json!(out), case["out"], "{case}");
    }
    Ok(())
}

#[test]
fn overlays_and_footer_should_match_node() -> anyhow::Result<()> {
    let vectors = vectors()?;
    for case in list(&vectors, "help")? {
        let out = format_help_lines(
            int(&case["cols"])?,
            int(&case["rows"])?,
            string(&case["language"])?,
        );
        assert_eq!(json!(out), case["out"], "{case}");
    }
    for case in list(&vectors, "standby")? {
        let out = format_standby_lines(
            int(&case["cols"])?,
            int(&case["rows"])?,
            case["running"] == true,
            string(&case["language"])?,
        );
        assert_eq!(json!(out), case["out"], "{case}");
    }
    for case in list(&vectors, "tooSmall")? {
        let out = format_too_small_lines(
            int(&case["cols"])?,
            int(&case["rows"])?,
            string(&case["language"])?,
        );
        assert_eq!(json!(out), case["out"], "{case}");
    }
    for case in list(&vectors, "footer")? {
        let picker = (!case["picker"].is_null()).then(|| PosePickerState {
            active: case["picker"]["active"] == true,
            mode: if case["picker"]["mode"] == "insert" {
                PosePickerMode::Insert
            } else {
                PosePickerMode::Normal
            },
            ..create_pose_picker_state()
        });
        let out = format_footer(
            int(&case["cols"])?,
            string(&case["language"])?,
            name_edit(&case["nameEdit"]).as_ref(),
            case["showBubble"] == true,
            picker.as_ref(),
        );
        assert_eq!(out, string(&case["out"])?, "{case}");
    }
    Ok(())
}

fn entry_json(item: &PosePickerEntry) -> Value {
    let kind = match item.kind {
        PosePickerKind::Auto => "auto",
        PosePickerKind::Pose => "pose",
    };
    json!({
        "kind": kind, "id": item.id, "icon": item.icon,
        "label": item.label, "oneShot": item.one_shot,
    })
}

fn resolved_json(action: Option<ResolvedMouseAction>) -> anyhow::Result<Value> {
    Ok(match action {
        None => Value::Null,
        Some(ResolvedMouseAction::Action(action)) => {
            json!({"type": "action", "action": action.as_str()})
        }
        Some(ResolvedMouseAction::PickerItemToggle { index, item }) => {
            json!({"type": "picker_item_toggle", "index": index, "item": entry_json(&item)})
        }
        Some(ResolvedMouseAction::Picker(event)) => {
            let event = match event {
                PosePickerEvent::Escape => json!({"type": "escape"}),
                PosePickerEvent::Move(Direction::Up) => json!({"type": "move", "dir": "up"}),
                PosePickerEvent::Move(Direction::Down) => json!({"type": "move", "dir": "down"}),
                PosePickerEvent::EnterInsert(InsertPosition::End) => {
                    json!({"type": "enter_insert", "position": "end"})
                }
                PosePickerEvent::SelectIndex { index, confirm } => {
                    json!({"type": "select_index", "index": index, "confirm": confirm})
                }
                other => anyhow::bail!("unexpected {other:?}"),
            };
            json!({"type": "picker", "event": event})
        }
    })
}

#[test]
fn mouse_routing_should_match_node() -> anyhow::Result<()> {
    let vectors = vectors()?;
    let mut actions = Vec::new();
    for action in list(&vectors, "pickerActions")? {
        actions.push(PosePickerActionRef {
            id: string(&action["id"])?,
            icon: None,
            label: action["label"].as_str(),
            one_shot: action["oneShot"] == true,
        });
    }
    let translate =
        |key: &str| gc_engine::l10n::t("en", key, &Value::Null).unwrap_or_else(|_| key.to_owned());
    let clock = LocalClock::new(jiff::tz::TimeZone::UTC);
    let items = build_pose_picker_items(&actions, "en", &translate, 0.0, &clock);
    for case in list(&vectors, "mouse")? {
        let event = &case["event"];
        let button = match string(&event["button"])? {
            "left" => MouseButton::Left,
            "middle" => MouseButton::Middle,
            "right" => MouseButton::Right,
            "wheel_up" => MouseButton::WheelUp,
            _ => MouseButton::WheelDown,
        };
        let kind = match string(&event["kind"])? {
            "press" => MouseEventKind::Press,
            "release" => MouseEventKind::Release,
            "drag" => MouseEventKind::Drag,
            _ => MouseEventKind::Wheel,
        };
        let mut picker = create_pose_picker_state();
        if case["open"] == true {
            open_pose_picker(&mut picker, &items, None, true);
        }
        let flags = &case["flags"];
        let snap = snapshot(&vectors, case)?;
        let layout = without_api_row(compute_layout(int(&case["cols"])?, int(&case["rows"])?));
        let out = resolve_mouse_action(
            &MouseInputEvent {
                button,
                kind,
                col: int(&event["col"])?,
                row: int(&event["row"])?,
                shift: false,
                alt: false,
                ctrl: false,
            },
            &MouseContext {
                layout: &layout,
                snap: &snap,
                scale_clamped: false,
                picker: Some(&picker),
                picker_items: &items,
                show_help: flags["showHelp"] == true,
                name_edit_active: flags["nameEditActive"] == true,
                mouse_enabled: flags["mouseEnabled"] == true,
            },
        );
        assert_eq!(resolved_json(out)?, case["out"], "{case}");
    }
    Ok(())
}

#[test]
fn work_variations_share_their_parent_border_color() {
    use gc_tui::render::chrome::state_border_color_code;
    for (variant, parent, color) in [
        ("thinking_chin", "thinking", 141),
        ("coding_laptop", "coding", 81),
        ("running_console", "wrench", 81),
        ("reading_scroll", "reading", 111),
    ] {
        assert_eq!(state_border_color_code(variant, None), color, "{variant}");
        assert_eq!(state_border_color_code(parent, None), color, "{parent}");
    }
}

#[test]
fn segmented_quota_line_keeps_the_countdown_and_never_overflows() -> anyhow::Result<()> {
    let vectors = vectors()?;
    let mut snap = snapshot(&vectors, &list(&vectors, "metrics")?[0])?;
    let quota = |provider: &str, percent: u32, stale: bool| {
        json!({"available":true,"stale":stale,"selected":{
            "id":format!("{provider}:weekly"),"provider":provider,"percent":percent,
            "countdown":"Resets in 3d 4h",
            "meter":{"segments":7,"expected":0.43,"status":"Today +29%"}}})
    };
    for language in ["ko", "en", "ja", "zh", "zh-TW"] {
        snap.config = json!({"language":language,"petCount":0});
        for cols in [40, 80] {
            for stale in [false, true] {
                snap.quota = quota("gemini", 72, stale);
                let line = format_metrics(&snap, cols)[1].clone();
                assert!(display_width(&line) <= cols, "{language} {cols}: {line}");
                assert!(line.contains("72%"), "{line}");
                assert!(line.contains('▉') && line.contains('▏'), "{line}");
            }
        }
    }
    snap.config = json!({"language":"en","petCount":0});
    snap.quota = quota("gemini", 72, false);
    let narrow = format_metrics(&snap, 40)[1].clone();
    assert!(narrow.contains("Resets in 3d 4h"), "{narrow}");
    assert!(!narrow.contains("Today"), "{narrow}");
    let wide = format_metrics(&snap, 80)[1].clone();
    assert!(wide.contains("Resets in 3d 4h · Today +29%"), "{wide}");
    assert!(wide.contains("\x1b[38;5;105m"), "{wide}");
    snap.quota = quota("claude", 72, false);
    assert!(format_metrics(&snap, 80)[1].contains("\x1b[38;5;173m"));
    snap.quota = quota("claude", 19, false);
    assert!(format_metrics(&snap, 80)[1].contains("\x1b[38;5;203m"));
    snap.quota = quota("claude", 20, false);
    snap.quota["selected"]["fraction"] = json!(0.196);
    assert!(format_metrics(&snap, 80)[1].contains("\x1b[38;5;203m"));
    Ok(())
}

fn api_estimate(cost: f64, saved: f64, unpriced: u32) -> Value {
    json!({"costUsd":cost,"savingsUsd":saved,"unpricedCalls":unpriced})
}

#[test]
fn api_estimate_lines_follow_the_height_bands_without_overflow() -> anyhow::Result<()> {
    let vectors = vectors()?;
    let mut snap = snapshot(&vectors, &list(&vectors, "metrics")?[0])?;
    snap.model_name = "Gemini 4 Neon".into();
    snap.tool = None;
    snap.config = json!({"language":"en","petCount":3});
    for (rows, count) in [(7, 0), (11, 2), (17, 3), (19, 3), (20, 4), (24, 4)] {
        for cols in [40, 80] {
            assert_eq!(compute_layout(cols, rows).metrics_count, count, "{rows}");
            for unpriced in [0, 2] {
                for scale in [1.0, 1_000_000.0] {
                    snap.api_value = json!({"provider":"auto","period":"weekly",
                        "conversation":api_estimate(1.23 * scale, 0.45 * scale, unpriced),
                        "cycle":api_estimate(4.56 * scale, 1.12 * scale, 0)});
                    let cols = usize::try_from(cols)?;
                    let lines = format_metric_lines(&snap, cols, count);
                    assert_eq!(lines.len(), count);
                    for line in &lines {
                        assert!(display_width(line) <= cols, "{rows} {cols}: {line}");
                    }
                    let all = lines.concat();
                    let ordinary = scale < 2.0;
                    match count {
                        4 if ordinary && cols == 80 => {
                            assert!(lines[2].contains("API[7d/auto] Chat $1.23"), "{all}");
                            assert!(lines[2].contains("| 7d $4.56 (-$1.12)"), "{all}");
                        }
                        4 if ordinary => {
                            assert!(lines[2].contains("API $1.23 / 7d $4.56"), "{all}");
                        }
                        3 if ordinary => {
                            assert!(lines[2].contains("$1.23 (-$0.45)"), "{all}");
                            assert!(!all.contains("$4.56"), "{all}");
                        }
                        4 => assert!(lines[2].contains("API"), "{all}"),
                        _ => assert!(count == 3 || !all.contains("$1"), "{all}"),
                    }
                    assert_eq!(
                        count >= 3 && ordinary && lines[2].contains('*'),
                        count >= 3 && ordinary && unpriced > 0,
                        "{all}"
                    );
                }
            }
        }
    }
    snap.api_value = json!({"provider":"claude","period":"5h","conversation":null,"cycle":null});
    let line = format_metric_lines(&snap, 80, 4)[2].clone();
    assert!(line.contains("API[5h/claude] Chat — | 5h —"), "{line}");
    Ok(())
}

#[test]
fn the_api_row_keeps_mouse_routing_on_the_quota_line() -> anyhow::Result<()> {
    let vectors = vectors()?;
    let snap = snapshot(&vectors, &list(&vectors, "metrics")?[0])?;
    let layout = compute_layout(80, 24);
    let click = |row| {
        resolve_mouse_action(
            &MouseInputEvent {
                button: MouseButton::Left,
                kind: MouseEventKind::Press,
                col: 1,
                row,
                shift: false,
                alt: false,
                ctrl: false,
            },
            &MouseContext {
                layout: &layout,
                snap: &snap,
                scale_clamped: false,
                picker: None,
                picker_items: &[],
                show_help: false,
                name_edit_active: false,
                mouse_enabled: true,
            },
        )
    };
    let first = layout.sprite_start_row + layout.sprite_rows;
    assert_eq!(
        click(first + 1),
        Some(ResolvedMouseAction::Action(
            gc_tui::input::TuiAction::CycleQuotaPool
        ))
    );
    // The API estimate and model lines below it take no clicks.
    assert_eq!(click(first + 2), None);
    assert_eq!(click(first + 3), None);
    Ok(())
}

#[test]
fn claude_header_and_border_fit_forty_columns() -> anyhow::Result<()> {
    let vectors = vectors()?;
    let mut snap = snapshot(&vectors, &list(&vectors, "metrics")?[0])?;
    snap.character = json!({"id":"claude","mode":"auto","name":"Claude-chan"});
    snap.config = json!({"language":"ko","autoMode":true,"renderer":"kitty","scale":"6x"});
    snap.pose_label = "할당량 풀충전! ✧".into();
    snap.active_skin_id = "ribbon".into();
    for toy in [json!({"kind":null}), json!({"kind":"feather"})] {
        snap.toy = toy;
        for mouse in [true, false] {
            let header = format_header(&snap, 40, false, mouse);
            assert!(display_width(&header) <= 40, "{header}");
            // With both extra tags only a few columns are left for any name.
            if snap.toy["kind"].is_null() {
                assert!(header.contains("Claude"), "{header}");
            }
        }
    }
    snap.toy = json!({"kind":null});
    snap.config["scale"] = json!("auto");
    snap.active_skin_id = "default".into();
    assert!(format_header(&snap, 40, false, true).contains("Claude-chan"));
    assert_eq!(character_border_color_code("idle", None, "claude"), 173);
    assert_eq!(character_border_color_code("idle", None, "gemini"), 111);
    for (pose, style) in [("error", None), ("low_quota", None), ("idle", Some("love"))] {
        assert_eq!(
            character_border_color_code(pose, style, "claude"),
            state_border_color_code(pose, style)
        );
    }
    Ok(())
}
