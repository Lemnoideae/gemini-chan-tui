//! The monitor submenu in the context and tray menus.
use gc_overlay::{
    menu::{MenuItem, MenuKind, build_menu_spec, build_tray_menu_spec},
    tray::compile_menu,
};
use serde_json::{Value, json};

fn snapshot(preferred: &Value, monitors: &Value) -> Value {
    json!({
        "labels": {
            "monitor": "Monitor",
            "monitorAuto": "Automatic",
            "monitorDisconnected": "disconnected",
        },
        "overlayConfig": {"monitor": preferred},
        "monitors": monitors,
        "config": {},
        "quota": {},
        "toy": {},
    })
}

fn two_outputs() -> Value {
    json!([
        {"name":"DP-1","logicalSize":[2560,1440],"model":null,"scaleFactor":1},
        {"name":"eDP-1","logicalSize":null,"model":null,"scaleFactor":2},
    ])
}

fn monitor_menu(items: &[MenuItem]) -> Result<&MenuItem, String> {
    items
        .iter()
        .find(|item| item.id == "monitor")
        .ok_or_else(|| "monitor submenu".to_owned())
}

fn rows(menu: &MenuItem) -> Vec<(&str, &str, MenuKind, bool)> {
    menu.children
        .iter()
        .map(|c| (c.id.as_str(), c.label.as_str(), c.kind, c.checked))
        .collect()
}

#[test]
fn submenu_follows_anchor_and_lists_only_automatic_without_outputs() -> Result<(), String> {
    let menu = build_menu_spec(&snapshot(&Value::Null, &json!([])));
    let position = menu.iter().position(|item| item.id == "monitor");
    let anchor = menu.iter().position(|item| item.id == "anchor");
    assert_eq!(position, anchor.map(|index| index + 1));
    let monitor = monitor_menu(&menu)?;
    assert_eq!(
        (monitor.label.as_str(), monitor.kind),
        ("Monitor", MenuKind::Submenu)
    );
    assert_eq!(
        rows(monitor),
        [("monitor.auto", "Automatic", MenuKind::Radio, true)]
    );
    assert_eq!(
        monitor.children[0].command,
        Some(json!({"type":"set_config","patch":{"monitor":null}}))
    );
    Ok(())
}

#[test]
fn automatic_mode_with_two_outputs_checks_only_automatic() -> Result<(), String> {
    let menu = build_menu_spec(&snapshot(&Value::Null, &two_outputs()));
    assert_eq!(
        rows(monitor_menu(&menu)?),
        [
            ("monitor.auto", "Automatic", MenuKind::Radio, true),
            ("monitor.DP-1", "DP-1 (2560×1440)", MenuKind::Radio, false),
            ("monitor.eDP-1", "eDP-1", MenuKind::Radio, false),
        ]
    );
    Ok(())
}

#[test]
fn pinned_connected_output_is_the_only_checked_entry() -> Result<(), String> {
    let menu = build_menu_spec(&snapshot(&json!("DP-1"), &two_outputs()));
    let monitor = monitor_menu(&menu)?;
    assert_eq!(
        rows(monitor),
        [
            ("monitor.auto", "Automatic", MenuKind::Radio, false),
            ("monitor.DP-1", "DP-1 (2560×1440)", MenuKind::Radio, true),
            ("monitor.eDP-1", "eDP-1", MenuKind::Radio, false),
        ]
    );
    assert_eq!(
        monitor.children[1].command,
        Some(json!({"type":"set_config","patch":{"monitor":"DP-1"}}))
    );
    Ok(())
}

#[test]
fn disconnected_saved_output_gets_a_separator_and_a_checked_entry() -> Result<(), String> {
    let menu = build_menu_spec(&snapshot(&json!("HDMI-A-1"), &two_outputs()));
    let monitor = monitor_menu(&menu)?;
    assert_eq!(
        rows(monitor),
        [
            ("monitor.auto", "Automatic", MenuKind::Radio, false),
            ("monitor.DP-1", "DP-1 (2560×1440)", MenuKind::Radio, false),
            ("monitor.eDP-1", "eDP-1", MenuKind::Radio, false),
            (
                "monitor.separator",
                "monitor.separator",
                MenuKind::Separator,
                false
            ),
            (
                "monitor.HDMI-A-1",
                "HDMI-A-1 (disconnected)",
                MenuKind::Radio,
                true
            ),
        ]
    );
    assert_eq!(
        monitor.children[4].command,
        Some(json!({"type":"set_config","patch":{"monitor":"HDMI-A-1"}}))
    );
    // With no outputs at all the saved one is still shown.
    let alone = build_menu_spec(&snapshot(&json!("HDMI-A-1"), &json!([])));
    assert_eq!(
        rows(monitor_menu(&alone)?)
            .iter()
            .map(|row| row.0)
            .collect::<Vec<_>>(),
        ["monitor.auto", "monitor.separator", "monitor.HDMI-A-1"]
    );
    Ok(())
}

#[test]
fn malformed_entries_are_skipped_and_models_join_short_labels() -> Result<(), String> {
    let monitors = json!([
        null,
        "DP-9",
        {"logicalSize":[1,2]},
        {"name":""},
        {"name":7},
        {"name":"DP-2","logicalSize":[1920,"x"],"model":"U2723"},
        {"name":"DP-3","logicalSize":[1920,1080,3]},
        {"name":"DP-4","logicalSize":[1920,1080],"model":"U2723"},
    ]);
    let menu = build_menu_spec(&snapshot(&Value::Null, &monitors));
    assert_eq!(
        rows(monitor_menu(&menu)?)
            .iter()
            .map(|row| (row.0, row.1))
            .collect::<Vec<_>>(),
        [
            ("monitor.auto", "Automatic"),
            ("monitor.DP-2", "DP-2 · U2723"),
            ("monitor.DP-3", "DP-3"),
            ("monitor.DP-4", "DP-4 (1920×1080) · U2723"),
        ]
    );
    // A missing or non-array monitors field and a non-string setting fall back to automatic.
    let mut bare = snapshot(&json!(5), &Value::Null);
    bare.as_object_mut().map(|object| object.remove("monitors"));
    assert_eq!(
        rows(monitor_menu(&build_menu_spec(&bare))?),
        [("monitor.auto", "Automatic", MenuKind::Radio, true)]
    );
    Ok(())
}

#[test]
fn tray_keeps_a_one_level_monitor_submenu() -> Result<(), String> {
    for preferred in [Value::Null, json!("DP-1"), json!("HDMI-A-1")] {
        let snapshot = snapshot(&preferred, &two_outputs());
        let full = build_menu_spec(&snapshot);
        let tray = build_tray_menu_spec(&snapshot);
        let expected = monitor_menu(&full)?;
        let flat = monitor_menu(&tray)?;
        assert_eq!(flat, expected);
        assert!(flat.children.iter().all(|child| child.children.is_empty()));
        assert!(!compile_menu(&tray).is_empty());
    }
    Ok(())
}
