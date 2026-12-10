//! Oracle checks for PNG decoding; run only with `--features oracle` (needs `node`):
//! the committed vectors must equal a fresh generator run, and real PNGs must decode to the same
//! RGBA as `decodePng`. Real PNGs are the plugin's `assets/states` (`GEMINI_CHAN_PLUGIN_DIR` or the
//! default location) plus every `*.png` in the `:`-separated directories of `GC_ORACLE_PNG_DIRS`,
//! which are only read.
#![cfg(feature = "oracle")]
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions; a missing tool should fail the test"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use gc_frames::decode::load_png;
use serde_json::{Value, json};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn node(args: &[&Path]) -> String {
    let output = Command::new("node").args(args).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn png_dirs() -> Vec<PathBuf> {
    let plugin = std::env::var_os("GEMINI_CHAN_PLUGIN_DIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(
            || {
                std::env::home_dir()
                    .unwrap()
                    .join(".gemini/config/plugins/gemini-chan")
            },
            PathBuf::from,
        );
    let extra = std::env::var("GC_ORACLE_PNG_DIRS").unwrap_or_default();
    std::iter::once(plugin.join("assets/states"))
        .chain(
            extra
                .split(':')
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from),
        )
        .collect()
}

#[test]
fn committed_png_vectors_should_match_fresh_node_output() {
    assert_eq!(
        node(&[&repo().join("tests/oracle/p1/gen-png.mjs")]),
        include_str!("vectors/png.json"),
        "regenerate with: node tests/oracle/p1/gen-png.mjs > crates/gc-frames/tests/vectors/png.json"
    );
}

#[test]
fn load_png_should_match_decode_png_on_real_files() {
    let temp = tempfile::tempdir().unwrap();
    let mut list = Vec::new();
    for dir in png_dirs() {
        let mut pngs: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "png"))
            .collect();
        pngs.sort();
        for png in pngs {
            list.push(match load_png(&png) {
                Ok(frame) => {
                    let rgba = temp.path().join(format!("{}.rgba", list.len()));
                    fs::write(&rgba, &frame.rgba).unwrap();
                    json!({ "png": png, "width": frame.width, "height": frame.height, "rgba": rgba })
                }
                Err(_) => json!({ "png": png, "error": true }),
            });
        }
    }
    let list_path = temp.path().join("list.json");
    fs::write(&list_path, Value::from(list.clone()).to_string()).unwrap();
    let report: Value = serde_json::from_str(&node(&[
        &repo().join("tests/oracle/p1/compare-png.mjs"),
        &list_path,
    ]))
    .unwrap();
    eprintln!(
        "compared {} real PNGs from {:?}",
        report["compared"],
        png_dirs()
    );
    assert_eq!(
        (report["compared"].as_u64(), &report["mismatches"]),
        (Some(list.len() as u64), &json!([]))
    );
    assert!(list.len() >= 2);
}
