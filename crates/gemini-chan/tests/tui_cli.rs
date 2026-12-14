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

#[test]
fn tui_link_runs_without_the_subcommand() -> io::Result<()> {
    let home = tempfile::tempdir()?;
    let link = home.path().join("gemini-chan-tui");
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_gemini-chan"), &link)?;
    let run = |arg: &str| {
        Command::new(&link)
            .arg(arg)
            .env_clear()
            .env("HOME", home.path())
            .output()
    };
    for arg in ["-h", "--help"] {
        let output = run(arg)?;
        assert_eq!(output.status.code(), Some(0), "{arg}");
        assert!(
            String::from_utf8_lossy(&output.stdout)
                .starts_with("gemini-chan-tui — Terminal UI companion")
        );
    }
    let output = run("--bogus")?;
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(output.stderr, b"Unknown option: --bogus\n");
    let output = run("--install-hook")?;
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(output.stdout, b"User hook installed.\n");
    assert!(home.path().join(".gemini/config/hooks.json").exists());
    Ok(())
}

#[test]
fn root_help_and_version() -> io::Result<()> {
    let root = |arg: &str| {
        Command::new(env!("CARGO_BIN_EXE_gemini-chan"))
            .arg(arg)
            .env_clear()
            .output()
    };
    for arg in ["-h", "--help"] {
        let output = root(arg)?;
        assert_eq!(output.status.code(), Some(0), "{arg}");
        let text = String::from_utf8_lossy(&output.stdout);
        for name in [
            "tui",
            "overlay",
            "hook",
            "statusline",
            "install-hook",
            "uninstall-hook",
            "extract-frames",
        ] {
            assert!(text.contains(&format!("\n  {name} ")), "{name}");
        }
        assert!(text.contains("--version"));
    }
    let output = root("--version")?;
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!("gemini-chan {}\n", env!("CARGO_PKG_VERSION"))
    );
    Ok(())
}
