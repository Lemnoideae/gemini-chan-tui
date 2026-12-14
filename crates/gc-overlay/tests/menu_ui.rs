//! Headless tests for popover menu geometry and level state.
use gc_overlay::{
    menu::{MenuItem, MenuKind},
    menu_ui::{Change, Layout, MenuState, enabled, measure, paint, placement, window_origin},
    text::TextRenderer,
};
use serde_json::json;

fn item(id: &str, kind: MenuKind, children: Vec<MenuItem>) -> MenuItem {
    MenuItem {
        id: id.to_owned(),
        label: id.to_owned(),
        kind,
        checked: false,
        command: matches!(kind, MenuKind::Normal | MenuKind::Radio).then(|| json!({"id": id})),
        children,
    }
}

fn items() -> Vec<MenuItem> {
    let nested = item(
        "nested",
        MenuKind::Submenu,
        vec![item("leaf", MenuKind::Radio, vec![])],
    );
    let mut disabled = item("disabled", MenuKind::Normal, vec![]);
    disabled.command = None;
    vec![
        item("run", MenuKind::Normal, vec![]),
        item("sep", MenuKind::Separator, vec![]),
        item("sub", MenuKind::Submenu, vec![nested]),
        disabled,
        item("empty", MenuKind::Submenu, vec![]),
    ]
}

#[test]
fn layout_sizes_rows_separators_and_width() {
    let layout = Layout::new(&items(), |_| 100);
    assert_eq!(
        layout.rows,
        [(6, 26), (32, 9), (41, 26), (67, 26), (93, 26)]
    );
    assert_eq!((layout.width, layout.height), (180, 125));
    assert_eq!(Layout::new(&items(), |_| 200).width, 258);
    assert_eq!(Layout::new(&items(), |_| 900).width, 320);
    assert_eq!(layout.submenu_anchor(2), (0, 41, 180, 26));
}

#[test]
fn hits_skip_separators_disabled_entries_and_outside_points() {
    let items = items();
    let layout = Layout::new(&items, |_| 100);
    assert_eq!(layout.hit(&items, 10.0, 6.0), Some(0));
    assert_eq!(layout.hit(&items, 10.0, 36.0), None);
    assert_eq!(layout.hit(&items, 10.0, 66.9), Some(2));
    assert_eq!(layout.hit(&items, 10.0, 70.0), None);
    assert_eq!(layout.hit(&items, 10.0, 100.0), None);
    assert_eq!(layout.hit(&items, -1.0, 6.0), None);
    assert_eq!(layout.hit(&items, 180.0, 6.0), None);
    assert!(!enabled(&items[3]));
}

#[test]
fn cascade_direction_is_inherited() {
    assert!(!placement(false, false).anchor_right);
    assert!(placement(true, false).anchor_right);
    assert!(!placement(true, false).gravity_left);
    assert!(!placement(true, true).anchor_right);
    assert!(placement(true, true).gravity_left);
    let mut menu = MenuState::new(items());
    menu.hover(0, Some(2));
    menu.configure(1, -180);
    menu.hover(1, Some(0));
    assert_eq!(menu.levels().len(), 3);
    assert!(menu.levels()[2].leftward);
}

#[test]
fn window_origin_follows_the_anchor() {
    let output = (1707, 1067);
    assert_eq!(
        window_origin(output, false, true, (399, 313), (367, 330)),
        (941, 424)
    );
    assert_eq!(
        window_origin(output, true, false, (10, 20), (92, 92)),
        (10, 20)
    );
}

#[test]
fn levels_may_draw_only_after_configure() {
    let mut menu = MenuState::new(items());
    assert!(!menu.can_draw(0));
    menu.configure(0, 0);
    assert!(menu.can_draw(0));
    assert_eq!(menu.hover(0, Some(2)), [Change::Redraw(0), Change::Open]);
    assert!(!menu.can_draw(1));
    menu.configure(1, 180);
    assert!(menu.can_draw(1));
    assert!(!menu.can_draw(2));
}

#[test]
fn hover_opens_keeps_and_closes_submenus() {
    let mut menu = MenuState::new(items());
    menu.hover(0, Some(2));
    assert_eq!(menu.items(1)[0].id, "nested");
    assert_eq!(menu.hover(0, Some(2)), []);
    assert_eq!(menu.hover(0, None), []);
    assert_eq!(menu.levels()[0].hover, Some(2));
    assert_eq!(
        menu.hover(0, Some(0)),
        [Change::Redraw(0), Change::CloseFrom(1)]
    );
    assert_eq!(menu.levels().len(), 1);
    assert_eq!(menu.hover(0, None), [Change::Redraw(0)]);
}

#[test]
fn activation_runs_commands_only_for_enabled_entries() {
    let mut menu = MenuState::new(items());
    assert_eq!(menu.activate(0, 0), [Change::Run(json!({"id":"run"}))]);
    assert_eq!(menu.activate(0, 1), []);
    assert_eq!(menu.activate(0, 3), []);
    assert_eq!(menu.activate(0, 9), []);
    assert!(menu.activate(0, 2).contains(&Change::Open));
}

#[test]
fn labels_are_measured_and_painted_at_device_scale() -> Result<(), Box<dyn std::error::Error>> {
    let mut text = TextRenderer::new()?;
    assert!(measure(&mut text, "한국어 English") > measure(&mut text, "a"));
    let items = items();
    let layout = Layout::new(&items, |label| measure(&mut text, label));
    let pixmap = paint(&mut text, &items, &layout, Some(0), 1.5).ok_or("paint")?;
    assert_eq!(pixmap.width(), 270);
    assert!(pixmap.data().iter().any(|byte| *byte != 0));
    Ok(())
}

#[test]
fn escape_closes_one_level_and_then_the_whole_menu() {
    let mut state = MenuState::new(items());
    let parent = items()
        .iter()
        .position(|item| !item.children.is_empty())
        .unwrap_or_default();
    state.configure(0, 0);
    let _ = state.hover(0, Some(parent));
    assert_eq!(state.levels().len(), 2);
    assert_eq!(state.escape(2), Some(1));
    assert_eq!(state.levels().len(), 1);
    assert_eq!(state.escape(1), None);
}

#[test]
fn only_a_menu_that_had_focus_closes_on_losing_it() {
    let mut focus = gc_overlay::menu_ui::FocusTracker::default();
    focus.leave();
    assert!(!focus.lost());
    focus.enter();
    focus.leave();
    assert!(focus.lost());
    focus.enter();
    assert!(!focus.lost());
}
