//! Regression: mutable plugin assets must not change an existing engine's built-ins.
use super::{
    Engine, EngineOptions, LocalClock, Mulberry32, Path, Value, file_paths, json, make_cache,
    plugin_path,
};
use std::fs;
const BASE: f64 = 1_704_110_400_000.0;
fn text(engine: &mut Engine<Mulberry32>, at: f64) -> Result<String, Box<dyn std::error::Error>> {
    engine.select_pose(Some("reading"), false, BASE + at);
    let tick = engine.tick(BASE + at, &mut |_, _| false)?;
    Ok(tick
        .bubble
        .as_ref()
        .and_then(|v| v["text"].as_str())
        .ok_or("missing bubble text")?
        .to_owned())
}
fn write_book(path: &Path, line: &str) -> std::io::Result<()> {
    fs::write(path, json!({"states":{"reading":[line]}}).to_string())
}
fn exercise(
    root: &Path,
    scenario: &str,
    source: &Path,
) -> Result<Value, Box<dyn std::error::Error>> {
    let plugin = root.join("plugin");
    let sidecar = plugin.join("sidecars/gemini_chan");
    fs::create_dir_all(&sidecar)?;
    for name in [
        "actions.json",
        "quotes.json",
        "quotes-ja.json",
        "quotes-zh.json",
        "quotes-zh-TW.json",
    ] {
        let bytes = fs::read(source.join("sidecars/gemini_chan").join(name))?;
        fs::write(sidecar.join(name), bytes)?;
    }
    let quote = sidecar.join("quotes.json");
    let custom = root.join("custom-quotes.json");
    match scenario {
        "normal" => write_book(&quote, "BUILTIN-A")?,
        "missing" => fs::remove_file(&quote)?,
        "malformed" => fs::write(&quote, "{broken")?,
        _ => return Err("scenario".into()),
    }
    let actions = gc_engine::frames::actions::load_actions(&plugin)?;
    let cache = root.join("cache");
    make_cache(&cache, &actions)?;
    let mut engine = Engine::new(
        EngineOptions {
            plugin,
            cache,
            files: file_paths(root),
            custom_quotes: Some(custom.clone()),
            config_output: Some(root.join("tui-config.json")),
            saved: json!({}),
            options: json!({"transitionMode":"immediate","language":"ko","skin":"default","renderer":"halfblock"}),
            environment: json!({}),
            now: BASE,
            clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        },
        Mulberry32::new(1),
    )?;
    write_book(&quote, "BUILTIN-B")?;
    engine.set_language("en", BASE + 10.0);
    let first = text(&mut engine, 20.0)?;
    write_book(&quote, "BUILTIN-C")?;
    fs::write(
        &custom,
        json!({"states":{"reading":["CUSTOM-1"]}}).to_string(),
    )?;
    let custom_first = text(&mut engine, 30.0)?;
    let custom_second = text(&mut engine, 40.0)?;
    // A different size guarantees a changed fingerprint even on coarse filesystems.
    let tmp = root.join("custom.new");
    fs::write(
        &tmp,
        json!({"states":{"reading":["CUSTOM-REPLACED"]}}).to_string(),
    )?;
    fs::rename(tmp, &custom)?;
    let replacement_first = text(&mut engine, 50.0)?;
    let replacement_second = text(&mut engine, 60.0)?;
    fs::remove_file(custom)?;
    let after_removal = text(&mut engine, 70.0)?;
    Ok(
        json!({"scenario":scenario,"first":first,"customFirst":custom_first,"customSecond":custom_second,"replacementFirst":replacement_first,"replacementSecond":replacement_second,"afterRemoval":after_removal,"draws":engine.rng.calls()}),
    )
}
#[test]
fn builtin_assets_are_frozen_while_custom_quotes_reload() {
    let source = plugin_path().expect("set GEMINI_CHAN_PLUGIN_DIR to the plugin 1.2.0 directory");
    let cases = [
        json!({"scenario":"normal","first":"BUILTIN-A","customFirst":"BUILTIN-A","customSecond":"CUSTOM-1","replacementFirst":"CUSTOM-REPLACED","replacementSecond":"BUILTIN-A","afterRemoval":"BUILTIN-A","draws":36}),
        json!({"scenario":"missing","first":"Reading","customFirst":"CUSTOM-1","customSecond":"CUSTOM-1","replacementFirst":"CUSTOM-REPLACED","replacementSecond":"CUSTOM-REPLACED","afterRemoval":"Reading","draws":34}),
        json!({"scenario":"malformed","first":"Reading","customFirst":"CUSTOM-1","customSecond":"CUSTOM-1","replacementFirst":"CUSTOM-REPLACED","replacementSecond":"CUSTOM-REPLACED","afterRemoval":"Reading","draws":34}),
    ];
    for expected in cases {
        let scenario = expected["scenario"].as_str().unwrap();
        let root = std::env::temp_dir().join(format!(
            "gc-builtin-snapshot-{scenario}-{}",
            std::process::id()
        ));
        fs::create_dir(&root).unwrap();
        let actual = exercise(&root, scenario, &source).unwrap();
        assert_eq!(actual, expected, "{scenario}");
        fs::remove_dir_all(root).unwrap();
    }
}
