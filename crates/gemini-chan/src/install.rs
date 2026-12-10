//! `gemini-chan install-hook` and `uninstall-hook`: P2 WP-E, hook registration in
//! `~/.gemini/config/hooks.json` (`src/hook-installer.mjs`).

/// Runs `install-hook` and returns the process exit code.
pub fn install(_args: &[String]) -> i32 {
    eprintln!("gemini-chan: install-hook is not implemented yet");
    2
}

/// Runs `uninstall-hook` and returns the process exit code.
pub fn uninstall(_args: &[String]) -> i32 {
    eprintln!("gemini-chan: uninstall-hook is not implemented yet");
    2
}
