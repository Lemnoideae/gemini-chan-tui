//! Pure, Wayland-independent model of connected outputs: ordering, target resolution,
//! rebind decisions, cycling, and menu labels.
//!
//! The Wayland layer feeds [`MonitorInfo`] values in and carries out the decisions this
//! module returns, so every rule here can be tested without a compositor.

use serde::Serialize;

/// Longest menu label, in characters, that may carry a trailing model name. Longer labels
/// drop the model so the entry never clips against `menu_ui::MAX_W` (320 px).
const MAX_LABEL_WITH_MODEL_CHARS: usize = 32;

/// Connected Wayland output metadata exposed in snapshots and CLI output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonitorInfo {
    /// Connector name advertised by the compositor (e.g. "DP-1", "eDP-1").
    pub name: String,
    /// Optional human-readable description.
    pub description: Option<String>,
    /// Optional manufacturer string.
    pub make: Option<String>,
    /// Optional model string.
    pub model: Option<String>,
    /// Top-left position in global logical compositor coordinates.
    pub logical_position: Option<(i32, i32)>,
    /// Logical dimensions `(width, height)`.
    pub logical_size: Option<(i32, i32)>,
    /// Integer scale factor reported by `wl_output`.
    pub scale_factor: i32,
}

/// Sorts outputs deterministically: positioned outputs first, then `(x, y)` ascending
/// (left to right, top to bottom), then by `name`.
pub fn sort_monitors(monitors: &mut [MonitorInfo]) {
    monitors.sort_by(|a, b| {
        (a.logical_position.is_none(), a.logical_position, &a.name).cmp(&(
            b.logical_position.is_none(),
            b.logical_position,
            &b.name,
        ))
    });
}

/// What the configured `monitor` setting means for the currently connected outputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OutputResolution {
    /// No preference: use the compositor's default output.
    Auto,
    /// The preferred output is connected and should be bound.
    Pinned(String),
    /// A preferred output is configured but not connected; fall back to the default
    /// output while keeping the setting.
    Fallback {
        /// The configured output name that is currently missing.
        preferred: String,
    },
}

/// Resolves the configured preference against the connected outputs.
#[must_use]
pub fn resolve_target(preferred: Option<&str>, monitors: &[MonitorInfo]) -> OutputResolution {
    match preferred {
        None => OutputResolution::Auto,
        Some(name) if monitors.iter().any(|m| m.name == name) => {
            OutputResolution::Pinned(name.to_owned())
        }
        Some(name) => OutputResolution::Fallback {
            preferred: name.to_owned(),
        },
    }
}

/// What to do with a layer window given the desired resolution and its current binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RebindDecision {
    /// The binding already matches the desired state; do nothing.
    Keep,
    /// Recreate the surface on the named output, or on the compositor default for `None`.
    Rebind(Option<String>),
    /// The surface stays open but remembers a disconnected output; forget the binding
    /// without recreating the surface so the decision converges to [`Self::Keep`].
    ClearBoundFallback,
}

/// Decides whether a window must be rebound. Applying the result and asking again always
/// converges to [`RebindDecision::Keep`], so hotplug events cannot cause a rebuild loop.
#[must_use]
pub fn decide_rebind(
    desired: &OutputResolution,
    bound_output: Option<&str>,
    closed: bool,
) -> RebindDecision {
    match desired {
        OutputResolution::Auto => {
            if closed || bound_output.is_some() {
                RebindDecision::Rebind(None)
            } else {
                RebindDecision::Keep
            }
        }
        OutputResolution::Pinned(target) => {
            if closed || bound_output != Some(target.as_str()) {
                RebindDecision::Rebind(Some(target.clone()))
            } else {
                RebindDecision::Keep
            }
        }
        OutputResolution::Fallback { .. } => {
            if closed {
                RebindDecision::Rebind(None)
            } else if bound_output.is_some() {
                RebindDecision::ClearBoundFallback
            } else {
                RebindDecision::Keep
            }
        }
    }
}

/// Picks the output after the current one in `monitors` order (which must already be
/// sorted), wrapping around. `auto` is never part of the cycle. Returns `None` when fewer
/// than two outputs are connected.
///
/// The current output is `preferred` when it is connected, otherwise `active_output`
/// (where the window currently is); with neither, the first output is chosen.
#[must_use]
pub fn cycle_next_monitor(
    preferred: Option<&str>,
    active_output: Option<&str>,
    monitors: &[MonitorInfo],
) -> Option<String> {
    if monitors.len() <= 1 {
        return None;
    }
    let position_of =
        |name: Option<&str>| name.and_then(|name| monitors.iter().position(|m| m.name == name));
    let next = position_of(preferred)
        .or_else(|| position_of(active_output))
        .map_or(0, |idx| (idx + 1) % monitors.len());
    Some(monitors[next].name.clone())
}

/// Formats a menu entry label.
///
/// - With a logical size: `"DP-1 (2560×1440)"` (`×` is U+00D7); without: just the name.
/// - The model is appended as `"<label> · <model>"` only when it is non-empty after
///   trimming, differs from the name, has no control characters, and the whole label stays
///   within 32 characters. Otherwise it is omitted so the label never clips.
#[must_use]
pub fn format_menu_label(info: &MonitorInfo) -> String {
    let mut label = match info.logical_size {
        Some((w, h)) => format!("{} ({w}\u{d7}{h})", info.name),
        None => info.name.clone(),
    };
    if let Some(model) = info.model.as_deref().map(str::trim)
        && !model.is_empty()
        && model != info.name
        && !model.chars().any(char::is_control)
        && label.chars().count() + " \u{b7} ".chars().count() + model.chars().count()
            <= MAX_LABEL_WITH_MODEL_CHARS
    {
        label.push_str(" \u{b7} ");
        label.push_str(model);
    }
    label
}

/// One line of `--list-monitors` output, tab separated: connector name, geometry
/// (`WxH`, plus `+X+Y` when the position is known, or `-` without a size), scale such as
/// `2x`, and, when there is one, the model or else the description.
#[must_use]
pub fn format_monitor_line(info: &MonitorInfo) -> String {
    let geometry = match (info.logical_size, info.logical_position) {
        (Some((w, h)), Some((x, y))) => format!("{w}x{h}{x:+}{y:+}"),
        (Some((w, h)), None) => format!("{w}x{h}"),
        (None, _) => "-".to_owned(),
    };
    let label = [info.model.as_deref(), info.description.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|text| !text.is_empty());
    let mut line = format!("{}\t{geometry}\t{}x", info.name, info.scale_factor);
    if let Some(label) = label {
        line.push('\t');
        line.push_str(label);
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(name: &str, position: Option<(i32, i32)>) -> MonitorInfo {
        MonitorInfo {
            name: name.to_owned(),
            description: None,
            make: None,
            model: None,
            logical_position: position,
            logical_size: None,
            scale_factor: 1,
        }
    }

    fn names(monitors: &[MonitorInfo]) -> Vec<&str> {
        monitors.iter().map(|m| m.name.as_str()).collect()
    }

    #[test]
    fn sort_puts_positioned_outputs_first() {
        let mut monitors = vec![mon("A", None), mon("Z", Some((0, 0))), mon("B", None)];
        sort_monitors(&mut monitors);
        assert_eq!(names(&monitors), ["Z", "A", "B"]);
    }

    #[test]
    fn sort_orders_by_x_then_y_including_negative_coordinates() {
        let mut monitors = vec![
            mon("right", Some((1920, 0))),
            mon("below", Some((0, 1080))),
            mon("left", Some((-1920, 200))),
            mon("origin", Some((0, 0))),
            mon("above", Some((0, -1080))),
        ];
        sort_monitors(&mut monitors);
        assert_eq!(
            names(&monitors),
            ["left", "above", "origin", "below", "right"]
        );
    }

    #[test]
    fn sort_breaks_ties_by_name() {
        let mut monitors = vec![
            mon("HDMI-A-1", Some((0, 0))),
            mon("DP-2", Some((0, 0))),
            mon("DP-1", Some((0, 0))),
            mon("b", None),
            mon("a", None),
        ];
        sort_monitors(&mut monitors);
        assert_eq!(names(&monitors), ["DP-1", "DP-2", "HDMI-A-1", "a", "b"]);
    }

    #[test]
    fn sort_handles_empty_and_single_slices() {
        let mut empty: Vec<MonitorInfo> = Vec::new();
        sort_monitors(&mut empty);
        assert_eq!(empty.len(), 0);
        let mut one = vec![mon("DP-1", None)];
        sort_monitors(&mut one);
        assert_eq!(names(&one), ["DP-1"]);
    }

    #[test]
    fn resolve_target_covers_auto_pinned_and_fallback() {
        let monitors = [mon("DP-1", None), mon("eDP-1", None)];
        assert_eq!(resolve_target(None, &monitors), OutputResolution::Auto);
        assert_eq!(resolve_target(None, &[]), OutputResolution::Auto);
        assert_eq!(
            resolve_target(Some("eDP-1"), &monitors),
            OutputResolution::Pinned("eDP-1".into())
        );
        assert_eq!(
            resolve_target(Some("HDMI-A-1"), &monitors),
            OutputResolution::Fallback {
                preferred: "HDMI-A-1".into()
            }
        );
        assert_eq!(
            resolve_target(Some("DP-1"), &[]),
            OutputResolution::Fallback {
                preferred: "DP-1".into()
            }
        );
        // Names are matched exactly, not case-insensitively or by prefix.
        assert_eq!(
            resolve_target(Some("dp-1"), &monitors),
            OutputResolution::Fallback {
                preferred: "dp-1".into()
            }
        );
    }

    #[test]
    fn rebind_decision_table() {
        let pinned = OutputResolution::Pinned("DP-1".into());
        let fallback = OutputResolution::Fallback {
            preferred: "DP-1".into(),
        };
        let cases: [(&OutputResolution, Option<&str>, bool, RebindDecision); 18] = [
            (&OutputResolution::Auto, None, false, RebindDecision::Keep),
            (
                &OutputResolution::Auto,
                None,
                true,
                RebindDecision::Rebind(None),
            ),
            (
                &OutputResolution::Auto,
                Some("DP-1"),
                false,
                RebindDecision::Rebind(None),
            ),
            (
                &OutputResolution::Auto,
                Some("DP-1"),
                true,
                RebindDecision::Rebind(None),
            ),
            (
                &OutputResolution::Auto,
                Some("DP-2"),
                false,
                RebindDecision::Rebind(None),
            ),
            (
                &OutputResolution::Auto,
                Some("DP-2"),
                true,
                RebindDecision::Rebind(None),
            ),
            (
                &pinned,
                None,
                false,
                RebindDecision::Rebind(Some("DP-1".into())),
            ),
            (
                &pinned,
                None,
                true,
                RebindDecision::Rebind(Some("DP-1".into())),
            ),
            (&pinned, Some("DP-1"), false, RebindDecision::Keep),
            (
                &pinned,
                Some("DP-1"),
                true,
                RebindDecision::Rebind(Some("DP-1".into())),
            ),
            (
                &pinned,
                Some("DP-2"),
                false,
                RebindDecision::Rebind(Some("DP-1".into())),
            ),
            (
                &pinned,
                Some("DP-2"),
                true,
                RebindDecision::Rebind(Some("DP-1".into())),
            ),
            (&fallback, None, false, RebindDecision::Keep),
            (&fallback, None, true, RebindDecision::Rebind(None)),
            (
                &fallback,
                Some("DP-1"),
                false,
                RebindDecision::ClearBoundFallback,
            ),
            (&fallback, Some("DP-1"), true, RebindDecision::Rebind(None)),
            (
                &fallback,
                Some("DP-2"),
                false,
                RebindDecision::ClearBoundFallback,
            ),
            (&fallback, Some("DP-2"), true, RebindDecision::Rebind(None)),
        ];
        for (desired, bound, closed, expected) in cases {
            assert_eq!(
                decide_rebind(desired, bound, closed),
                expected,
                "desired={desired:?} bound={bound:?} closed={closed}"
            );
        }
    }

    /// Applies a decision the way the window layer would and returns the new binding.
    fn apply(decision: &RebindDecision, bound: Option<String>) -> Option<String> {
        match decision {
            RebindDecision::Keep => bound,
            RebindDecision::Rebind(target) => target.clone(),
            RebindDecision::ClearBoundFallback => None,
        }
    }

    #[test]
    fn hotplug_sequence_converges_without_rebuild_loops() {
        // Pinned output is bound, then disconnects without the compositor closing the surface.
        let mut bound = Some("DP-1".to_owned());
        let fallback = OutputResolution::Fallback {
            preferred: "DP-1".into(),
        };
        let decision = decide_rebind(&fallback, bound.as_deref(), false);
        assert_eq!(decision, RebindDecision::ClearBoundFallback);
        bound = apply(&decision, bound);
        assert_eq!(bound, None);
        assert_eq!(
            decide_rebind(&fallback, bound.as_deref(), false),
            RebindDecision::Keep
        );

        // The output reconnects: rebind once, then stay put.
        let pinned = OutputResolution::Pinned("DP-1".into());
        let decision = decide_rebind(&pinned, bound.as_deref(), false);
        assert_eq!(decision, RebindDecision::Rebind(Some("DP-1".into())));
        bound = apply(&decision, bound);
        assert_eq!(bound.as_deref(), Some("DP-1"));
        assert_eq!(
            decide_rebind(&pinned, bound.as_deref(), false),
            RebindDecision::Keep
        );

        // The compositor closes the surface on removal: one rebind to the default, then stay.
        let decision = decide_rebind(&fallback, bound.as_deref(), true);
        assert_eq!(decision, RebindDecision::Rebind(None));
        bound = apply(&decision, bound);
        assert_eq!(
            decide_rebind(&fallback, bound.as_deref(), false),
            RebindDecision::Keep
        );
    }

    #[test]
    fn every_decision_converges_to_keep_after_one_application() {
        let desired_states = [
            OutputResolution::Auto,
            OutputResolution::Pinned("DP-1".into()),
            OutputResolution::Fallback {
                preferred: "DP-1".into(),
            },
        ];
        for desired in &desired_states {
            for bound in [None, Some("DP-1"), Some("DP-2")] {
                for closed in [false, true] {
                    let decision = decide_rebind(desired, bound, closed);
                    let next = apply(&decision, bound.map(str::to_owned));
                    // A rebuilt surface is open again, so `closed` resets to false.
                    assert_eq!(
                        decide_rebind(desired, next.as_deref(), false),
                        RebindDecision::Keep,
                        "desired={desired:?} bound={bound:?} closed={closed}"
                    );
                }
            }
        }
    }

    #[test]
    fn cycle_requires_at_least_two_monitors() {
        assert_eq!(cycle_next_monitor(None, None, &[]), None);
        assert_eq!(cycle_next_monitor(Some("DP-1"), Some("DP-1"), &[]), None);
        assert_eq!(
            cycle_next_monitor(Some("DP-1"), None, &[mon("DP-1", None)]),
            None
        );
    }

    #[test]
    fn cycle_advances_from_pinned_preference_and_wraps() {
        let monitors = [mon("A", None), mon("B", None), mon("C", None)];
        assert_eq!(
            cycle_next_monitor(Some("A"), None, &monitors).as_deref(),
            Some("B")
        );
        assert_eq!(
            cycle_next_monitor(Some("B"), None, &monitors).as_deref(),
            Some("C")
        );
        assert_eq!(
            cycle_next_monitor(Some("C"), None, &monitors).as_deref(),
            Some("A")
        );
        let pair = [mon("A", None), mon("B", None)];
        assert_eq!(
            cycle_next_monitor(Some("B"), None, &pair).as_deref(),
            Some("A")
        );
        assert_eq!(
            cycle_next_monitor(Some("A"), None, &pair).as_deref(),
            Some("B")
        );
    }

    #[test]
    fn cycle_prefers_pinned_over_active_output() {
        let monitors = [mon("A", None), mon("B", None), mon("C", None)];
        assert_eq!(
            cycle_next_monitor(Some("A"), Some("C"), &monitors).as_deref(),
            Some("B")
        );
    }

    #[test]
    fn cycle_from_auto_uses_active_output_or_first() {
        let monitors = [mon("A", None), mon("B", None), mon("C", None)];
        assert_eq!(
            cycle_next_monitor(None, Some("B"), &monitors).as_deref(),
            Some("C")
        );
        assert_eq!(
            cycle_next_monitor(None, Some("C"), &monitors).as_deref(),
            Some("A")
        );
        assert_eq!(
            cycle_next_monitor(None, None, &monitors).as_deref(),
            Some("A")
        );
        assert_eq!(
            cycle_next_monitor(None, Some("gone"), &monitors).as_deref(),
            Some("A")
        );
    }

    #[test]
    fn cycle_from_fallback_uses_active_output_or_first() {
        let monitors = [mon("A", None), mon("B", None), mon("C", None)];
        assert_eq!(
            cycle_next_monitor(Some("gone"), Some("A"), &monitors).as_deref(),
            Some("B")
        );
        assert_eq!(
            cycle_next_monitor(Some("gone"), None, &monitors).as_deref(),
            Some("A")
        );
        assert_eq!(
            cycle_next_monitor(Some("gone"), Some("also-gone"), &monitors).as_deref(),
            Some("A")
        );
    }

    fn sized(name: &str, size: Option<(i32, i32)>, model: Option<&str>) -> MonitorInfo {
        MonitorInfo {
            logical_size: size,
            model: model.map(str::to_owned),
            ..mon(name, None)
        }
    }

    #[test]
    fn label_shows_logical_size_with_multiplication_sign() {
        assert_eq!(
            format_menu_label(&sized("DP-1", Some((2560, 1440)), None)),
            "DP-1 (2560\u{d7}1440)"
        );
        assert_eq!(
            format_menu_label(&sized("DP-1", Some((2560, 1440)), None)),
            "DP-1 (2560×1440)"
        );
    }

    #[test]
    fn label_without_size_is_the_name() {
        assert_eq!(format_menu_label(&sized("eDP-1", None, None)), "eDP-1");
        assert_eq!(
            format_menu_label(&sized("eDP-1", None, Some("LQ156"))),
            "eDP-1 \u{b7} LQ156"
        );
    }

    #[test]
    fn label_appends_short_models_only() {
        assert_eq!(
            format_menu_label(&sized("DP-1", Some((1920, 1080)), Some("U2723"))),
            "DP-1 (1920×1080) · U2723"
        );
        // Exactly 32 characters is kept.
        let at_limit = sized("DP-1", Some((1920, 1080)), Some("ABCDEFGHIJKLM"));
        assert_eq!(format_menu_label(&at_limit).chars().count(), 32);
        assert!(format_menu_label(&at_limit).ends_with("ABCDEFGHIJKLM"));
        // One character more is dropped.
        let over = sized("DP-1", Some((1920, 1080)), Some("ABCDEFGHIJKLMN"));
        assert_eq!(format_menu_label(&over), "DP-1 (1920×1080)");
    }

    #[test]
    fn label_omits_long_redundant_blank_or_control_models() {
        let long = "DELL UltraSharp U2723QE 27 Inch 4K USB-C Hub Monitor";
        assert_eq!(
            format_menu_label(&sized("DP-1", Some((3840, 2160)), Some(long))),
            "DP-1 (3840×2160)"
        );
        assert_eq!(
            format_menu_label(&sized("DP-1", Some((3840, 2160)), Some("DP-1"))),
            "DP-1 (3840×2160)"
        );
        assert_eq!(
            format_menu_label(&sized("DP-1", Some((3840, 2160)), Some("   "))),
            "DP-1 (3840×2160)"
        );
        assert_eq!(
            format_menu_label(&sized("DP-1", Some((3840, 2160)), Some("A\nB"))),
            "DP-1 (3840×2160)"
        );
        assert_eq!(
            format_menu_label(&sized("DP-1", Some((3840, 2160)), Some(""))),
            "DP-1 (3840×2160)"
        );
    }

    #[test]
    fn label_counts_characters_not_bytes() {
        // 10 three-byte characters: 30 bytes, but the whole label is 29 characters.
        let model = "モニターモニターモニ";
        assert_eq!(model.chars().count(), 10);
        let label = format_menu_label(&sized("DP-1", Some((1920, 1080)), Some(model)));
        assert_eq!(label, format!("DP-1 (1920×1080) · {model}"));
        assert!(label.chars().count() <= 32 && label.len() > 32);
    }

    #[test]
    fn list_line_has_name_geometry_scale_and_label() {
        let mut info = sized("DP-1", Some((2560, 1440)), Some("U2723"));
        info.logical_position = Some((0, 0));
        assert_eq!(format_monitor_line(&info), "DP-1\t2560x1440+0+0\t1x\tU2723");
        info.logical_position = Some((-1920, 0));
        info.scale_factor = 2;
        assert_eq!(
            format_monitor_line(&info),
            "DP-1\t2560x1440-1920+0\t2x\tU2723"
        );
        info.logical_position = Some((1920, -200));
        assert_eq!(
            format_monitor_line(&info),
            "DP-1\t2560x1440+1920-200\t2x\tU2723"
        );
    }

    #[test]
    fn list_line_without_position_or_size() {
        let no_position = sized("eDP-1", Some((1707, 1067)), None);
        assert_eq!(format_monitor_line(&no_position), "eDP-1\t1707x1067\t1x");
        let mut no_size = mon("HDMI-A-1", Some((10, 20)));
        no_size.scale_factor = 3;
        assert_eq!(format_monitor_line(&no_size), "HDMI-A-1\t-\t3x");
    }

    #[test]
    fn list_line_label_prefers_model_then_description() {
        let mut info = sized("DP-1", None, Some("  U2723  "));
        info.description = Some("Dell - U2723 - DP-1".into());
        assert_eq!(format_monitor_line(&info), "DP-1\t-\t1x\tU2723");
        info.model = Some("   ".into());
        assert_eq!(
            format_monitor_line(&info),
            "DP-1\t-\t1x\tDell - U2723 - DP-1"
        );
        info.model = None;
        info.description = Some("  Dell  ".into());
        assert_eq!(format_monitor_line(&info), "DP-1\t-\t1x\tDell");
        info.description = Some("  ".into());
        assert_eq!(format_monitor_line(&info), "DP-1\t-\t1x");
        info.description = None;
        assert_eq!(format_monitor_line(&info), "DP-1\t-\t1x");
    }

    #[test]
    fn monitor_info_serializes_with_camel_case_keys() {
        let mut info = sized("DP-1", Some((2560, 1440)), Some("U2723"));
        info.logical_position = Some((10, -20));
        info.scale_factor = 2;
        let value = serde_json::to_value(&info).unwrap_or_default();
        assert_eq!(value["name"], "DP-1");
        assert_eq!(value["logicalPosition"], serde_json::json!([10, -20]));
        assert_eq!(value["logicalSize"], serde_json::json!([2560, 1440]));
        assert_eq!(value["scaleFactor"], 2);
        assert!(value["description"].is_null());
    }
}
