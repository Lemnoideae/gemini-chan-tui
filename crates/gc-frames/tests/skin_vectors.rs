//! Differential test of skin pack discovery against vectors from the upstream `discoverSkinPacks`.
//!
//! Each case's file tree is rebuilt in a temporary directory, discovered, and compared with the
//! upstream result. Regenerate the vectors with:
//! `node tests/oracle/p1/gen-skins.mjs > crates/gc-frames/tests/vectors/skins.json`
#![expect(
    clippy::unwrap_used,
    reason = "test helpers outside #[test] functions; a malformed vector should fail the test"
)]

use std::fs;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use std::process::Command;

use gc_frames::skins::{SkinPack, discover_skin_packs};
use serde_json::{Value, json};

const VECTORS: &str = include_str!("vectors/skins.json");

fn vectors() -> Value {
    serde_json::from_str(VECTORS).unwrap()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap()
}

fn hex_bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&hex[at..at + 2], 16).unwrap())
        .collect()
}

fn create(root: &Path, entry: &Value) {
    let path = root.join(text(entry, "path"));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    match text(entry, "type") {
        "dir" => fs::create_dir_all(&path).unwrap(),
        "symlink" => std::os::unix::fs::symlink(text(entry, "target"), &path).unwrap(),
        "hardlink" => fs::hard_link(root.join(text(entry, "target")), &path).unwrap(),
        "fifo" => assert!(
            Command::new("mkfifo")
                .arg(&path)
                .status()
                .unwrap()
                .success()
        ),
        "file" => {
            let bytes = match entry.get("hex") {
                Some(hex) => hex_bytes(hex.as_str().unwrap()),
                None => entry
                    .get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .as_bytes()
                    .to_vec(),
            };
            fs::write(&path, bytes).unwrap();
            if let Some(size) = entry.get("size").and_then(Value::as_u64) {
                fs::File::options()
                    .write(true)
                    .open(&path)
                    .unwrap()
                    .set_len(size)
                    .unwrap();
            }
        }
        other => panic!("unknown entry type {other}"),
    }
}

/// The generator's `serialize`, with paths relative to `root`.
fn serialize(packs: &[SkinPack], root: &Path) -> Value {
    packs
        .iter()
        .map(|pack| {
            let names = pack.names.as_ref().map(|names| {
                names
                    .iter()
                    .map(|(language, label)| json!([language, label]))
                    .collect::<Vec<_>>()
            });
            let actions: Vec<Value> = pack
                .actions
                .iter()
                .map(|(id, value)| json!([id, { "video": value.video, "frames": value.frames }]))
                .collect();
            let files: Vec<Value> = pack
                .files
                .iter()
                .map(|(name, file)| json!([name, file.path.strip_prefix(root).unwrap()]))
                .collect();
            json!({
                "id": pack.id,
                "name": pack.name,
                "names": names,
                "actions": actions,
                "autoTrigger": pack.auto_trigger,
                "calendar": pack.calendar,
                "period": pack.period,
                "priority": pack.priority,
                "files": files,
            })
        })
        .collect()
}

#[test]
fn discover_skin_packs_should_match_upstream_vectors() {
    let vectors = vectors();
    assert_eq!(vectors["upstreamVersion"], "1.2.0");
    let cases = vectors["cases"].as_array().unwrap();
    assert!(cases.len() >= 12);
    for case in cases {
        let temp = tempfile::tempdir().unwrap();
        let root = fs::canonicalize(temp.path()).unwrap();
        for entry in case["entries"].as_array().unwrap() {
            create(&root, entry);
        }
        let directories: Vec<_> = case["scan"]
            .as_array()
            .unwrap()
            .iter()
            .map(|dir| root.join(dir.as_str().unwrap()))
            .collect();
        let directories: Vec<&Path> = directories.iter().map(AsRef::as_ref).collect();
        let actual = serialize(&discover_skin_packs(&directories), &root);
        assert_eq!(actual, case["expected"], "case {}", case["name"]);
    }
}

#[test]
fn discover_skin_packs_should_record_the_device_and_inode_of_each_file() {
    let temp = tempfile::tempdir().unwrap();
    let skins = fs::canonicalize(temp.path()).unwrap().join("skins");
    fs::create_dir_all(skins.join("p")).unwrap();
    fs::write(
        skins.join("p/pack.json"),
        r#"{"actions":{"idle":{"video":"idle.webm"}}}"#,
    )
    .unwrap();
    fs::write(skins.join("p/idle.webm"), "media").unwrap();
    let packs = discover_skin_packs(&[&skins]);
    let file = &packs[0].files["idle.webm"];
    let meta = fs::metadata(skins.join("p/idle.webm")).unwrap();
    assert_eq!((file.dev, file.ino), (meta.dev(), meta.ino()));
}

#[test]
fn discover_skin_packs_should_ignore_an_empty_directory_path() {
    assert_eq!(
        discover_skin_packs(&[Path::new("")]),
        Vec::<SkinPack>::new()
    );
}
