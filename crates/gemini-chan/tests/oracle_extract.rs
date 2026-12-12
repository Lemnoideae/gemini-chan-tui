//! End-to-end JS/Rust extraction comparisons; requires Node and ffmpeg.
#[cfg(test)]
#[cfg(feature = "oracle")]
mod tests {
    use serde_json::{Value, json};
    use std::{
        collections::BTreeMap,
        fs,
        path::{Path, PathBuf},
        process::{Command, Output},
        time::SystemTime,
    };

    fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).unwrap();
        for item in fs::read_dir(from).unwrap() {
            let item = item.unwrap();
            let dest = to.join(item.file_name());
            if item.file_type().unwrap().is_dir() {
                copy_tree(&item.path(), &dest);
            } else {
                fs::copy(item.path(), dest).unwrap();
            }
        }
    }
    fn put(path: &Path, bytes: impl AsRef<[u8]>) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        // `fs::copy` preserves source mode: the pinned upstream snapshot is read-only.
        // Replace only the temporary fixture, never chmod or write the upstream source.
        if path.exists() {
            fs::remove_file(path).unwrap();
        }
        fs::write(path, bytes).unwrap();
    }
    #[test]
    fn fixture_should_replace_read_only_copy_without_changing_source() {
        use std::os::unix::fs::PermissionsExt as _;
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source");
        let copy = temp.path().join("copy");
        fs::write(&source, b"original").unwrap();
        fs::set_permissions(&source, fs::Permissions::from_mode(0o444)).unwrap();
        fs::copy(&source, &copy).unwrap();
        put(&copy, b"replacement");
        assert_eq!(fs::read(&source).unwrap(), b"original");
        assert_eq!(fs::read(&copy).unwrap(), b"replacement");
        assert_eq!(
            fs::metadata(&source).unwrap().permissions().mode() & 0o777,
            0o444
        );
    }
    fn run(
        node: bool,
        repo: &Path,
        plugin: &Path,
        data: &Path,
        cache: &Path,
        force: bool,
    ) -> Output {
        let mut command = if node {
            let mut c = Command::new("node");
            c.arg(repo.join("bin/extract-frames.mjs"));
            c
        } else {
            let mut c = Command::new(env!("CARGO_BIN_EXE_gemini-chan"));
            c.arg("extract-frames");
            c
        };
        command.args(["--fps", "2", "--size", "128"]);
        if force {
            command.arg("--force");
        }
        command
            .env("GEMINI_CHAN_PLUGIN_DIR", plugin)
            .env("GEMINI_CHAN_DATA_DIR", data)
            .env("GEMINI_CHAN_CACHE_DIR", cache)
            .output()
            .unwrap()
    }
    type Snapshot = BTreeMap<PathBuf, (Vec<u8>, SystemTime)>;
    fn walk(base: &Path, rel: &Path, out: &mut Snapshot) {
        for entry in fs::read_dir(base.join(rel)).unwrap() {
            let entry = entry.unwrap();
            let child = rel.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                walk(base, &child, out);
            } else {
                let metadata = entry.metadata().unwrap();
                out.insert(
                    child,
                    (
                        fs::read(entry.path()).unwrap(),
                        metadata.modified().unwrap(),
                    ),
                );
            }
        }
    }
    fn snapshot(base: &Path) -> Snapshot {
        let mut out = BTreeMap::new();
        walk(base, Path::new(""), &mut out);
        out
    }
    fn normalized(out: &Output, cache: &Path) -> String {
        String::from_utf8(out.stdout.clone())
            .unwrap()
            .replace(cache.to_str().unwrap(), "<CACHE>")
    }
    fn success(out: &Output) {
        assert!(
            out.status.success(),
            "stdout={} stderr={}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    #[test]
    fn extraction_matches_js_and_reuses_then_forces_cache() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let real = std::env::var_os("GEMINI_CHAN_PLUGIN_DIR").map_or_else(
            || {
                PathBuf::from(std::env::var_os("HOME").unwrap())
                    .join(".gemini/config/plugins/gemini-chan")
            },
            PathBuf::from,
        );
        let version: Value =
            serde_json::from_slice(&fs::read(real.join("package.json")).unwrap()).unwrap();
        assert_eq!(version["version"], "1.2.0");
        let target = repo.join("target");
        fs::create_dir_all(&target).unwrap();
        let temp = tempfile::Builder::new()
            .prefix("wp-g-oracle-")
            .tempdir_in(target)
            .unwrap();
        let root = temp.path();
        let plugin = root.join("plugin");
        let data = root.join("data");
        fs::create_dir_all(&data).unwrap();
        setup_plugin(&real, &plugin);
        let jcache = root.join("js-cache");
        let rcache = root.join("rust-cache");
        let js = run(true, &repo, &plugin, &data, &jcache, false);
        let rust = run(false, &repo, &plugin, &data, &rcache, false);
        success(&js);
        success(&rust);
        assert_eq!(normalized(&js, &jcache), normalized(&rust, &rcache));
        assert!(normalized(&js, &jcache).contains("extracted=4, cached=0, missing=1"));
        let js_before = snapshot(&jcache);
        let rust_before = snapshot(&rcache);
        assert_eq!(js_before.len(), rust_before.len());
        for (path, (bytes, _)) in &js_before {
            assert_eq!(bytes, &rust_before[path].0, "{}", path.display());
        }
        let standard: Value =
            serde_json::from_slice(&js_before[Path::new("_skins/testpack/idle/.manifest.json")].0)
                .unwrap();
        let nonstandard: Value = serde_json::from_slice(
            &js_before[Path::new("_skins/testpack/sleeping/.manifest.json")].0,
        )
        .unwrap();
        assert!(standard.get("crop").is_some());
        assert!(nonstandard.get("crop").is_none());
        let js2 = run(true, &repo, &plugin, &data, &jcache, false);
        let rust2 = run(false, &repo, &plugin, &data, &rcache, false);
        success(&js2);
        success(&rust2);
        assert_eq!(normalized(&js2, &jcache), normalized(&rust2, &rcache));
        assert!(normalized(&js2, &jcache).contains("extracted=0, cached=4, missing=1"));
        assert_eq!(js_before, snapshot(&jcache));
        assert_eq!(rust_before, snapshot(&rcache));
        let force = run(false, &repo, &plugin, &data, &rcache, true);
        success(&force);
        assert!(normalized(&force, &rcache).contains("extracted=4, cached=0, missing=1"));
        let after = snapshot(&rcache);
        for (path, (bytes, _)) in &rust_before {
            assert_eq!(bytes, &after[path].0, "{}", path.display());
        }
        put(&plugin.join("assets/videos/idle.webm"), b"corrupt");
        let badjs = run(true, &repo, &plugin, &data, &root.join("bad-js"), true);
        let badrust = run(false, &repo, &plugin, &data, &root.join("bad-rust"), true);
        assert!(!badjs.status.success());
        assert!(!badrust.status.success());
        let rust_error = String::from_utf8_lossy(&badrust.stderr);
        assert_eq!(rust_error.lines().count(), 1);
        eprintln!(
            "corrupt case: JS exit={} Rust exit={} Rust stderr={}",
            badjs.status,
            badrust.status,
            rust_error.trim()
        );
    }
    fn setup_plugin(real: &Path, plugin: &Path) {
        copy_tree(&real.join("scripts"), &plugin.join("scripts"));
        copy_tree(&real.join("desktop"), &plugin.join("desktop"));
        copy_tree(
            &real.join("sidecars/gemini_chan"),
            &plugin.join("sidecars/gemini_chan"),
        );
        fs::copy(real.join("package.json"), plugin.join("package.json")).unwrap();
        let actions: Value = serde_json::from_slice(
            &fs::read(real.join("sidecars/gemini_chan/actions.json")).unwrap(),
        )
        .unwrap();
        let chosen: Vec<Value> = actions
            .as_array()
            .unwrap()
            .iter()
            .filter(|a| ["idle", "running", "wave"].contains(&a["id"].as_str().unwrap()))
            .cloned()
            .collect();
        assert_eq!(chosen.len(), 3);
        put(
            &plugin.join("sidecars/gemini_chan/actions.json"),
            serde_json::to_vec(&chosen).unwrap(),
        );
        fs::create_dir_all(plugin.join("assets/videos")).unwrap();
        for id in ["idle", "running"] {
            fs::copy(
                real.join(format!("assets/videos/{id}.webm")),
                plugin.join(format!("assets/videos/{id}.webm")),
            )
            .unwrap();
        }
        let pack = plugin.join("assets/skins/testpack");
        fs::create_dir_all(&pack).unwrap();
        fs::copy(
            real.join("assets/skins/pajamas/idle.webm"),
            pack.join("standard.webm"),
        )
        .unwrap();
        let generated = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=red@0.5:s=320x240:r=2:d=1",
                "-vf",
                "format=yuva420p",
                "-c:v",
                "libvpx-vp9",
                "-threads",
                "1",
                "-auto-alt-ref",
                "0",
            ])
            .arg(pack.join("other.webm"))
            .output()
            .unwrap();
        success(&generated);
        put(&pack.join("pack.json"),serde_json::to_vec(&json!({"schemaVersion":1,"kind":"skin","id":"testpack","name":"Test pack","actions":{"idle":{"video":"standard.webm"},"sleeping":{"video":"other.webm"}}})).unwrap());
    }
}
