//! Switching the extracted frame cache at runtime and showing status bubbles.
use gc_engine::{
    clock::LocalClock,
    engine::{
        companion::{Engine, EngineOptions},
        files::EngineFilePaths,
    },
    random::Mulberry32,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const ACTIONS_JSON: &str = include_str!("../../gc-frames/tests/vectors/actions.json");
const NOW: f64 = 1_780_315_200_000.0;

/// A synthetic plugin and two extracted caches (`frames`, `frames-hq`) for every action.
struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(name: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let root =
            std::env::temp_dir().join(format!("gc-frame-cache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let sidecar = root.join("plugin/sidecars/gemini_chan");
        std::fs::create_dir_all(&sidecar)?;
        std::fs::write(sidecar.join("actions.json"), ACTIONS_JSON)?;
        let actions: Vec<Value> = serde_json::from_str(ACTIONS_JSON)?;
        for cache in ["frames", "frames-hq"] {
            for id in actions.iter().filter_map(|a| a["id"].as_str()) {
                let dir = root.join(cache).join(id);
                std::fs::create_dir_all(&dir)?;
                std::fs::write(dir.join("001.png"), b"frame")?;
                std::fs::write(dir.join("002.png"), b"frame")?;
                std::fs::write(
                    dir.join(".manifest.json"),
                    json!({"version":2,"fps":24,"frames":["001.png","002.png"]}).to_string(),
                )?;
            }
        }
        Ok(Self { root })
    }

    fn cache(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn engine(&self, options: Value) -> Result<Engine<Mulberry32>, Box<dyn std::error::Error>> {
        self.engine_saved(json!({}), options)
    }

    fn engine_saved(
        &self,
        saved: Value,
        options: Value,
    ) -> Result<Engine<Mulberry32>, Box<dyn std::error::Error>> {
        let files = EngineFilePaths {
            hook: self.root.join("state.json"),
            active_conversation: self.root.join("active-conversation.json"),
            telemetry: self.root.join("cli-telemetry.json"),
            quota_snapshot: None,
            hint: self.root.join("tui-hook-hint.json"),
        };
        Engine::new(
            EngineOptions {
                plugin: self.root.join("plugin"),
                cache: self.cache("frames"),
                files,
                custom_quotes: None,
                config_output: None,
                saved,
                options,
                environment: json!({}),
                now: NOW,
                clock: LocalClock::new(jiff::tz::TimeZone::UTC),
            },
            Mulberry32::new(1),
        )
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn all_below(paths: &[PathBuf], root: &Path) -> bool {
    !paths.is_empty() && paths.iter().all(|path| path.starts_with(root))
}

#[test]
fn set_frame_cache_dir_switches_current_and_pending_frames() -> TestResult {
    let fixture = Fixture::new("switch")?;
    let (standard, hq) = (fixture.cache("frames"), fixture.cache("frames-hq"));
    let mut engine = fixture.engine(
        json!({"transitionMode":"loop-end","language":"en","skin":"default","renderer":"halfblock"}),
    )?;
    let tick = engine.tick(NOW, &mut |_, _| false)?;
    assert!(all_below(&tick.snapshot.frame_paths, &standard));
    assert!(
        !engine.set_frame_cache_dir(standard.clone()),
        "unchanged cache"
    );

    // Work that starts in the middle of the idle loop waits for the loop boundary.
    std::fs::write(
        fixture.root.join("state.json"),
        json!({"latestConversationId":"conv","sessions":{"conv":{"conversationId":"conv","event":"PreToolUse","state":"coding","turnId":"turn","updatedAt":NOW}}})
            .to_string(),
    )?;
    let tick = engine.tick(NOW + 10.0, &mut |_, _| false)?;
    assert_eq!(tick.snapshot.pose, "idle");
    assert_eq!(tick.snapshot.pending_pose.as_deref(), Some("coding"));
    assert!(all_below(&tick.snapshot.pending_frame_paths, &standard));

    assert!(engine.set_frame_cache_dir(hq.clone()));
    assert!(!engine.set_frame_cache_dir(hq.clone()), "already switched");
    let tick = engine.tick(NOW + 30.0, &mut |_, _| false)?;
    assert!(all_below(&tick.snapshot.frame_paths, &hq));
    assert!(
        tick.snapshot
            .frame_path
            .is_some_and(|path| path.starts_with(&hq))
    );
    assert!(tick.snapshot.frame_index < tick.snapshot.frame_count);
    assert_eq!(tick.snapshot.pose, "idle");
    assert_eq!(tick.snapshot.pending_pose.as_deref(), Some("coding"));
    assert!(all_below(&tick.snapshot.pending_frame_paths, &hq));

    assert!(engine.set_frame_cache_dir(standard.clone()));
    let tick = engine.tick(NOW + 40.0, &mut |_, _| false)?;
    assert!(all_below(&tick.snapshot.frame_paths, &standard));
    Ok(())
}

#[test]
fn show_status_bubble_displays_text_unless_bubbles_are_off() -> TestResult {
    let fixture = Fixture::new("bubble")?;
    let mut engine = fixture.engine(json!({"language":"en","skin":"default"}))?;
    engine.tick(NOW, &mut |_, _| false)?;
    engine.show_status_bubble("Preparing 1/2".into(), NOW + 10.0, 5000.0);
    let tick = engine.tick(NOW + 20.0, &mut |_, _| false)?;
    let bubble = tick.snapshot.bubble.ok_or("status bubble missing")?;
    assert_eq!(bubble["text"], "Preparing 1/2");

    let mut quiet = fixture.engine_saved(
        json!({"showBubble":false}),
        json!({"language":"en","skin":"default"}),
    )?;
    quiet.tick(NOW, &mut |_, _| false)?;
    quiet.show_status_bubble("hidden".into(), NOW + 10.0, 5000.0);
    let tick = quiet.tick(NOW + 20.0, &mut |_, _| false)?;
    assert!(
        tick.snapshot
            .bubble
            .is_none_or(|bubble| bubble["text"] != "hidden")
    );
    Ok(())
}
