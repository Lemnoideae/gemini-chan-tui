//! Headless tests for the tray pixmaps and menu.
use std::{error::Error, process};

use calloop::channel::{Channel, channel};
use gc_overlay::{
    menu::{MenuItem, MenuKind, build_tray_menu_spec},
    tray::{Tray, TrayEvent, TrayHandle, compile_menu},
    tray_icon::{FALLBACK_ICON, SIZES, icon_name, load, render},
};
use serde_json::json;

fn pixel(icon: &ksni::Icon, x: usize, y: usize) -> Option<&[u8]> {
    let at = (y * usize::try_from(icon.width).ok()? + x) * 4;
    icon.data.get(at..at + 4)
}

#[test]
fn pixmaps_are_centred_argb32() -> Result<(), Box<dyn Error>> {
    // Two red-ish pixels side by side: a 2:1 image in a square icon.
    let rgba = [200, 100, 50, 255].repeat(2);
    for size in SIZES {
        let icon = render(&rgba, 2, 1, size).ok_or("render")?;
        assert_eq!(
            (icon.width, icon.height),
            (i32::try_from(size)?, i32::try_from(size)?)
        );
        assert_eq!(icon.data.len(), usize::try_from(size * size * 4)?);
        let middle = usize::try_from(size / 2)?;
        assert_eq!(pixel(&icon, 0, middle), Some(&[255, 200, 100, 50][..]));
        assert_eq!(pixel(&icon, middle, 0), Some(&[0, 0, 0, 0][..]));
        assert_eq!(
            pixel(&icon, middle, usize::try_from(size)? - 1),
            Some(&[0; 4][..])
        );
    }
    assert!(render(&rgba, 3, 1, 24).is_none());
    Ok(())
}

#[test]
fn transparent_neighbours_do_not_tint_the_colour() -> Result<(), Box<dyn Error>> {
    let rgba = [
        200, 100, 50, 255, 0, 255, 0, 0, 200, 100, 50, 255, 0, 255, 0, 0,
    ];
    let icon = render(&rgba, 2, 2, 1).ok_or("render")?;
    assert_eq!(icon.data, [128, 200, 100, 50]);
    Ok(())
}

#[test]
fn missing_or_invalid_logo_falls_back_to_a_themed_name() -> Result<(), Box<dyn Error>> {
    let dir = tempfile::tempdir()?;
    let broken = dir.path().join("logo.png");
    std::fs::write(&broken, "not a png")?;
    for path in [None, Some(broken.as_path()), Some(dir.path())] {
        let pixmaps = load(path);
        assert_eq!(pixmaps.len(), 0);
        assert_eq!(icon_name(&pixmaps), FALLBACK_ICON);
    }
    let pixmaps = [render(&[1, 2, 3, 255], 1, 1, 24).ok_or("render")?];
    assert_eq!(icon_name(&pixmaps), "");
    Ok(())
}

fn item(label: &str, kind: MenuKind, checked: bool, children: Vec<MenuItem>) -> MenuItem {
    MenuItem {
        id: label.to_owned(),
        label: label.to_owned(),
        kind,
        checked,
        command: matches!(kind, MenuKind::Normal | MenuKind::Check | MenuKind::Radio)
            .then(|| json!({"id": label})),
        children,
    }
}

fn tray() -> (Tray, Channel<TrayEvent>) {
    let (sender, receiver) = channel();
    (Tray::new(sender), receiver)
}

fn events(receiver: &Channel<TrayEvent>) -> Vec<TrayEvent> {
    std::iter::from_fn(|| receiver.try_recv().ok()).collect()
}

#[test]
fn menu_keeps_separators_marks_and_radio_groups() -> Result<(), Box<dyn Error>> {
    let menu = [
        item("run_it", MenuKind::Normal, false, vec![]),
        item("-", MenuKind::Separator, false, vec![]),
        item("on", MenuKind::Check, true, vec![]),
        item("a", MenuKind::Radio, false, vec![]),
        item("b", MenuKind::Radio, false, vec![]),
        item(
            "sub",
            MenuKind::Submenu,
            false,
            vec![
                item("c", MenuKind::Radio, false, vec![]),
                item("d", MenuKind::Radio, true, vec![]),
                item(
                    "deeper",
                    MenuKind::Submenu,
                    false,
                    vec![item("e", MenuKind::Normal, false, vec![])],
                ),
            ],
        ),
    ];
    let compiled = compile_menu(&menu);
    let [
        ksni::MenuItem::Standard(run),
        ksni::MenuItem::Separator,
        ksni::MenuItem::Checkmark(check),
        ksni::MenuItem::RadioGroup(group),
        ksni::MenuItem::SubMenu(sub),
    ] = compiled.as_slice()
    else {
        return Err("unexpected menu shape".into());
    };
    assert_eq!(run.label, "run__it");
    assert!(check.checked);
    assert_eq!((group.options.len(), group.selected), (2, usize::MAX));
    let [
        ksni::MenuItem::RadioGroup(inner),
        ksni::MenuItem::SubMenu(deeper),
    ] = sub.submenu.as_slice()
    else {
        return Err("unexpected submenu shape".into());
    };
    assert_eq!(inner.selected, 1);
    assert_eq!(deeper.submenu.len(), 0);

    let (mut tray, receiver) = tray();
    (run.activate)(&mut tray);
    (check.activate)(&mut tray);
    (inner.select)(&mut tray, 0);
    (inner.select)(&mut tray, 9);
    ksni::Tray::activate(&mut tray, 0, 0);
    ksni::Tray::secondary_activate(&mut tray, 0, 0);
    assert_eq!(
        events(&receiver),
        [
            TrayEvent::Command(json!({"id":"run_it"})),
            TrayEvent::Command(json!({"id":"on"})),
            TrayEvent::Command(json!({"id":"c"})),
            TrayEvent::Activate,
            TrayEvent::SecondaryActivate,
        ]
    );
    Ok(())
}

#[test]
fn flattened_spec_has_one_submenu_level_and_icon_name_follows_pixmaps() -> Result<(), Box<dyn Error>>
{
    let spec = build_tray_menu_spec(&json!({
        "actions":[{"id":"think","group":"work","label":"Think"}],
    }));
    assert!(
        spec.iter()
            .flat_map(|entry| &entry.children)
            .all(|child| child.kind != MenuKind::Submenu)
    );
    let (mut tray, _receiver) = tray();
    assert_eq!(ksni::Tray::icon_name(&tray), FALLBACK_ICON);
    let icon = render(&[1, 2, 3, 255], 1, 1, 24).ok_or("render")?;
    tray.set(spec, vec![icon], "Thinking".to_owned());
    assert_eq!(ksni::Tray::icon_name(&tray), "");
    assert_eq!(ksni::Tray::tool_tip(&tray).description, "Thinking");
    assert_eq!(ksni::Tray::id(&tray), "gemini-chan-overlay");
    Ok(())
}

#[test]
fn sync_reports_only_changes() {
    let mut handle = TrayHandle::disabled();
    let menu = [item("a", MenuKind::Normal, false, vec![])];
    assert!(handle.sync(&menu, None, "x"));
    assert!(!handle.sync(&menu, None, "x"));
    assert!(handle.sync(&menu, None, "y"));
    assert!(handle.sync(&[], None, "y"));
    handle.shutdown();
}

#[test]
fn no_session_bus_is_not_fatal() -> Result<(), Box<dyn Error>> {
    const CHILD: &str = "GC_TRAY_NO_BUS_CHILD";
    if std::env::var_os(CHILD).is_some() {
        let (sender, _receiver) = channel();
        let mut handle = TrayHandle::spawn(sender);
        assert!(!handle.is_active());
        handle.sync(&[], None, "still fine");
        handle.shutdown();
        return Ok(());
    }
    // The environment cannot be changed in-process here, so run this test again in a child.
    let dir = tempfile::tempdir()?;
    let status = process::Command::new(std::env::current_exe()?)
        .args(["--exact", "no_session_bus_is_not_fatal"])
        .env(CHILD, "1")
        .env("DBUS_SESSION_BUS_ADDRESS", "")
        .env("XDG_RUNTIME_DIR", dir.path())
        .status()?;
    assert!(status.success());
    Ok(())
}

#[test]
fn weekly_quota_entries_stay_in_one_tray_submenu() -> Result<(), Box<dyn Error>> {
    let spec = build_tray_menu_spec(&json!({
        "config":{"weeklyQuotaSegmentMode":"schedule","weeklyQuotaDays":[1,2,3,4,5]},
    }));
    let weekly = spec
        .iter()
        .find(|entry| entry.id == "weeklyQuota")
        .ok_or("weekly submenu")?;
    assert!(
        weekly
            .children
            .iter()
            .all(|child| child.kind != MenuKind::Submenu)
    );
    let ids = |kind| {
        weekly
            .children
            .iter()
            .filter(move |child| child.kind == kind && child.checked)
            .map(|child| child.id.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(MenuKind::Radio), ["weeklyQuota.schedule"]);
    assert_eq!(
        ids(MenuKind::Check),
        [
            "weekday.1",
            "weekday.2",
            "weekday.3",
            "weekday.4",
            "weekday.5"
        ]
    );
    let count = |prefix: &str| {
        weekly
            .children
            .iter()
            .filter(|child| child.id.starts_with(prefix))
            .count()
    };
    assert_eq!(count("weekday."), 7);
    assert_eq!(count("weeklyQuota.segments."), 9);
    Ok(())
}

#[test]
fn api_estimate_entries_stay_in_one_tray_submenu() -> Result<(), Box<dyn Error>> {
    let snapshot = json!({"labels":{},"apiValue":{"provider":"claude","period":"5h"}});
    let spec = build_tray_menu_spec(&snapshot);
    let api = spec
        .iter()
        .find(|entry| entry.id == "apiValue")
        .ok_or("api submenu")?;
    assert!(api.children.iter().all(|child| child.children.is_empty()));
    let checked: Vec<_> = api
        .children
        .iter()
        .filter(|child| child.checked)
        .map(|child| child.id.as_str())
        .collect();
    assert_eq!(
        checked,
        ["apiValue.apiProvider.claude", "apiValue.apiPeriod.5h"]
    );
    let commands: Vec<_> = api
        .children
        .iter()
        .filter_map(|c| c.command.clone())
        .collect();
    assert_eq!(commands.len(), 5);
    assert!(commands.iter().all(|c| c["type"] == "set_api_value"));
    Ok(())
}

#[test]
fn monitor_entries_compile_to_one_tray_submenu_with_radio_groups() -> Result<(), Box<dyn Error>> {
    let snapshot = json!({
        "labels":{"monitor":"Monitor","monitorAuto":"Automatic","monitorDisconnected":"disconnected"},
        "overlayConfig":{"monitor":"HDMI-A-1"},
        "monitors":[
            {"name":"DP-1","logicalSize":[2560,1440]},
            {"name":"eDP-1","logicalSize":null},
        ],
    });
    let spec = build_tray_menu_spec(&snapshot);
    let monitor = spec
        .iter()
        .find(|entry| entry.id == "monitor")
        .ok_or("monitor submenu")?;
    let ids: Vec<_> = monitor.children.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "monitor.auto",
            "monitor.DP-1",
            "monitor.eDP-1",
            "monitor.separator",
            "monitor.HDMI-A-1"
        ]
    );
    assert!(monitor.children.iter().all(|c| c.children.is_empty()));
    let compiled = compile_menu(&spec);
    let sub = compiled
        .iter()
        .find_map(|entry| match entry {
            ksni::MenuItem::SubMenu(sub) if sub.label == "Monitor" => Some(sub),
            _ => None,
        })
        .ok_or("compiled monitor submenu")?;
    let [
        ksni::MenuItem::RadioGroup(connected),
        ksni::MenuItem::Separator,
        ksni::MenuItem::RadioGroup(saved),
    ] = sub.submenu.as_slice()
    else {
        return Err("unexpected monitor submenu shape".into());
    };
    let labels: Vec<_> = connected.options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Automatic", "DP-1 (2560×1440)", "eDP-1"]);
    assert_eq!(connected.selected, usize::MAX);
    assert_eq!(saved.options.len(), 1);
    assert_eq!(saved.options[0].label, "HDMI-A-1 (disconnected)");
    assert_eq!(saved.selected, 0);

    let (mut tray, receiver) = tray();
    (connected.select)(&mut tray, 1);
    assert_eq!(
        events(&receiver),
        [TrayEvent::Command(
            json!({"type":"set_config","patch":{"monitor":"DP-1"}})
        )]
    );
    Ok(())
}
