//! The frame-quality submenu in the context and tray menus.
use gc_overlay::{
    app::tray_changed,
    menu::{MenuItem, MenuKind, build_menu_spec, build_tray_menu_spec},
};
use serde_json::{Value, json};

fn snapshot(quality: &str, extract: &Value) -> Value {
    json!({
        "labels": {
            "frameQuality": "Quality",
            "frameQuality.standard": "Standard (392×252)",
            "frameQuality.hq": "High (560×360)",
            "frameQuality.extracting": "High (extracting {done}/{total})",
        },
        "overlayConfig": {"frameQuality": quality},
        "config": {},
        "quota": {},
        "toy": {},
        "hqExtract": extract,
    })
}

fn quality_menu(items: &[MenuItem]) -> Result<&MenuItem, String> {
    items
        .iter()
        .find(|item| item.id == "frameQuality")
        .ok_or_else(|| "frameQuality submenu".to_owned())
}

fn radios(menu: &MenuItem) -> Vec<(&str, &str, bool)> {
    menu.children
        .iter()
        .map(|child| (child.id.as_str(), child.label.as_str(), child.checked))
        .collect()
}

#[test]
fn quality_submenu_follows_shadow_and_checks_the_setting() -> Result<(), String> {
    let idle = json!({"status":"idle"});
    let menu = build_menu_spec(&snapshot("standard", &idle));
    let position = menu.iter().position(|item| item.id == "frameQuality");
    let shadow = menu.iter().position(|item| item.id == "shadow");
    assert_eq!(position, shadow.map(|index| index + 1));
    let quality = quality_menu(&menu)?;
    assert_eq!(
        (quality.label.as_str(), quality.kind),
        ("Quality", MenuKind::Submenu)
    );
    assert_eq!(
        radios(quality),
        [
            ("frameQuality.standard", "Standard (392×252)", true),
            ("frameQuality.hq", "High (560×360)", false)
        ]
    );
    assert!(
        quality
            .children
            .iter()
            .all(|child| child.kind == MenuKind::Radio)
    );
    assert_eq!(
        quality.children[1].command,
        Some(json!({"type":"set_config","patch":{"frameQuality":"hq"}}))
    );
    let hq = build_menu_spec(&snapshot("hq", &idle));
    assert_eq!(
        radios(quality_menu(&hq)?),
        [
            ("frameQuality.standard", "Standard (392×252)", false),
            ("frameQuality.hq", "High (560×360)", true)
        ]
    );
    // Without the setting, standard is the default.
    let mut unset = snapshot("standard", &idle);
    unset["overlayConfig"] = json!({});
    assert!(quality_menu(&build_menu_spec(&unset))?.children[0].checked);
    Ok(())
}

#[test]
fn extraction_progress_shows_in_both_menus() -> Result<(), String> {
    let snap = snapshot("hq", &json!({"status":"extracting","done":12,"total":37}));
    for menu in [build_menu_spec(&snap), build_tray_menu_spec(&snap)] {
        assert_eq!(
            radios(quality_menu(&menu)?)[1],
            ("frameQuality.hq", "High (extracting 12/37)", true)
        );
    }
    let idle = snapshot("hq", &json!({"status":"idle"}));
    assert!(tray_changed(&idle, &snap), "progress rebuilds the tray");
    let mut later = snap.clone();
    later["hqExtract"]["done"] = json!(13);
    assert!(tray_changed(&snap, &later));
    assert!(!tray_changed(&snap, &snap.clone()));
    Ok(())
}
