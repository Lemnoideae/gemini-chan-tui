//! `gemini-chan install-hook` and `uninstall-hook`: register this binary's `hook` command in
//! `~/.gemini/config/hooks.json` under the key the Node TUI's `--install-hook` uses (P2-D7).

use std::path::Path;

use gc_core::installer;

/// Runs `install-hook` and returns the process exit code.
pub fn install(args: &[String]) -> i32 {
    run(args, "installed", |hooks| {
        let exe = std::env::current_exe()
            .and_then(std::fs::canonicalize)
            .map_err(|error| format!("cannot resolve the executable path: {error}"))?;
        let command = installer::hook_command(&[&exe.to_string_lossy(), "hook"]);
        installer::install_user_hook(hooks, &exe, &command).map_err(|error| error.to_string())
    })
}

/// Runs `uninstall-hook` and returns the process exit code.
pub fn uninstall(args: &[String]) -> i32 {
    run(args, "removed", |hooks| {
        installer::uninstall_user_hook(hooks).map_err(|error| error.to_string())
    })
}

/// Moves a Node `tui-hook.mjs` registration to this binary before `tui` or `overlay` starts.
/// Silent unless it fails, and never stops the start.
pub fn migrate_legacy_if_needed() {
    let Some(home) = std::env::home_dir() else {
        return;
    };
    let Ok(exe) = std::env::current_exe().and_then(std::fs::canonicalize) else {
        return;
    };
    let command = installer::hook_command(&[&exe.to_string_lossy(), "hook"]);
    let hooks = installer::hooks_path(&home);
    if let Err(error) = installer::migrate_legacy_user_hook(&hooks, &exe, &command) {
        eprintln!("gemini-chan: warning: legacy hook migration skipped: {error}");
    }
}

/// Shared shape of both commands: no options, `User hook <done>.` on success, exit 1 on failure
/// (the Node TUI exits 1 through an uncaught exception).
fn run(args: &[String], done: &str, action: impl FnOnce(&Path) -> Result<(), String>) -> i32 {
    if let Some(arg) = args.first() {
        eprintln!("Unknown option: {arg}");
        return 2;
    }
    let Some(home) = std::env::home_dir() else {
        eprintln!("gemini-chan: cannot determine the home directory");
        return 1;
    };
    match action(&installer::hooks_path(&home)) {
        Ok(()) => {
            println!("User hook {done}.");
            0
        }
        Err(error) => {
            eprintln!("gemini-chan: {error}");
            1
        }
    }
}
