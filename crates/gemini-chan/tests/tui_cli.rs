//! `gemini-chan tui` argument handling. No case starts the TUI itself.

use std::{
    io,
    path::Path,
    process::{Command, Output},
};

fn tui(home: &Path, args: &[&str]) -> io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_gemini-chan"))
        .arg("tui")
        .args(args)
        .env_clear()
        .env("HOME", home)
        .output()
}

#[test]
fn help_and_accepted_options() -> io::Result<()> {
    let home = tempfile::tempdir()?;
    for args in [
        &["--help"][..],
        &["-h"],
        &["--name", "", "--help"],
        &["--name=", "--renderer", "auto", "--lang=ja", "--help"],
        &[
            "--scale",
            " 3X ",
            "--skin=default",
            "--mouse",
            "--no-mouse",
            "-h",
        ],
        &["--always-show", "--skin", "auto", "--help", "--bogus"],
    ] {
        let output = tui(home.path(), args)?;
        assert_eq!(output.status.code(), Some(0), "{args:?}");
        let text = String::from_utf8_lossy(&output.stdout);
        assert!(text.starts_with("gemini-chan-tui — Terminal UI companion"));
        assert!(text.ends_with("q / Ctrl+C Quit\n"));
    }
    Ok(())
}

#[test]
fn rejected_options_exit_2() -> io::Result<()> {
    let home = tempfile::tempdir()?;
    for (args, message) in [
        (&["--bogus"][..], "Unknown option: --bogus"),
        (&["--help=1"], "Unknown option: --help=1"),
        (&["--renderer"], "Unknown option: --renderer"),
        (&["--lang", ""], "Unknown option: --lang"),
        (&["--name"], "Unknown option: --name"),
        (&["--scale"], "Invalid value for --scale: "),
        (&["--scale", "7x"], "Invalid value for --scale: 7x"),
        (&["--scale=autox"], "Invalid value for --scale: autox"),
        (&["--skin"], "Invalid value for --skin: "),
        (&["--skin=nope"], "Invalid value for --skin: nope"),
    ] {
        let output = tui(home.path(), args)?;
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert_eq!(
            String::from_utf8_lossy(&output.stderr),
            format!("{message}\n"),
            "{args:?}"
        );
        assert_eq!(output.stdout, [] as [u8; 0]);
    }
    Ok(())
}

#[test]
fn hook_installation_uses_the_given_home() -> io::Result<()> {
    let home = tempfile::tempdir()?;
    let hooks = home.path().join(".gemini/config/hooks.json");
    let output = tui(home.path(), &["--install-hook"])?;
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "User hook installed.\n"
    );
    assert!(std::fs::read_to_string(&hooks)?.contains("hook"));
    let output = tui(home.path(), &["--uninstall-hook"])?;
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "User hook removed.\n"
    );
    Ok(())
}
