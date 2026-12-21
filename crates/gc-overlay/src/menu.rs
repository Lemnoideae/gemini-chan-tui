//! Headless context and tray menu models.
use gc_engine::frames::characters::CharacterId;
use serde::Serialize;
use serde_json::{Value, json};

use crate::monitor::{MonitorInfo, format_menu_label};
use gc_engine::upstream::quota_format::{
    WEEKLY_CALENDAR_ORDER, normalize_weekly_quota_days, normalize_weekly_quota_segments,
};

/// Rendering and interaction kind of a menu item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum MenuKind {
    /// A command.
    Normal,
    /// An independent boolean.
    Check,
    /// One selection among alternatives.
    Radio,
    /// A nested menu.
    Submenu,
    /// A visual separator.
    Separator,
}
/// A localized menu entry and its command payload.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MenuItem {
    /// Stable menu identifier.
    pub id: String,
    /// Localized display title.
    pub label: String,
    /// Item interaction kind.
    pub kind: MenuKind,
    /// Checked state for toggle and radio items.
    pub checked: bool,
    /// Bridge-compatible action payload.
    pub command: Option<Value>,
    /// Nested entries.
    pub children: Vec<Self>,
}
struct Builder<'a> {
    labels: &'a Value,
}
impl Builder<'_> {
    fn label(&self, key: &str) -> String {
        self.labels
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or(key)
            .to_owned()
    }
    fn item(
        &self,
        id: &str,
        kind: MenuKind,
        command: Option<Value>,
        checked: bool,
        children: Vec<MenuItem>,
        title: Option<String>,
    ) -> MenuItem {
        MenuItem {
            id: id.to_owned(),
            label: title.unwrap_or_else(|| self.label(id)),
            kind,
            checked,
            command,
            children,
        }
    }
    fn normal(&self, id: &str, command: Value) -> MenuItem {
        self.item(id, MenuKind::Normal, Some(command), false, vec![], None)
    }
    fn separator(&self, id: &str) -> MenuItem {
        self.item(id, MenuKind::Separator, None, false, vec![], None)
    }
    fn submenu(&self, id: &str, children: Vec<MenuItem>) -> MenuItem {
        self.item(id, MenuKind::Submenu, None, false, children, None)
    }
    fn radio(&self, id: &str, command: Value, checked: bool, title: Option<String>) -> MenuItem {
        self.item(id, MenuKind::Radio, Some(command), checked, vec![], title)
    }
    fn check(&self, id: &str, command: Value, checked: bool) -> MenuItem {
        self.item(id, MenuKind::Check, Some(command), checked, vec![], None)
    }
}
fn patch(field: &str, value: Value) -> Value {
    let mut fields = serde_json::Map::new();
    fields.insert(field.to_owned(), value);
    json!({"type":"set_config", "patch": fields})
}
fn flag(v: &Value, key: &str, default: bool) -> bool {
    v.get(key).and_then(Value::as_bool).unwrap_or(default)
}
fn text<'a>(v: &'a Value, key: &str, default: &'a str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or(default)
}
fn items(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn ring_display<'a>(cfg: &'a Value, kind: &str) -> &'a str {
    let (mode, show) = if kind == "ctx" {
        ("ctxRingDisplay", "showCtx")
    } else {
        ("quotaRingDisplay", "showQuota")
    };
    match cfg.get(mode).and_then(Value::as_str) {
        Some(v @ ("always" | "click" | "hidden")) => v,
        _ if flag(cfg, show, true) => "always",
        _ => "hidden",
    }
}
fn widgets(b: &Builder<'_>, cfg: &Value) -> Vec<MenuItem> {
    let mut result = Vec::new();
    for (id, field) in [("character", "showCharacter"), ("bubble", "showBubble")] {
        let v = flag(cfg, field, true);
        result.push(b.check(id, patch(field, json!(!v)), v));
    }
    for (id, field) in [("ctx", "ctxRingDisplay"), ("quota", "quotaRingDisplay")] {
        let children = ["always", "click", "hidden"]
            .iter()
            .map(|mode| {
                b.radio(
                    &format!("{id}.{mode}"),
                    patch(field, json!(mode)),
                    ring_display(cfg, id) == *mode,
                    Some(b.label(&format!("ringDisplay.{mode}"))),
                )
            })
            .collect();
        result.push(b.submenu(id, children));
    }
    result
}
fn poses(b: &Builder<'_>, snap: &Value, config: &Value) -> Vec<MenuItem> {
    let pinned = config
        .get("pinned")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty());
    let mut result = vec![b.radio(
        "pose.auto",
        json!({"type":"select_pose","poseId":null}),
        pinned.is_none(),
        Some(b.label("auto")),
    )];
    for group in ["work", "reaction", "vibe"] {
        let children = items(&snap["actions"])
            .iter()
            .filter_map(|action| {
                let id = action.get("id")?.as_str().filter(|s| !s.is_empty())?;
                (text(action, "group", "vibe") == group).then(|| {
                    b.radio(
                        &format!("pose.{id}"),
                        json!({"type":"select_pose","poseId":id}),
                        pinned == Some(id),
                        Some(text(action, "label", id).to_owned()),
                    )
                })
            })
            .collect();
        result.push(b.submenu(&format!("poseGroup.{group}"), children));
    }
    result
}
fn options(b: &Builder<'_>, id: &str, field: &str, vals: &[&str], current: &str) -> MenuItem {
    b.submenu(
        id,
        vals.iter()
            .map(|v| {
                b.radio(
                    &format!("{id}.{v}"),
                    patch(field, json!(v)),
                    *v == current,
                    Some(if id == "anchor" || id == "shadow" {
                        b.label(&format!("{id}.{v}"))
                    } else {
                        (*v).to_owned()
                    }),
                )
            })
            .collect(),
    )
}
/// Standard and high-quality frames; the latter shows extraction progress while it runs.
fn frame_quality(b: &Builder<'_>, snap: &Value) -> MenuItem {
    let current = text(&snap["overlayConfig"], "frameQuality", "standard");
    let progress = &snap["hqExtract"];
    let hq_title = if progress["status"] == "extracting" {
        let count = |key: &str| progress[key].as_u64().unwrap_or(0).to_string();
        b.label("frameQuality.extracting")
            .replace("{done}", &count("done"))
            .replace("{total}", &count("total"))
    } else {
        b.label("frameQuality.hq")
    };
    let children = [
        ("standard", b.label("frameQuality.standard")),
        ("hq", hq_title),
    ]
    .into_iter()
    .map(|(value, title)| {
        b.radio(
            &format!("frameQuality.{value}"),
            patch("frameQuality", json!(value)),
            current == value,
            Some(title),
        )
    })
    .collect();
    b.submenu("frameQuality", children)
}
/// Parses one `monitors` snapshot entry, skipping malformed ones.
fn parse_monitor(entry: &Value) -> Option<MonitorInfo> {
    let name = entry.get("name")?.as_str().filter(|s| !s.is_empty())?;
    let size = entry
        .get("logicalSize")
        .and_then(Value::as_array)
        .and_then(|pair| {
            let dim = |i: usize| {
                pair.get(i)
                    .and_then(Value::as_i64)
                    .and_then(|v| i32::try_from(v).ok())
            };
            (pair.len() == 2).then_some((dim(0)?, dim(1)?))
        });
    Some(MonitorInfo {
        name: name.to_owned(),
        description: None,
        make: None,
        model: entry
            .get("model")
            .and_then(Value::as_str)
            .map(str::to_owned),
        logical_position: None,
        logical_size: size,
        scale_factor: 1,
    })
}
/// Automatic placement, each connected output, and a saved output that is not connected.
fn monitor(b: &Builder<'_>, snap: &Value) -> MenuItem {
    let preferred = snap["overlayConfig"]
        .get("monitor")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let mut children = vec![b.radio(
        "monitor.auto",
        patch("monitor", Value::Null),
        preferred.is_none(),
        Some(b.label("monitorAuto")),
    )];
    let mut found = false;
    for info in items(&snap["monitors"]).iter().filter_map(parse_monitor) {
        found |= preferred == Some(info.name.as_str());
        children.push(b.radio(
            &format!("monitor.{}", info.name),
            patch("monitor", json!(info.name)),
            preferred == Some(info.name.as_str()),
            Some(format_menu_label(&info)),
        ));
    }
    if let Some(saved) = preferred.filter(|_| !found) {
        children.push(b.separator("monitor.separator"));
        children.push(b.radio(
            &format!("monitor.{saved}"),
            patch("monitor", json!(saved)),
            true,
            Some(format!("{saved} ({})", b.label("monitorDisconnected"))),
        ));
    }
    b.submenu("monitor", children)
}
/// Weekly quota segment mode, weekday and custom count entries in one level.
fn weekly_quota(b: &Builder<'_>, config: &Value) -> MenuItem {
    let mode = text(config, "weeklyQuotaSegmentMode", "schedule");
    let days = normalize_weekly_quota_days(&config["weeklyQuotaDays"]);
    let segments = normalize_weekly_quota_segments(&config["weeklyQuotaSegments"]);
    let mut children: Vec<_> = ["off", "schedule", "custom"]
        .iter()
        .map(|value| {
            b.radio(
                &format!("weeklyQuota.{value}"),
                patch("weeklyQuotaSegmentMode", json!(value)),
                mode == *value,
                None,
            )
        })
        .collect();
    children.push(b.separator("weeklyQuota.separator.days"));
    for day in WEEKLY_CALENDAR_ORDER {
        let checked = days.contains(&day);
        let next: Vec<u8> = WEEKLY_CALENDAR_ORDER
            .into_iter()
            .filter(|other| days.contains(other) != (*other == day))
            .collect();
        // The last active day cannot be unchecked: an empty set would mean every day.
        let next = if next.is_empty() { days.clone() } else { next };
        children.push(b.check(
            &format!("weekday.{day}"),
            json!({"type":"set_config","patch":{
                "weeklyQuotaSegmentMode":"schedule","weeklyQuotaDays":next}}),
            checked,
        ));
    }
    children.push(b.separator("weeklyQuota.separator.segments"));
    for count in [2, 3, 4, 5, 6, 7, 10, 14, 20] {
        children.push(b.radio(
            &format!("weeklyQuota.segments.{count}"),
            json!({"type":"set_config","patch":{
                "weeklyQuotaSegmentMode":"custom","weeklyQuotaSegments":count}}),
            mode == "custom" && segments == count,
            Some(format!("{} {count}", b.label("weeklyQuota.segments"))),
        ));
    }
    b.submenu("weeklyQuota", children)
}
/// API estimate provider and period in one level. Neither changes the pool or the character.
fn api_value(b: &Builder<'_>, snap: &Value) -> MenuItem {
    let api = &snap["apiValue"];
    let provider = text(api, "provider", "auto");
    let period = text(api, "period", "weekly");
    let entry = |field: &str, value: &str, current: &str, title: String| {
        b.radio(
            &format!("apiValue.{field}.{value}"),
            json!({"type":"set_api_value","patch":{field: value}}),
            current == value,
            Some(title),
        )
    };
    let mut children = vec![
        entry("apiProvider", "auto", provider, b.label("auto")),
        entry("apiProvider", "gemini", provider, "Gemini".into()),
        entry("apiProvider", "claude", provider, "Claude·GPT".into()),
    ];
    children.push(b.separator("apiValue.separator"));
    children.push(entry("apiPeriod", "weekly", period, b.label("apiWeekly")));
    children.push(entry("apiPeriod", "5h", period, "5h".into()));
    b.submenu("apiValue", children)
}
/// Build the nested menu for a bridge-shaped snapshot.
#[must_use]
#[expect(
    clippy::too_many_lines,
    reason = "the menu declaration follows the ordered reference specification"
)]
pub fn build_menu_spec(snap: &Value) -> Vec<MenuItem> {
    let labels = &snap["labels"];
    let cfg = &snap["overlayConfig"];
    let config = &snap["config"];
    let quota = &snap["quota"];
    let toy = &snap["toy"];
    let b = Builder { labels };
    let mut action_items: Vec<_> = [
        ("pet", "pet"),
        ("poke", "poke"),
        ("feed", "feed"),
        ("next", "pin_next"),
    ]
    .iter()
    .map(|(key, action)| b.normal(key, json!({"type":"action","name":action})))
    .collect();
    if labels
        .get("popBubble")
        .is_some_and(|v| !v.is_null() && v != "" && v != false)
    {
        action_items.push(b.normal("popBubble", json!({"type":"pop_bubble"})));
    }
    let toy_items = [
        ("toyNone", Value::Null),
        ("toyFeather", json!("feather")),
        ("toyYarn", json!("yarn")),
    ]
    .into_iter()
    .map(|(key, value)| {
        let checked = toy.get("kind").unwrap_or(&Value::Null) == &value;
        b.radio(key, json!({"type":"set_toy","kind":value}), checked, None)
    })
    .collect();
    let selection = quota
        .get("selection")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    let mut pools = vec![b.radio(
        "pool.auto",
        json!({"type":"set_quota_pool","poolId":null}),
        selection.is_none(),
        Some(b.label("auto")),
    )];
    for pool in items(&quota["pools"]) {
        if let Some(id) = pool
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            let title = text(pool, "label", id);
            pools.push(b.radio(
                &format!("pool.{id}"),
                json!({"type":"set_quota_pool","poolId":id}),
                selection == Some(id),
                Some(if title.is_empty() { id } else { title }.to_owned()),
            ));
        }
    }
    pools.push(b.separator("pool.separator"));
    pools.push(b.normal(
        "refreshQuota",
        json!({"type":"action","name":"refresh_quota"}),
    ));
    let skin = text(config, "skin", "auto");
    let mut skins = vec![b.radio(
        "skin.auto",
        json!({"type":"set_skin","skinId":"auto"}),
        skin == "auto",
        Some(b.label("skinAuto")),
    )];
    for entry in items(&snap["availableSkins"]) {
        if let Some(id) = entry
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            let fallback = if id == "default" {
                b.label("skinDefault")
            } else {
                text(entry, "name", id).to_owned()
            };
            let title = entry
                .get("label")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or(&fallback);
            skins.push(b.radio(
                &format!("skin.{id}"),
                json!({"type":"set_skin","skinId":id}),
                skin == id,
                Some(title.to_owned()),
            ));
        }
    }
    let languages = [
        ("ko", "한국어"),
        ("en", "English"),
        ("ja", "日本語"),
        ("zh", "简体中文"),
        ("zh-TW", "繁體中文"),
    ]
    .iter()
    .map(|(lang, title)| {
        b.radio(
            &format!("language.{lang}"),
            json!({"type":"set_language","language":lang}),
            text(config, "language", "ko") == *lang,
            Some((*title).to_owned()),
        )
    })
    .collect();
    let simple = |id: &str, field: &str, values: &[&str], default: &str| {
        b.submenu(
            id,
            values
                .iter()
                .map(|v| {
                    b.radio(
                        v,
                        patch(field, json!(v)),
                        text(cfg, field, default) == *v,
                        None,
                    )
                })
                .collect(),
        )
    };
    let always = flag(cfg, "alwaysShow", false);
    let claude = text(&snap["character"], "id", "gemini") == "claude";
    let mode = text(&snap["character"], "mode", "auto");
    let characters = [
        ("auto", b.label("characterAuto")),
        ("gemini", CharacterId::Gemini.name().to_owned()),
        ("claude", CharacterId::Claude.name().to_owned()),
    ]
    .into_iter()
    .map(|(value, title)| {
        b.radio(
            &format!("characterSelect.{value}"),
            json!({"type":"set_character","mode":value}),
            mode == value,
            Some(title),
        )
    })
    .collect();
    vec![
        b.item(
            "visibility",
            MenuKind::Normal,
            Some(json!({"type":"set_visibility","mode":"toggle"})),
            false,
            vec![],
            Some(b.label(match flag(snap, "characterVisible", true) {
                true if claude => "hideClaude",
                true => "hide",
                false => "show",
            })),
        ),
        b.check(
            "alwaysShow",
            json!({"type":"set_always_show","enabled":!always}),
            always,
        ),
        b.submenu("characterSelect", characters),
        b.submenu("widgets", widgets(&b, cfg)),
        b.separator("separator.1"),
        b.check(
            "auto",
            json!({"type":"action","name":"auto"}),
            flag(config, "autoMode", true),
        ),
        b.submenu("poses", poses(&b, snap, config)),
        b.submenu("actions", action_items),
        b.submenu("toy", toy_items),
        b.submenu("skin", skins),
        b.separator("separator.2"),
        b.submenu("quotaPool", pools),
        weekly_quota(&b, config),
        api_value(&b, snap),
        simple(
            "ctxReadout",
            "ctxReadout",
            &["percent", "tokens"],
            "percent",
        ),
        b.submenu(
            "size",
            [160, 220, 280, 360]
                .iter()
                .map(|n| {
                    b.radio(
                        &format!("size.{n}"),
                        patch("size", json!(n)),
                        cfg.get("size")
                            .and_then(Value::as_f64)
                            .unwrap_or(220.0)
                            .total_cmp(&f64::from(*n))
                            .is_eq(),
                        Some(n.to_string()),
                    )
                })
                .collect(),
        ),
        options(
            &b,
            "shadow",
            "shadow",
            &["off", "soft", "medium", "strong"],
            text(cfg, "shadow", "medium"),
        ),
        frame_quality(&b, snap),
        options(
            &b,
            "anchor",
            "anchor",
            &["bottom-right", "bottom-left", "top-right", "top-left"],
            text(cfg, "anchor", "bottom-right"),
        ),
        monitor(&b, snap),
        simple("layer", "layer", &["top", "overlay"], "top"),
        b.normal("resetPositions", json!({"type":"reset_positions"})),
        b.submenu("language", languages),
        b.separator("separator.3"),
        b.normal("quit", json!({"type":"quit"})),
    ]
}
/// Build the tray menu, flattening nested poses and widget modes to one level.
#[must_use]
pub fn build_tray_menu_spec(snap: &Value) -> Vec<MenuItem> {
    let mut flat = Vec::new();
    for mut entry in build_menu_spec(snap) {
        if entry.id == "poses" {
            flat.extend(entry.children);
        } else if entry.id == "widgets" {
            let children = std::mem::take(&mut entry.children);
            let (nested, direct): (Vec<_>, Vec<_>) = children
                .into_iter()
                .partition(|item| item.kind == MenuKind::Submenu);
            entry.children = direct;
            flat.push(entry);
            flat.extend(nested);
        } else {
            flat.push(entry);
        }
    }
    flat
}
