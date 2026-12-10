//! Differential tests against committed Node vectors; Node runs only with the oracle feature.
#[cfg(test)]
mod tests {
    use gc_frames::{
        actions::load_actions,
        manifest::mtime_ms,
        resolve::resolve_action_frames,
        skins::{SkinFile, SkinOverride, SkinPack},
    };
    use serde_json::{Value, json};
    use std::collections::BTreeMap;
    use std::path::Path;
    #[cfg(feature = "oracle")]
    use std::path::PathBuf;

    const SPEC: &str = include_str!("../../../tests/oracle/p1/fixture-spec.json");
    const ACTIONS: &str = include_str!("../../../tests/oracle/p1/actions.json");
    const RESOLVE: &str = include_str!("../../../tests/oracle/p1/resolve-vectors.json");
    const MTIME: &str = include_str!("../../../tests/oracle/p1/mtime-vectors.json");

    fn put(path: &Path, bytes: &[u8]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    fn png(w: u32, h: u32) -> [u8; 24] {
        let mut bytes = [0; 24];
        bytes[..16]
            .copy_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82]);
        bytes[16..20].copy_from_slice(&w.to_be_bytes());
        bytes[20..24].copy_from_slice(&h.to_be_bytes());
        bytes
    }
    fn setup_cache(root: &Path, id: &str, scenario: &Value, frames: &Value) {
        let dir = root.join(id);
        if scenario["manifest"] == "broken" {
            put(&dir.join(".manifest.json"), b"{broken");
        } else if let Some(map) = scenario["manifest"].as_object() {
            let mut map = map.clone();
            map.insert("frames".into(), frames.clone());
            put(
                &dir.join(".manifest.json"),
                serde_json::to_string(&map).unwrap().as_bytes(),
            );
        }
        for file in scenario["present"].as_array().unwrap() {
            put(&dir.join(file.as_str().unwrap()), b"frame");
        }
    }
    fn skin(root: &Path, id: &str, kind: &str) -> SkinPack {
        let video = kind.starts_with("video-").then(|| "video.webm".to_owned());
        let file = match kind {
            "video-no-cache-static-wide" | "static-wide-no-base" => Some("wide.png"),
            "static-square-no-base" => Some("square.png"),
            "missing-media-base" => Some("missing.png"),
            _ => None,
        };
        let files = ["wide.png", "square.png"]
            .into_iter()
            .map(|name| {
                (
                    name.to_owned(),
                    SkinFile {
                        path: root.join("skin").join(name),
                        dev: 0,
                        ino: 0,
                    },
                )
            })
            .collect::<BTreeMap<_, _>>();
        SkinPack {
            id: "pack".into(),
            name: "pack".into(),
            names: None,
            actions: vec![(
                id.to_owned(),
                SkinOverride {
                    video,
                    frames: file.map(|f| vec![f.into()]),
                },
            )],
            auto_trigger: None,
            calendar: None,
            period: None,
            priority: 0,
            files,
        }
    }
    #[test]
    fn resolve_should_match_committed_node_vectors() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let plugin = root.join("plugin");
        let spec: Value = serde_json::from_str(SPEC).unwrap();
        let vectors: Value = serde_json::from_str(RESOLVE).unwrap();
        assert_eq!(spec["pluginVersion"], vectors["pluginVersion"]);
        put(
            &plugin.join("sidecars/gemini_chan/actions.json"),
            ACTIONS.as_bytes(),
        );
        let actions = load_actions(&plugin).unwrap();
        assert_eq!(actions.len(), 37);
        let mut names = vec!["idle_01.png".to_owned(), "idle_02.png".to_owned()];
        for action in &actions {
            names.extend(action.frames.clone().unwrap_or_default());
        }
        for name in names {
            put(&plugin.join("assets/states").join(name), &png(512, 512));
        }
        put(&root.join("skin/wide.png"), &png(640, 360));
        put(&root.join("skin/square.png"), &png(256, 256));
        let mut observed = Vec::new();
        for scenario in spec["scenarios"].as_array().unwrap() {
            let name = scenario["name"].as_str().unwrap();
            let base = root.join("caches").join(name);
            for action in &actions {
                setup_cache(&base, &action.id, scenario, &spec["cacheFrames"]);
                observed.push(json!({"name":format!("{name}/{}",action.id),"output":resolve_action_frames(Some(action),&plugin,Some(&base),None).to_js_value(root)}));
            }
        }
        observed.push(json!({"name":"none","output":resolve_action_frames(None,&plugin,None,None).to_js_value(root)}));
        let action = &actions[0];
        for kind in spec["skinCases"].as_array().unwrap() {
            let kind = kind.as_str().unwrap();
            let base = root.join("skins-cache").join(kind);
            if [
                "video-no-cache-base",
                "missing-media-base",
                "empty-override-base",
            ]
            .contains(&kind)
            {
                setup_cache(
                    &base,
                    &action.id,
                    &spec["scenarios"][0],
                    &spec["cacheFrames"],
                );
            }
            if kind == "video-cache" {
                setup_cache(
                    &base.join("_skins/pack"),
                    &action.id,
                    &spec["scenarios"][0],
                    &spec["cacheFrames"],
                );
            }
            observed.push(json!({"name":format!("skin/{kind}"),"output":resolve_action_frames(Some(action),&plugin,Some(&base),Some(&skin(root,&action.id,kind))).to_js_value(root)}));
        }
        let expected = vectors["cases"].as_array().unwrap();
        assert_eq!(observed.len(), expected.len());
        for (actual, expected) in observed.iter().zip(expected) {
            assert_eq!(actual["name"], expected["name"]);
            for key in ["paths", "source", "cropKind"] {
                assert_eq!(
                    actual["output"][key], expected["output"][key],
                    "case {} {key}",
                    expected["name"]
                );
            }
            for key in ["frameMs", "width", "height"] {
                assert_eq!(
                    actual["output"][key].as_f64().unwrap().to_bits(),
                    expected["output"][key].as_f64().unwrap().to_bits(),
                    "case {} {key}",
                    expected["name"]
                );
            }
        }
    }
    #[test]
    fn mtime_formula_should_match_node_bitwise() {
        let vectors: Value = serde_json::from_str(MTIME).unwrap();
        let cases = vectors["cases"].as_array().unwrap();
        assert!(cases.len() >= 200);
        for case in cases {
            let sec = case["sec"].as_i64().unwrap();
            let ns = case["nsec"].as_i64().unwrap();
            assert_eq!(
                mtime_ms(sec, ns).to_bits(),
                case["mtimeMs"].as_f64().unwrap().to_bits(),
                "sec={sec} ns={ns}"
            );
        }
    }
    #[cfg(feature = "oracle")]
    #[test]
    fn generators_should_reproduce_committed_vectors() {
        let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let temp = tempfile::tempdir().unwrap();
        for (generator, expected) in [("gen-resolve.mjs", RESOLVE), ("gen-mtime.mjs", MTIME)] {
            let output = temp.path().join(format!("{generator}.json"));
            let status = std::process::Command::new("node")
                .arg(repo.join("tests/oracle/p1").join(generator))
                .arg("--output")
                .arg(&output)
                .status()
                .unwrap();
            assert!(status.success(), "{generator} failed");
            assert_eq!(
                std::fs::read_to_string(output).unwrap(),
                expected,
                "{generator} drift"
            );
        }
    }
}
