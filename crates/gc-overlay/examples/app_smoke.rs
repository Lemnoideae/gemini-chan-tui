//! Runs the real application loop against a temporary runtime directory.
//!
//! `app_smoke [--seconds N] [--runtime-dir DIR] [--no-quota] [--menu-mode MODE]`
//!
//! Installed plugin assets are used; saved settings are never touched. Wakeup,
//! commit, memory and shutdown figures go to stderr.

use std::{error::Error, path::PathBuf, time::Duration};

use gc_core::paths::Paths;
use gc_engine::engine::paths::CompanionPaths;
use gc_overlay::{
    app::{AppConfig, run},
    cli::MenuMode,
};
use serde_json::json;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let mut duration = None;
    let mut runtime = None;
    let mut quota_polling = true;
    let mut menu_mode = MenuMode::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--seconds" => {
                let seconds = args.next().ok_or("--seconds needs a value")?.parse()?;
                duration = Some(Duration::from_secs(seconds));
            }
            "--runtime-dir" => {
                runtime = Some(PathBuf::from(
                    args.next().ok_or("--runtime-dir needs a value")?,
                ));
            }
            "--no-quota" => quota_polling = false,
            "--menu-mode" => {
                menu_mode = args
                    .next()
                    .and_then(|value| MenuMode::parse(&value))
                    .ok_or("--menu-mode needs catcher or focus-grab")?;
            }
            other => return Err(format!("unknown argument: {other}").into()),
        }
    }
    let temporary = tempfile::tempdir()?;
    let runtime = runtime.unwrap_or_else(|| temporary.path().to_owned());
    let host = Paths::from_env().ok_or("missing home directory")?;
    let mut paths = CompanionPaths::new(
        host.plugin_dir,
        runtime.clone(),
        host.frame_cache_dir.clone(),
    );
    paths.skin_packs_dir = host.skin_packs_dir;
    eprintln!("pid={} runtime={}", std::process::id(), runtime.display());
    run(&AppConfig {
        paths,
        home: std::env::home_dir().ok_or("missing home directory")?,
        overrides: json!({"alwaysShow": true}),
        skin: None,
        menu_mode,
        quota_polling,
        pid_path: Some(runtime.join("overlay.pid")),
        signal_path: runtime.join("overlay-signal.json"),
        tray: true,
        duration,
        stats: true,
    })
}
