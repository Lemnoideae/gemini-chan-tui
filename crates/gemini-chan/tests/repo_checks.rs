//! Checks over the repository itself: public docs link to things that exist, the wiki covers the
//! command line, and no machine-local home path is committed.

use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

const REPO_URL: &str = "https://github.com/Lemnoideae/gemini-chan-tui/";
/// Split so that this file never matches its own scan.
const HOME_PREFIX: &str = concat!("/ho", "me/");

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn markdown_in(dir: &str) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(repo().join(dir))? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "md") {
            files.push(path);
        }
    }
    files.sort();
    assert!(!files.is_empty(), "no markdown in {dir}");
    Ok(files)
}

/// `README.md`, `docs/*.md` and `wiki/*.md`.
fn public_docs() -> Result<Vec<PathBuf>> {
    let mut files = vec![repo().join("README.md")];
    files.extend(markdown_in("docs")?);
    files.extend(markdown_in("wiki")?);
    Ok(files)
}

/// The targets of the `](target)` links in `text`.
fn link_targets(text: &str) -> impl Iterator<Item = &str> {
    text.split("](")
        .skip(1)
        .filter_map(|rest| rest.split_once(')').map(|(target, _)| target))
}

fn is_absolute_link(target: &str) -> bool {
    ["http://", "https://", "mailto:", "#"]
        .iter()
        .any(|prefix| target.starts_with(prefix))
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let escaped = (byte == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        out.push(escaped.unwrap_or(byte));
        at += if escaped.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Whether `line` names something below a user's home directory.
fn has_home_path(line: &str) -> bool {
    line.split(HOME_PREFIX).skip(1).any(|rest| {
        rest.split_once('/').is_some_and(|(user, _)| {
            !user.is_empty()
                && user
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        })
    })
}

#[test]
fn public_docs_contain_no_machine_local_absolute_paths() -> Result {
    for file in public_docs()? {
        for (number, line) in fs::read_to_string(&file)?.lines().enumerate() {
            assert!(
                !line.contains("file://") && !has_home_path(line),
                "{}:{}: {line}",
                file.display(),
                number + 1
            );
        }
    }
    Ok(())
}

#[test]
fn relative_markdown_links_in_public_docs_resolve_to_existing_files() -> Result {
    for file in public_docs()? {
        let dir = file.parent().ok_or("a doc without a directory")?;
        let text = fs::read_to_string(&file)?;
        for target in link_targets(&text).filter(|target| !is_absolute_link(target)) {
            let path = target.split('#').next().unwrap_or(target);
            assert!(
                dir.join(percent_decode(path)).exists(),
                "{}: broken link {target}",
                file.display()
            );
        }
    }
    Ok(())
}

#[test]
fn wiki_pages_use_absolute_urls() -> Result {
    for file in markdown_in("wiki")? {
        let text = fs::read_to_string(&file)?;
        for target in link_targets(&text) {
            assert!(
                is_absolute_link(target),
                "{}: relative link {target}",
                file.display()
            );
        }
    }
    Ok(())
}

#[test]
fn wiki_page_and_dev_branch_file_urls_point_at_existing_targets() -> Result {
    for file in public_docs()? {
        let text = fs::read_to_string(&file)?;
        for rest in text.split(REPO_URL).skip(1) {
            let rest = rest
                .split(|c: char| c.is_whitespace() || ")]>\"'`<".contains(c))
                .next()
                .unwrap_or_default();
            let rest = rest.split(['#', '?']).next().unwrap_or_default();
            let target = if let Some(page) = rest.strip_prefix("wiki/") {
                format!("wiki/{}.md", percent_decode(page))
            } else if let Some(path) = rest
                .strip_prefix("blob/dev/")
                .or_else(|| rest.strip_prefix("tree/dev/"))
            {
                percent_decode(path)
            } else {
                continue;
            };
            assert!(
                repo().join(&target).exists(),
                "{}: {REPO_URL}{rest} has no {target}",
                file.display()
            );
        }
    }
    Ok(())
}

fn help(args: &[&str]) -> Result<String> {
    let output = Command::new(env!("CARGO_BIN_EXE_gemini-chan"))
        .args(args)
        .env_remove("WAYLAND_DISPLAY")
        .output()?;
    assert!(output.status.success(), "{args:?} failed");
    Ok(String::from_utf8(output.stdout)?)
}

/// Every `--[a-z][a-z-]*` token.
fn long_options(text: &str) -> impl Iterator<Item = String> {
    text.split("--")
        .skip(1)
        .filter(|rest| rest.starts_with(|c: char| c.is_ascii_lowercase()))
        .map(|rest| {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_lowercase() || *c == '-')
                .collect();
            format!("--{name}")
        })
}

#[test]
fn every_cli_option_in_help_is_documented_in_the_wiki() -> Result {
    for (command, page) in [
        ("tui", "wiki/TUI-Guide.md"),
        ("overlay", "wiki/Wayland-Overlay.md"),
    ] {
        let wiki = fs::read_to_string(repo().join(page))?;
        let options: Vec<String> = long_options(&help(&[command, "--help"])?).collect();
        assert!(options.len() > 5, "{command}: {options:?}");
        for option in options {
            // The character after the name rejects a match inside a longer option.
            let documented = wiki
                .split(&format!("`{option}"))
                .skip(1)
                .any(|rest| !rest.starts_with(|c: char| c.is_ascii_lowercase() || c == '-'));
            assert!(documented, "{page} does not document {option}");
        }
    }
    Ok(())
}

#[test]
fn every_tui_keybinding_in_help_is_documented_in_the_wiki() -> Result {
    let wiki = fs::read_to_string(repo().join("wiki/TUI-Guide.md"))?;
    let text = help(&["tui", "--help"])?;
    let (_, bindings) = text
        .split_once("Keybindings inside TUI:")
        .ok_or("no keybinding section")?;
    let mut lines = 0;
    for line in bindings.lines().filter(|line| line.starts_with("  ")) {
        lines += 1;
        let column: String = line.chars().skip(2).take(11).collect();
        for key in column.trim().split(" / ").flat_map(|key| key.split('–')) {
            assert!(
                wiki.contains(&format!("`{key}`")),
                "wiki/TUI-Guide.md does not document the key {key}"
            );
        }
    }
    assert!(lines > 10, "only {lines} keybindings parsed");
    Ok(())
}

fn scan(dir: &Path, found: &mut Vec<String>, scanned: &mut usize) -> Result {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            let skip = matches!(
                entry.file_name().to_str(),
                Some("target" | ".git" | "results")
            );
            if !skip {
                scan(&path, found, scanned)?;
            }
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext,
                    "rs" | "toml" | "mjs" | "js" | "json" | "sh" | "yml" | "yaml" | "md"
                )
            })
        {
            *scanned += 1;
            let text = String::from_utf8_lossy(&fs::read(&path)?).into_owned();
            for (number, line) in text.lines().enumerate() {
                if has_home_path(line) {
                    found.push(format!("{}:{}", path.display(), number + 1));
                }
            }
        }
    }
    Ok(())
}

#[test]
fn code_and_config_contain_no_machine_local_home_paths() -> Result {
    let mut found = Vec::new();
    let mut scanned = 0;
    for dir in [
        "crates",
        "scripts",
        "bench",
        ".github/workflows",
        "tests/oracle",
    ] {
        scan(&repo().join(dir), &mut found, &mut scanned)?;
    }
    assert!(scanned > 100, "only {scanned} files scanned");
    assert!(found.is_empty(), "home paths in {found:#?}");
    Ok(())
}
