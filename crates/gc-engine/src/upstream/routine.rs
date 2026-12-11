//! Time-of-day routine, weighted ambient selection, and sleep edges.
use crate::{Rng, clock::Calendar};
use serde::Serialize;

/// Routine fields consumed by the companion scheduler.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    /// Time-of-day slot.
    pub slot: &'static str,
    /// Whether the noon special is eligible.
    pub is_noon_window: bool,
    /// Calendar date in local time.
    pub local_date_key: String,
    /// Festival, currently always null upstream.
    pub festival: Option<&'static str>,
    /// Greeting scene when applicable.
    pub greeting_scene: Option<&'static str>,
    /// Local date assigned to the greeting scene.
    pub greeting_date_key: Option<String>,
}
fn date_key(year: i32, month: u8, day: u8) -> String {
    let year = year.to_string();
    format!(
        "{}{}-{month:02}-{day:02}",
        "0".repeat(4_usize.saturating_sub(year.len())),
        year
    )
}
fn previous_date(c: Calendar) -> (i32, u8, u8) {
    if c.day > 1 {
        return (c.year, c.month, c.day - 1);
    }
    let (year, month) = if c.month == 1 {
        (c.year - 1, 12)
    } else {
        (c.year, c.month - 1)
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let day = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (year, month, day)
}
/// Evaluate routine from already resolved local calendar fields.
#[must_use]
pub fn evaluate(c: Calendar) -> Routine {
    let hour = c.hour;
    let minute = u16::from(hour) * 60 + u16::from(c.minute);
    let slot = if !(6..22).contains(&hour) {
        "late_night"
    } else if hour < 11 {
        "morning"
    } else if hour < 17 {
        "daytime"
    } else {
        "evening"
    };
    let local_date_key = date_key(c.year, c.month, c.day);
    let greeting_scene = if slot == "morning" {
        Some("morning")
    } else if !(4..22).contains(&hour) {
        Some("late_night")
    } else {
        None
    };
    let greeting_date_key = greeting_scene.map(|scene| {
        if scene == "late_night" && hour < 4 {
            let (y, m, d) = previous_date(c);
            date_key(y, m, d)
        } else {
            local_date_key.clone()
        }
    });
    Routine {
        slot,
        is_noon_window: (690..=840).contains(&minute),
        local_date_key,
        festival: None,
        greeting_scene,
        greeting_date_key,
    }
}
fn weight(id: &str, routine: &Routine) -> f64 {
    match id {
        "edge_peek" => 4.0,
        "quota_half" => 3.0,
        "noon_wrist_stretch" if routine.is_noon_window => 3.2,
        "morning_stretch" if routine.slot == "morning" => 3.5,
        "coffee" if routine.slot == "morning" => 2.0,
        "evening_lamp" if routine.slot == "evening" => 3.0,
        "music" if routine.slot == "evening" => 1.8,
        "reading" if routine.slot == "evening" => 1.5,
        "bedtime_blanket" if routine.slot == "late_night" => 2.2,
        "evening_lamp" if routine.slot == "late_night" => 1.8,
        "spin" | "wave" if routine.slot == "late_night" => 0.2,
        _ => 1.0,
    }
}
/// Select an ambient action and consume one RNG draw only when the pool is nonempty.
#[must_use]
pub fn pick_ambient<'a>(
    actions: &'a [String],
    routine: &Routine,
    near_edge: bool,
    quota_tier: &str,
    last: Option<&str>,
    rng: &mut impl Rng,
) -> Option<&'a str> {
    let available: Vec<&str> = actions
        .iter()
        .map(String::as_str)
        .filter(|id| {
            (*id != "edge_peek" || near_edge)
                && (*id != "quota_half" || quota_tier == "half")
                && *id != "pet_nuzzle"
        })
        .collect();
    let alternatives: Vec<&str> = available
        .iter()
        .copied()
        .filter(|id| Some(*id) != last)
        .collect();
    let pool = if alternatives.is_empty() {
        &available
    } else {
        &alternatives
    };
    if pool.is_empty() {
        return None;
    }
    let mut draw = rng.next_f64() * pool.iter().map(|id| weight(id, routine)).sum::<f64>();
    for id in pool {
        draw -= weight(id, routine);
        if draw < 0.0 {
            return Some(id);
        }
    }
    pool.last().copied()
}
fn same_js_id(a: Option<&serde_json::Value>, b: Option<&serde_json::Value>) -> bool {
    use serde_json::Value;
    match (a, b) {
        (None, None) => true,
        (Some(Value::Array(_) | Value::Object(_)), Some(other)) => std::ptr::eq(a.unwrap(), other),
        (Some(Value::Number(a)), Some(Value::Number(b))) => a.as_f64() == b.as_f64(),
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

/// Select an action from plugin JSON, retaining the identity of composite IDs.
///
/// `last` is the previous action's original `id` reference, or `None` for JS
/// `undefined`. The returned reference points into `actions`.
///
/// # Errors
/// Returns an error if an action ID cannot be converted to a JavaScript property key.
pub fn pick_ambient_actions<'a>(
    actions: &'a [serde_json::Value],
    routine: &Routine,
    near_edge: bool,
    quota_tier: &str,
    last: Option<&serde_json::Value>,
    rng: &mut impl Rng,
) -> Result<Option<&'a serde_json::Value>, gc_core::js::TypeError> {
    let available: Vec<_> = actions
        .iter()
        .filter(|action| {
            let id = action.get("id").and_then(serde_json::Value::as_str);
            (id != Some("edge_peek") || near_edge)
                && (id != Some("quota_half") || quota_tier == "half")
                && id != Some("pet_nuzzle")
        })
        .collect();
    let alternatives: Vec<_> = available
        .iter()
        .copied()
        .filter(|action| !same_js_id(action.get("id"), last))
        .collect();
    let pool = if alternatives.is_empty() {
        &available
    } else {
        &alternatives
    };
    if pool.is_empty() {
        return Ok(None);
    }
    let mut weighted = Vec::with_capacity(pool.len());
    let mut non_numeric = false;
    for action in pool {
        let id = action.get("id");
        let exact = id.and_then(serde_json::Value::as_str);
        let special = matches!(exact, Some("edge_peek" | "quota_half"))
            || (exact == Some("noon_wrist_stretch") && routine.is_noon_window);
        let amount = if special {
            weight(exact.unwrap_or_default(), routine)
        } else if matches!(routine.slot, "morning" | "evening" | "late_night") {
            let key = id.map_or_else(|| Ok("undefined".to_owned()), gc_core::js::to_string)?;
            if [
                "constructor",
                "__defineGetter__",
                "__defineSetter__",
                "hasOwnProperty",
                "__lookupGetter__",
                "__lookupSetter__",
                "isPrototypeOf",
                "propertyIsEnumerable",
                "toString",
                "valueOf",
                "__proto__",
                "toLocaleString",
            ]
            .contains(&key.as_str())
            {
                non_numeric = true;
            }
            weight(&key, routine)
        } else {
            1.0
        };
        weighted.push((*action, amount));
    }
    let mut draw = rng.next_f64() * weighted.iter().map(|(_, w)| *w).sum::<f64>();
    if non_numeric {
        draw = f64::NAN;
    }
    for (action, amount) in &weighted {
        draw -= amount;
        if draw < 0.0 {
            return Ok(Some(action));
        }
    }
    Ok(pool.last().copied())
}

/// Select a transition clip at a sleep-state edge.
#[must_use]
pub fn sleep_edge<'a>(
    previous: &str,
    next: &str,
    routine: &Routine,
    has_active_work: bool,
    available: &'a [String],
) -> Option<&'a str> {
    if has_active_work || previous == next {
        return None;
    }
    let id = if next == "sleeping" {
        "bedtime_blanket"
    } else if previous != "sleeping" {
        return None;
    } else if routine.slot == "morning" && available.iter().any(|id| id == "morning_stretch") {
        "morning_stretch"
    } else {
        "wake_peek"
    };
    available
        .iter()
        .find(|item| item.as_str() == id)
        .map(String::as_str)
}
