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
        "low_quota" => 1.5,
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
    let quota_is_low = matches!(quota_tier, "low" | "critical" | "empty");
    let available: Vec<&str> = actions
        .iter()
        .map(String::as_str)
        .filter(|id| {
            (*id != "edge_peek" || near_edge)
                && (*id != "quota_half" || quota_tier == "half")
                // A reminder, so it never repeats back to back.
                && (*id != "low_quota" || (quota_is_low && last != Some("low_quota")))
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
