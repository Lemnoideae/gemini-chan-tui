//! `gemini-chan tui`: the command line of `bin/gemini-chan-tui.mjs`.

use std::{ffi::OsStr, path::Path};

use gc_core::paths::Paths;
use gc_engine::engine::controls::{API_PERIODS, API_PROVIDERS};
use gc_frames::{
    extract::{DEFAULT_FPS, DEFAULT_WIDTH, ExtractOptions, ExtractScope, extract_webm_frames},
    skins::discover_skin_packs,
};
use gc_tui::{
    runner::{TuiRunOptions, run_tui},
    sprite_geometry::normalize_scale,
};

const HELP: &str = r#"gemini-chan-tui — Terminal UI companion for gemini-chan-antigravity-pet

Usage:
  gemini-chan-tui [options]

Options:
  --renderer <auto|kitty|halfblock>  Select sprite renderer (default: auto)
  --scale <auto|1x–6x>              Set sprite scale for this session (1–6 accepted)
  --lang <ko|en|ja|zh|zh-TW>               Select UI & quote language (default: ko)
  --character <auto|gemini|claude>   Companion for this session (default: auto)
  --name <name>                      Set/clear player name ("" to clear)
  --skin <auto|default|id>           Select outfit for this session
  --api-provider <auto|gemini|claude> API estimate provider for this session
  --api-period <weekly|5h>           API estimate period for this session
  --no-mouse                         Disable mouse reporting for this session
  --mouse                            Enable mouse reporting for this session
  --always-show                      Show character even without Antigravity
  --install-hook                     Install user hook and exit
  --uninstall-hook                   Remove user hook and exit
  --extract-frames                   Extract/refresh 24fps WebM frames and exit
  -h, --help                         Show this help

Keybindings inside TUI:
  Alt+A      Toggle Kitty Graphics / Unicode Truecolor half-block
  s / 0–6    Cycle scale / select fit or 1x–6x (cropped)
  h          Toggle character visibility
  p / Space  Pet the companion
  t          Poke while working
  f          Feed tokens snack
  w / e      Switch toy / play with toy
  u / g      Cycle Quota pool / refresh Quota
  c          Switch character: auto, Gemini-chan, Claude-chan
  v / k      Switch API estimate period / provider
  m          Open pose picker (hjkl move, i/a search)
  ] / [      Pin next / previous pose
  a          Resume Auto mode
  n          Set player name
  l          Cycle language (KO / EN / JA / ZH / ZH-TW)
  o / O      Cycle outfit
  b          Toggle speech bubbles
  x          Toggle mouse (drag to copy)
  ?          Toggle help overlay
  q / Ctrl+C Quit
"#;

#[derive(Debug, Default, PartialEq, Eq)]
struct Command {
    options: TuiRunOptions,
    help: bool,
    extract: bool,
    hook: Option<bool>,
}

fn valid_scale(value: &str) -> bool {
    let value = value
        .trim_matches(gc_core::js::is_whitespace)
        .to_ascii_lowercase();
    matches!(
        value.strip_suffix('x').unwrap_or(&value),
        "1" | "2" | "3" | "4" | "5" | "6"
    ) || value == "auto"
}

fn renderer(value: &str) -> Option<String> {
    (value != "auto").then(|| value.to_owned())
}

fn parse(args: &[String], skin_exists: impl Fn(&str) -> bool) -> Result<Command, String> {
    let mut command = Command::default();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) => (flag, Some(value)),
            None => (arg.as_str(), None),
        };
        let unknown = || format!("Unknown option: {arg}");
        let options = &mut command.options;
        match (flag, inline) {
            ("-h" | "--help", None) => {
                command.help = true;
                return Ok(command);
            }
            ("--mouse" | "--no-mouse", None) => options.mouse = Some(flag == "--mouse"),
            ("--always-show", None) => options.always_show = true,
            ("--install-hook" | "--uninstall-hook", None) => {
                command.hook = Some(flag == "--install-hook");
            }
            ("--extract-frames", None) => command.extract = true,
            ("--renderer" | "--lang", _) => {
                let value = match inline {
                    Some(value) => value,
                    None => rest.next().filter(|v| !v.is_empty()).ok_or_else(unknown)?,
                };
                if flag == "--lang" {
                    options.language = Some(value.to_owned());
                } else {
                    options.renderer = renderer(value);
                }
            }
            ("--name", _) => {
                let value = match inline {
                    Some(value) => value,
                    None => rest.next().ok_or_else(unknown)?,
                };
                options.player_name = Some(value.to_owned());
            }
            ("--scale", _) => {
                let value = inline.or_else(|| rest.next().map(String::as_str));
                let value = value.unwrap_or_default();
                if !valid_scale(value) {
                    return Err(format!("Invalid value for --scale: {value}"));
                }
                options.scale = Some(normalize_scale(value).as_str().to_owned());
            }
            ("--api-provider" | "--api-period", _) => {
                let value = inline.or_else(|| rest.next().map(String::as_str));
                let value = value.unwrap_or_default();
                let (choices, target): (&[&str], _) = if flag == "--api-provider" {
                    (&API_PROVIDERS, &mut options.api_provider)
                } else {
                    (&API_PERIODS, &mut options.api_period)
                };
                if !choices.contains(&value) {
                    return Err(format!("Invalid value for {flag}: {value}"));
                }
                *target = Some(value.to_owned());
            }
            ("--character", _) => {
                let value = inline.or_else(|| rest.next().map(String::as_str));
                let value = value.unwrap_or_default();
                if !["auto", "gemini", "claude"].contains(&value) {
                    return Err(format!("Invalid value for --character: {value}"));
                }
                options.character = Some(value.to_owned());
            }
            ("--skin", _) => {
                let value = inline.or_else(|| rest.next().map(String::as_str));
                let value = value.unwrap_or_default();
                if !(value == "auto" || value == "default" || skin_exists(value)) {
                    return Err(format!("Invalid value for --skin: {value}"));
                }
                options.skin = Some(value.to_owned());
            }
            _ => return Err(unknown()),
        }
    }
    Ok(command)
}

/// Whether an installed or bundled skin pack has this id.
fn skin_exists(id: &str) -> bool {
    Paths::from_env().is_some_and(|paths| {
        let bundled = paths.plugin_dir.join("assets/skins");
        discover_skin_packs(&[&bundled, &paths.skin_packs_dir])
            .iter()
            .any(|pack| pack.id == id)
    })
}

fn extract() -> i32 {
    let Some(paths) = Paths::from_env() else {
        eprintln!("Could not determine home directory");
        return 1;
    };
    let options = ExtractOptions {
        plugin_dir: &paths.plugin_dir,
        cache_dir: &paths.frame_cache_dir,
        skin_packs_dir: &paths.skin_packs_dir,
        fps: DEFAULT_FPS,
        width: DEFAULT_WIDTH,
        height: None,
        force: true,
        scope: ExtractScope::All,
    };
    let result = extract_webm_frames(&options, |index, total, id, frames| {
        println!("[{index}/{total}] {id}: {frames} frames");
    });
    match result {
        Ok(results) => {
            println!(
                "Extracted {} actions into {}",
                results.len(),
                paths.frame_cache_dir.display()
            );
            0
        }
        Err(error) => {
            eprintln!("{error}");
            1
        }
    }
}

/// Whether the program was started through a link named `gemini-chan-tui`.
pub fn invoked_as_tui(program: Option<&OsStr>) -> bool {
    program
        .and_then(|program| Path::new(program).file_name())
        .is_some_and(|name| name == "gemini-chan-tui")
}

/// Runs `tui` and returns the process exit code.
pub fn run(args: &[String]) -> i32 {
    let command = match parse(args, skin_exists) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("{error}");
            return 2;
        }
    };
    if command.help {
        print!("{HELP}");
        return 0;
    }
    match command.hook {
        Some(true) => return crate::install::install(&[]),
        Some(false) => return crate::install::uninstall(&[]),
        None => {}
    }
    if command.extract {
        return extract();
    }
    crate::install::migrate_legacy_if_needed();
    match run_tui(command.options) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error:#}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invoked_as_tui_should_match_the_link_name_only() {
        for (program, expected) in [
            (Some("gemini-chan-tui"), true),
            (Some("/usr/local/bin/gemini-chan-tui"), true),
            (Some("gemini-chan"), false),
            (Some("gemini-chan-overlay"), false),
            (None, false),
        ] {
            assert_eq!(
                invoked_as_tui(program.map(OsStr::new)),
                expected,
                "{program:?}"
            );
        }
    }

    #[test]
    fn api_options_should_accept_both_forms_and_reject_unknown_values() {
        let run = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
            parse(&args, |_| false).map(|command| command.options)
        };
        let options = run(&["--api-provider=claude", "--api-period", "5h"]).unwrap_or_default();
        assert_eq!(options.api_provider.as_deref(), Some("claude"));
        assert_eq!(options.api_period.as_deref(), Some("5h"));
        assert!(run(&["--api-provider", "gpt"]).is_err());
        assert!(run(&["--api-period"]).is_err());
    }
}
