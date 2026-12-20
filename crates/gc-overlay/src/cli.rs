//! Overlay command-line parsing.

use gc_engine::engine::controls::{API_PERIODS, API_PROVIDERS};
use serde_json::{Map, Value, json};

/// Text displayed by the legacy overlay launcher.
pub const HELP: &str = "gemini-chan-overlay — Wayland floating companion\n\nUsage: gemini-chan-overlay [options]\n  --size <120..480>          Sprite size in pixels\n  --anchor <bottom-right|bottom-left|top-right|top-left>\n  --margin-x <px> --margin-y <px>  Distance from anchored edges\n  --layer <top|overlay>      Wayland layer\n  --shadow <off|soft|medium|strong>  Drop shadow strength (default: medium)\n  --quality <standard|hq>    Frame quality: 392x252 or 560x360 (default: standard)\n  --no-bubble --no-ctx --no-quota  Hide overlay components\n  --api-provider <auto|gemini|claude> --api-period <weekly|5h>  API estimate\n  --character <auto|gemini|claude>  Companion for this session (default: auto)\n  --ctx-ring <always|click|hidden>  Context ring display mode\n  --quota-ring <always|click|hidden>  Quota ring display mode\n  --always-show              Show even when Antigravity is absent\n  --lang <ko|en|ja|zh|zh-TW> --name <name>\n  --skin <auto|default|id>  Select outfit for this session\n  --menu-mode <catcher|focus-grab>  Context menu dismissal (default: catcher)\n  --toggle | --show | --hide | --quit  Control the running overlay\n  -h, --help                 Show this help\n\nTray: click to show/hide; right-click for the full settings menu.\nMouse: left-click character to pet, CTX/Quota to toggle details, bubble to pop.\nDrag character or rings independently. Middle-click: feed character, toggle\nbubble or CTX readout, refresh Quota. Scroll: resize character or cycle Quota.\nRight-click character or rings for the menu.\nTip: bind gemini-chan-overlay --toggle to a COSMIC global shortcut.";

/// Remote operation requested by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remote {
    /// Toggle visibility.
    Toggle,
    /// Show the overlay.
    Show,
    /// Hide the overlay.
    Hide,
    /// Stop the overlay.
    Quit,
}

impl Remote {
    /// Lowercase command name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Show => "show",
            Self::Hide => "hide",
            Self::Quit => "quit",
        }
    }
}

/// How the context menu detects outside clicks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MenuMode {
    /// A transparent full-screen surface under the popups (safe on COSMIC).
    #[default]
    Catcher,
    /// `xdg_popup.grab` plus keyboard focus tracking.
    FocusGrab,
}

impl MenuMode {
    /// Parse a `--menu-mode` value.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "catcher" => Some(Self::Catcher),
            "focus-grab" => Some(Self::FocusGrab),
            _ => None,
        }
    }
}

/// Parsed command line.
#[derive(Debug, Default)]
pub struct Options {
    /// Whether help was requested.
    pub help: bool,
    /// A remote operation, if supplied.
    pub remote: Option<Remote>,
    /// Session-only overlay and language overrides.
    pub overrides: Map<String, Value>,
    /// Session-only skin selection.
    pub skin: Option<String>,
    /// Context-menu dismissal strategy.
    pub menu_mode: MenuMode,
}

/// Parse arguments with an injectable discovered-skin predicate.
///
/// # Errors
/// Returns the legacy error message for an invalid argument.
#[expect(
    clippy::too_many_lines,
    reason = "ordered rules mirror the legacy command line parser"
)]
pub fn parse(args: &[String], skin_exists: impl Fn(&str) -> bool) -> Result<Options, String> {
    let mut result = Options::default();
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--help" || arg == "-h" {
            result.help = true;
            return Ok(result);
        }
        let remote = match arg {
            "--toggle" => Some(Remote::Toggle),
            "--show" => Some(Remote::Show),
            "--hide" => Some(Remote::Hide),
            "--quit" => Some(Remote::Quit),
            _ => None,
        };
        if let Some(cmd) = remote {
            if result.remote.replace(cmd).is_some() {
                return Err("Choose one remote command".into());
            }
            i += 1;
            continue;
        }
        let (key, val) = match arg {
            "--always-show" => ("alwaysShow", json!(true)),
            "--no-bubble" => ("showBubble", json!(false)),
            "--no-ctx" => {
                result
                    .overrides
                    .insert("ctxRingDisplay".into(), json!("hidden"));
                ("showCtx", json!(false))
            }
            "--no-quota" => {
                result
                    .overrides
                    .insert("quotaRingDisplay".into(), json!("hidden"));
                ("showQuota", json!(false))
            }
            _ => ("", Value::Null),
        };
        if !key.is_empty() {
            result.overrides.insert(key.into(), val);
            i += 1;
            continue;
        }
        if ![
            "--size",
            "--anchor",
            "--margin-x",
            "--margin-y",
            "--layer",
            "--shadow",
            "--lang",
            "--name",
            "--skin",
            "--ctx-ring",
            "--quota-ring",
            "--menu-mode",
            "--quality",
            "--api-provider",
            "--api-period",
            "--character",
        ]
        .contains(&arg)
            || i + 1 >= args.len()
        {
            return Err(format!("Invalid option: {arg}"));
        }
        i += 1;
        let v = &args[i];
        match arg {
            "--size" | "--margin-x" | "--margin-y" => {
                let digits = if arg == "--size" {
                    v.as_str()
                } else {
                    v.strip_prefix('-').unwrap_or(v)
                };
                let significant = digits.trim_start_matches('0');
                let n = if significant.is_empty() {
                    Some(0)
                } else {
                    significant.parse::<i64>().ok()
                }
                .filter(|n| *n <= 9_007_199_254_740_991)
                .map(|n| if v.starts_with('-') { -n } else { n });
                if digits.is_empty()
                    || !digits.bytes().all(|c| c.is_ascii_digit())
                    || n.is_none()
                    || (arg == "--size" && !n.is_some_and(|n| (120..=480).contains(&n)))
                {
                    return Err(format!("Invalid value for {arg}"));
                }
                let key = match arg {
                    "--size" => "size",
                    "--margin-x" => "marginX",
                    _ => "marginY",
                };
                result.overrides.insert(key.into(), json!(n));
            }
            "--anchor" | "--layer" | "--shadow" | "--lang" => {
                let (key, valid, error): (&str, &[&str], &str) = match arg {
                    "--anchor" => (
                        "anchor",
                        &["bottom-right", "bottom-left", "top-right", "top-left"],
                        "Invalid anchor",
                    ),
                    "--layer" => ("layer", &["top", "overlay"], "Invalid layer"),
                    "--shadow" => (
                        "shadow",
                        &["off", "soft", "medium", "strong"],
                        "Invalid shadow",
                    ),
                    _ => (
                        "language",
                        &["ko", "en", "ja", "zh", "zh-TW"],
                        "Invalid language",
                    ),
                };
                if !valid.contains(&v.as_str()) {
                    return Err(error.into());
                }
                result.overrides.insert(key.into(), json!(v));
            }
            "--ctx-ring" | "--quota-ring" => {
                if !["always", "click", "hidden"].contains(&v.as_str()) {
                    return Err(format!("Invalid option: {arg}"));
                }
                let (mode, show) = if arg == "--ctx-ring" {
                    ("ctxRingDisplay", "showCtx")
                } else {
                    ("quotaRingDisplay", "showQuota")
                };
                result.overrides.insert(mode.into(), json!(v));
                result.overrides.insert(show.into(), json!(v != "hidden"));
            }
            "--character" => {
                if !["auto", "gemini", "claude"].contains(&v.as_str()) {
                    return Err(format!("Invalid option: {arg}"));
                }
                result.overrides.insert("characterMode".into(), json!(v));
            }
            "--api-provider" | "--api-period" => {
                let (key, choices): (&str, &[&str]) = if arg == "--api-provider" {
                    ("apiProvider", &API_PROVIDERS)
                } else {
                    ("apiPeriod", &API_PERIODS)
                };
                if !choices.contains(&v.as_str()) {
                    return Err(format!("Invalid option: {arg}"));
                }
                result.overrides.insert(key.into(), json!(v));
            }
            "--quality" => {
                if !["standard", "hq"].contains(&v.as_str()) {
                    return Err(format!("Invalid option: {arg}"));
                }
                result.overrides.insert("frameQuality".into(), json!(v));
            }
            "--menu-mode" => {
                result.menu_mode =
                    MenuMode::parse(v).ok_or_else(|| format!("Invalid option: {arg}"))?;
            }
            "--skin" => {
                let mut chars = v.bytes();
                let valid = v.len() <= 40
                    && chars
                        .next()
                        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                    && chars.all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-'
                    });
                if !valid || (v != "auto" && v != "default" && !skin_exists(v)) {
                    return Err("Invalid skin".into());
                }
                result.skin = Some(v.clone());
            }
            _ => {
                result.overrides.insert("playerName".into(), json!(v));
            }
        }
        i += 1;
    }
    Ok(result)
}

/// Process exit status for a parser error.
#[must_use]
pub fn error_exit_code(message: &str) -> i32 {
    if message.contains("Invalid skin") || message.contains("Invalid option") {
        2
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::{MenuMode, error_exit_code, parse};
    use serde_json::json;

    fn run(args: &[&str]) -> Result<MenuMode, String> {
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        parse(&args, |_| false).map(|options| options.menu_mode)
    }

    #[test]
    fn menu_mode_defaults_to_catcher_and_rejects_unknown_values() {
        assert_eq!(run(&[]), Ok(MenuMode::Catcher));
        assert_eq!(run(&["--menu-mode", "focus-grab"]), Ok(MenuMode::FocusGrab));
        assert_eq!(run(&["--menu-mode", "catcher"]), Ok(MenuMode::Catcher));
        assert!(run(&["--menu-mode", "grab"]).is_err());
        assert!(run(&["--menu-mode"]).is_err());
    }

    fn quality(args: &[&str]) -> Result<Option<serde_json::Value>, String> {
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        parse(&args, |_| false).map(|options| options.overrides.get("frameQuality").cloned())
    }

    #[test]
    fn quality_is_a_session_override_and_rejects_unknown_values() {
        assert_eq!(quality(&[]), Ok(None));
        assert_eq!(
            quality(&["--quality", "standard"]),
            Ok(Some(json!("standard")))
        );
        assert_eq!(quality(&["--quality", "hq"]), Ok(Some(json!("hq"))));
        for args in [
            &["--quality", "ultra"][..],
            &["--quality", "HQ"],
            &["--quality"],
        ] {
            let error = quality(args).err().unwrap_or_default();
            assert_eq!(error, "Invalid option: --quality", "{args:?}");
            assert_eq!(error_exit_code(&error), 2);
        }
    }

    #[test]
    fn api_options_are_session_overrides_and_reject_unknown_values() {
        let run = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
            parse(&args, |_| false).map(|options| options.overrides)
        };
        let overrides =
            run(&["--api-provider", "claude", "--api-period", "5h"]).unwrap_or_default();
        assert_eq!(overrides.get("apiProvider"), Some(&json!("claude")));
        assert_eq!(overrides.get("apiPeriod"), Some(&json!("5h")));
        for args in [["--api-provider", "gpt"], ["--api-period", "daily"]] {
            assert!(run(&args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn character_option_should_override_for_the_session_only_when_valid() {
        let run = |value: &str| {
            let args = ["--character".to_owned(), value.to_owned()];
            parse(&args, |_| false).map(|options| options.overrides)
        };
        let overrides = run("claude").unwrap_or_default();
        assert_eq!(overrides.get("characterMode"), Some(&json!("claude")));
        assert!(run("gpt").is_err());
    }
}
