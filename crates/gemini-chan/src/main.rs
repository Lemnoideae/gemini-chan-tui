//! CLI for the Rust companion.
mod hook;
mod install;
mod overlay;
mod statusline;
mod tui;

use gc_core::paths::Paths;
use gc_frames::extract::{
    DEFAULT_FPS, DEFAULT_WIDTH, ExtractOptions, ExtractStatus, extract_webm_frames,
};

#[derive(Debug, PartialEq, Eq)]
struct Options {
    fps: u32,
    width: u32,
    force: bool,
}
fn positive_int(value: &str) -> Option<u32> {
    let rest = value.trim_start_matches(gc_core::js::is_whitespace);
    let (negative, rest) = if let Some(s) = rest.strip_prefix('-') {
        (true, s)
    } else {
        (false, rest.strip_prefix('+').unwrap_or(rest))
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if negative || digits.is_empty() {
        return None;
    }
    digits.parse::<u32>().ok().filter(|n| *n > 0)
}
fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut result = Options {
        fps: DEFAULT_FPS,
        width: DEFAULT_WIDTH,
        force: false,
    };
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--force" {
            result.force = true;
            i += 1;
            continue;
        }
        let (flag, value) = if let Some(v) = arg.strip_prefix("--fps=") {
            ("--fps", v)
        } else if let Some(v) = arg.strip_prefix("--size=") {
            ("--size", v)
        } else if (arg == "--fps" || arg == "--size")
            && args.get(i + 1).is_some_and(|v| !v.is_empty())
        {
            i += 1;
            (arg.as_str(), args[i].as_str())
        } else {
            return Err(format!("Unknown option: {arg}"));
        };
        let n = positive_int(value).ok_or_else(|| format!("Invalid value for {flag}: {value}"))?;
        if flag == "--fps" {
            result.fps = n;
        } else {
            result.width = n;
        }
        i += 1;
    }
    Ok(result)
}
fn run(args: &[String]) -> i32 {
    let opts = match parse_args(args) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let Some(paths) = Paths::from_env() else {
        eprintln!("Could not determine home directory");
        return 1;
    };
    let options = ExtractOptions {
        plugin_dir: &paths.plugin_dir,
        cache_dir: &paths.frame_cache_dir,
        skin_packs_dir: &paths.skin_packs_dir,
        fps: opts.fps,
        width: opts.width,
        height: None,
        force: opts.force,
    };
    let fps = gc_core::json::to_js_string(&serde_json::json!(opts.fps));
    let size = gc_core::json::to_js_string(&serde_json::json!(opts.width));
    let result = extract_webm_frames(&options, |index, total, id, frames| {
        println!("[{index}/{total}] {id}: {frames} frames ({fps}fps)");
    });
    let result = match result {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let count = |status| result.iter().filter(|r| r.status == status).count();
    println!(
        "Done. fps={fps}, size={size}, extracted={}, cached={}, missing={}, dir={}",
        count(ExtractStatus::Extracted),
        count(ExtractStatus::Cached),
        count(ExtractStatus::MissingWebm),
        paths.frame_cache_dir.display()
    );
    0
}
const HELP: &str = "gemini-chan — companion for the gemini-chan Antigravity pet

Usage:
  gemini-chan <command> [options]

Commands:
  tui             Run the terminal UI
  overlay         Run the Wayland overlay
  hook            Handle an Antigravity hook event
  statusline      Bridge CLI telemetry for the status line
  install-hook    Register the user hook
  uninstall-hook  Remove the user hook
  extract-frames  Extract WebM frames into the cache

Options:
  -h, --help      Show this help
  --version       Show the version

Links named gemini-chan-tui and gemini-chan-overlay run tui and overlay.
";

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let program = std::env::args_os().next();
    if overlay::invoked_as_overlay(program.as_deref()) {
        std::process::exit(overlay::run(&args));
    }
    if tui::invoked_as_tui(program.as_deref()) {
        std::process::exit(tui::run(&args));
    }
    match args.first().map(String::as_str) {
        None | Some("--version") => {
            println!("gemini-chan {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("-h" | "--help") => {
            print!("{HELP}");
            Ok(())
        }
        Some("extract-frames") => std::process::exit(run(&args[1..])),
        Some("tui") => std::process::exit(tui::run(&args[1..])),
        Some("overlay") => std::process::exit(overlay::run(&args[1..])),
        Some("hook") => std::process::exit(hook::run(&args[1..])),
        Some("statusline") => std::process::exit(statusline::run(&args[1..])),
        Some("install-hook") => std::process::exit(install::install(&args[1..])),
        Some("uninstall-hook") => std::process::exit(install::uninstall(&args[1..])),
        Some(other) => anyhow::bail!("unknown command: {other}"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|x| (*x).into()).collect()
    }
    #[test]
    fn parse_integer_prefixes() {
        for (value, expected) in [
            ("12abc", Some(12)),
            (" 7", Some(7)),
            ("+3", Some(3)),
            ("-1", None),
            ("0", None),
            ("0x10", None),
            ("1e3", Some(1)),
            ("", None),
            ("999999999999999999999999999", None),
            ("0003", Some(3)),
            ("\u{feff}8", Some(8)),
            ("\u{85}8", None),
        ] {
            assert_eq!(positive_int(value), expected, "{value:?}");
        }
    }
    #[test]
    fn command_options_match_missing_and_invalid_errors() {
        assert_eq!(
            parse_args(&args(&["--fps"])),
            Err("Unknown option: --fps".into())
        );
        assert_eq!(
            parse_args(&args(&["--fps", ""])),
            Err("Unknown option: --fps".into())
        );
        assert_eq!(
            parse_args(&args(&["--fps="])),
            Err("Invalid value for --fps: ".into())
        );
        assert_eq!(
            parse_args(&args(&["--fps=0x10"])),
            Err("Invalid value for --fps: 0x10".into())
        );
        assert_eq!(
            parse_args(&args(&["--force", "--fps", "12abc", "--size=+3"])),
            Ok(Options {
                fps: 12,
                width: 3,
                force: true
            })
        );
    }
}
