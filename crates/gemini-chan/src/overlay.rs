//! `gemini-chan overlay` and the `gemini-chan-overlay` link to the binary.
use std::{ffi::OsStr, path::Path};

use gc_core::paths::Paths;
use gc_engine::engine::paths::CompanionPaths;
use gc_frames::skins::discover_skin_packs;
use gc_overlay::{
    app::{self, AppConfig},
    cli, monitor, pid, signals,
    wayland::WaylandClient,
};
use serde_json::Value;

/// Whether the program was started through a link named `gemini-chan-overlay`.
pub fn invoked_as_overlay(program: Option<&OsStr>) -> bool {
    program
        .and_then(|program| Path::new(program).file_name())
        .is_some_and(|name| name == "gemini-chan-overlay")
}

pub fn run(args: &[String]) -> i32 {
    let paths = Paths::from_env();
    let parsed = cli::parse(args, |id| {
        paths.as_ref().is_some_and(|paths| {
            let bundled = paths.plugin_dir.join("assets/skins");
            discover_skin_packs(&[&bundled, &paths.skin_packs_dir])
                .iter()
                .any(|pack| pack.id == id)
        })
    });
    let options = match parsed {
        Ok(options) => options,
        Err(message) => {
            eprintln!("{message}");
            return cli::error_exit_code(&message);
        }
    };
    if options.help {
        println!("{}", cli::HELP);
        return 0;
    }
    // Read-only: needs neither the PID lock nor a surface.
    if options.list_monitors {
        if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|s| s.is_empty()) {
            eprintln!("WAYLAND_DISPLAY is not set; a Wayland session is required");
            return 1;
        }
        return match WaylandClient::list_outputs() {
            Ok(monitors) => {
                for info in &monitors {
                    println!("{}", monitor::format_monitor_line(info));
                }
                0
            }
            Err(error) => {
                eprintln!("{error}");
                1
            }
        };
    }
    let Some(paths) = paths else {
        eprintln!("Could not determine home directory");
        return 1;
    };
    if let Some(remote) = options.remote {
        return match signals::request(
            &paths.overlay_pid_path,
            &paths.runtime_dir.join("overlay-signal.json"),
            remote,
        ) {
            Ok(message) => {
                println!("{message}");
                0
            }
            Err(error) => {
                eprintln!("{error}");
                1
            }
        };
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_none_or(|s| s.is_empty()) {
        eprintln!("WAYLAND_DISPLAY is not set; a Wayland session is required");
        return 1;
    }
    let current = pid::read_overlay_pid(&paths.overlay_pid_path);
    if pid::is_pid_alive(current) {
        eprintln!("Overlay already running (PID {current})");
        return 1;
    }
    // Checked before the PID file exists, so a failed start leaves nothing behind.
    if let Err(error) = WaylandClient::probe_layer_shell() {
        eprintln!("Wayland layer shell unavailable: {error}");
        return 1;
    }
    crate::install::migrate_legacy_if_needed();
    match start(paths, options) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error}");
            1
        }
    }
}

fn start(paths: Paths, options: cli::Options) -> Result<(), Box<dyn std::error::Error>> {
    let mut companion =
        CompanionPaths::new(paths.plugin_dir, paths.runtime_dir, paths.frame_cache_dir);
    companion.skin_packs_dir = paths.skin_packs_dir;
    app::run(&AppConfig {
        home: std::env::home_dir().ok_or("Could not determine home directory")?,
        overrides: Value::Object(options.overrides),
        skin: options.skin,
        menu_mode: options.menu_mode,
        quota_polling: true,
        pid_path: Some(paths.overlay_pid_path),
        signal_path: companion.runtime_dir.join("overlay-signal.json"),
        paths: companion,
        tray: true,
        duration: None,
        stats: false,
    })
}
