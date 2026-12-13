//! Native overlay entry point while the Wayland runtime is under construction.
use gc_core::paths::Paths;
use gc_frames::skins::discover_skin_packs;
use gc_overlay::{cli, pid, signals};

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
    eprintln!("overlay runtime is not implemented yet (P5 WP-C..E)");
    1
}
