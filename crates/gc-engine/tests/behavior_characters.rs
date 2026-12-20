//! Engine behavior with two characters: model-linked switching, pose pools, quotes and duets.
//! Uses a synthetic plugin and frame cache; needs neither Node nor an installed plugin.
use gc_engine::{
    clock::LocalClock,
    engine::{
        companion::{Engine, EngineOptions, QuotaSource, Tick},
        files::EngineFilePaths,
    },
    frames::characters::{CharacterId, claude_media_action},
    random::Mulberry32,
    sources::quota_poller::CurrentQuota,
};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const NOW: f64 = 1_780_315_200_000.0;
const ACTIONS: [&str; 12] = [
    "idle", "thinking", "coding", "reading", "running", "wrench", "error", "petting", "wave",
    "sleeping", "music", "dangling",
];

/// The Gemini 5h fraction; Claude's pools stay full.
#[derive(Clone)]
struct Quota(Rc<Cell<f64>>);
impl QuotaSource for Quota {
    fn current(&mut self, now: f64) -> CurrentQuota {
        CurrentQuota {
            quota: Some(json!({"available":true,"windows":{
                "gemini5h":{"fraction":self.0.get()},"claude5h":{"fraction":0.9}}})),
            quota_updated_at: Some(now),
            stale: false,
        }
    }
    fn refresh(&mut self) {}
}

fn put(path: &Path, content: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, content)
}

/// An extracted clip of `frames` frames at 24 fps.
fn clip(dir: &Path, frames: usize) -> std::io::Result<()> {
    let names: Vec<_> = (0..frames).map(|n| format!("{n:03}.png")).collect();
    for name in &names {
        put(&dir.join(name), b"")?;
    }
    let manifest = json!({"version":2,"fps":24,"width":392,"height":252,"frames":names});
    put(&dir.join(".manifest.json"), manifest.to_string().as_bytes())
}

/// A directory removed on drop.
struct Root(PathBuf);
impl Root {
    fn new() -> std::io::Result<Self> {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("gc-cast-{}-{next}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path)?;
        Ok(Self(path))
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct Fixture {
    root: Root,
    engine: Engine<Mulberry32>,
    quota: Quota,
}

impl Fixture {
    fn new(options: &Value) -> Result<Self, Box<dyn std::error::Error>> {
        let root = Root::new()?;
        let plugin = root.path().join("plugin");
        let actions: Vec<Value> = ACTIONS
            .iter()
            .map(|id| json!({"id":id,"label":id,"frames":[format!("{id}.png")],"frameMs":1000}))
            .collect();
        put(
            &plugin.join("sidecars/gemini_chan/actions.json"),
            Value::from(actions).to_string().as_bytes(),
        )?;
        for id in ACTIONS {
            put(&plugin.join(format!("assets/states/{id}.png")), b"")?;
        }
        let claude = plugin.join("assets/characters/claude");
        for id in ACTIONS {
            let media = CharacterId::Claude.media_id(id);
            for frame in claude_media_action(media).frames.unwrap_or_default() {
                put(&claude.join("states").join(frame), b"")?;
            }
        }
        put(
            &claude.join("quotes.json"),
            br#"{"states":{"idle":["I saved you a spot."],"coding":["One line at a time."],
                "thinking":["Let me think."],"running":["In progress."]},
                "ambient":["I saved you a spot."],"pout":{"work":"What number?","idle":"My ribbon."}}"#,
        )?;
        let cache = root.path().join("cache");
        for scene in ["highfive", "parallel", "relief"] {
            clip(&cache.join("_duets").join(scene), 120)?;
        }
        let mut options = options.clone();
        options["skin"] = json!("default");
        options["renderer"] = json!("halfblock");
        let mut engine = Engine::new(
            EngineOptions {
                plugin,
                cache,
                files: EngineFilePaths {
                    hook: root.path().join("state.json"),
                    active_conversation: root.path().join("active-conversation.json"),
                    telemetry: root.path().join("cli-telemetry.json"),
                    quota_snapshot: None,
                    hint: root.path().join("tui-hook-hint.json"),
                },
                custom_quotes: None,
                config_output: Some(root.path().join("tui-config.json")),
                saved: json!({}),
                options,
                environment: json!({}),
                now: NOW,
                clock: LocalClock::new(jiff::tz::TimeZone::UTC),
            },
            Mulberry32::new(1),
        )?;
        let quota = Quota(Rc::new(Cell::new(0.8)));
        engine.set_quota_source(quota.clone());
        Ok(Self {
            root,
            engine,
            quota,
        })
    }

    fn sessions(&self, sessions: &Value) -> TestResult {
        put(
            &self.root.path().join("state.json"),
            json!({"latestConversationId":"conv","sessions":sessions})
                .to_string()
                .as_bytes(),
        )?;
        Ok(())
    }

    fn hook(&self, model: &str, state: &str, at: f64) -> TestResult {
        self.sessions(
            &json!({"conv":{"conversationId":"conv","mainConversation":true,
            "turnId":"turn","event":"PreToolUse","state":state,"modelSlug":model,
            "updatedAt":NOW + at}}),
        )
    }

    fn tick(&mut self, offset: f64) -> Result<Tick, Box<dyn std::error::Error>> {
        self.engine
            .tick_with_presence(NOW + offset, true, &mut |_, _| false)
            .map_err(|_| "tick".into())
    }

    fn frame_dir(&self, tick: &Tick) -> String {
        let frame: PathBuf = tick.frame.clone().unwrap_or_default();
        frame
            .parent()
            .and_then(|dir| dir.strip_prefix(self.root.path()).ok())
            .map_or_else(String::new, |dir| dir.to_string_lossy().into_owned())
    }
}

#[test]
fn the_conversation_model_selects_the_character() -> TestResult {
    let mut f = Fixture::new(&json!({"language":"en","transitionMode":"immediate"}))?;
    let tick = f.tick(0.0)?;
    assert_eq!(tick.snapshot.character["id"], "gemini");
    f.hook("claude-sonnet-5-5", "idle", 100.0)?;
    let tick = f.tick(100.0)?;
    assert_eq!(
        tick.snapshot.character,
        json!({"id":"claude","mode":"auto","name":"Claude-chan","duet":null})
    );
    assert!(
        f.frame_dir(&tick)
            .starts_with("plugin/assets/characters/claude"),
        "{}",
        f.frame_dir(&tick)
    );
    // A third-party model shows the default character.
    f.hook("gpt-oss-120b", "idle", 30_000.0)?;
    let tick = f.tick(30_000.0)?;
    assert_eq!(tick.snapshot.character["id"], "gemini");
    assert!(f.frame_dir(&tick).starts_with("plugin/assets/states"));
    Ok(())
}

#[test]
fn a_fixed_mode_is_persisted_and_ignores_the_model() -> TestResult {
    let mut f = Fixture::new(&json!({"language":"en","transitionMode":"immediate"}))?;
    f.tick(0.0)?;
    assert_eq!(f.engine.character_actions().len(), ACTIONS.len());
    f.engine.handle_action("cycle_character", NOW);
    f.engine.handle_action("cycle_character", NOW);
    assert_eq!(f.engine.character(), CharacterId::Claude);
    // `music` and `wrench` have no Claude-chan art, so pose menus leave them out.
    let listed: Vec<_> = f
        .engine
        .character_actions()
        .iter()
        .filter_map(|a| a["id"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(
        listed,
        [
            "idle", "thinking", "coding", "reading", "running", "error", "petting", "wave",
            "sleeping"
        ]
    );
    f.hook("gemini-4-neon", "idle", 100.0)?;
    let tick = f.tick(100.0)?;
    assert_eq!(tick.snapshot.character["id"], "claude");
    assert_eq!(tick.snapshot.character["mode"], "claude");
    f.engine.service_persist(NOW + 1_000_000.0);
    let saved = std::fs::read_to_string(f.root.path().join("tui-config.json"))?;
    assert_eq!(
        serde_json::from_str::<Value>(&saved)?["characterMode"],
        "claude"
    );
    f.engine.set_character_mode("nobody", NOW);
    assert_eq!(f.engine.character(), CharacterId::Claude);
    Ok(())
}

#[test]
fn claude_uses_her_own_quotes_and_work_pool() -> TestResult {
    let options = json!({"language":"en","characterMode":"claude","transitionMode":"immediate"});
    let mut f = Fixture::new(&options)?;
    for id in ["coding", "coding_laptop", "coding_glasses"] {
        put(
            &f.root
                .path()
                .join(format!("plugin/assets/characters/claude/videos/{id}.webm")),
            b"v",
        )?;
        clip(&f.root.path().join("cache/_characters/claude").join(id), 4)?;
    }
    // The pools are built from the clips present when the character is applied.
    f.engine.set_character_mode("gemini", NOW);
    f.engine.set_character_mode("claude", NOW);
    let mut poses = std::collections::BTreeSet::new();
    for step in 0..12 {
        let at = f64::from(step) * 6_000.0;
        f.hook("claude-sonnet-5-5", "coding", at)?;
        let tick = f.tick(at)?;
        assert_eq!(
            f.frame_dir(&tick),
            format!("cache/_characters/claude/{}", tick.pose)
        );
        poses.insert(tick.pose);
    }
    assert_eq!(
        poses.into_iter().collect::<Vec<_>>(),
        ["coding", "coding_glasses", "coding_laptop"]
    );
    f.engine.handle_action("auto", NOW + 80_000.0);
    f.engine.handle_action("pet", NOW + 90_000.0);
    // Outside Korean the lines come from the plugin's Claude-chan book, never Gemini-chan's.
    let text = f.tick(90_000.0)?.bubble.map(|b| b["text"].clone());
    let lines = [
        "I saved you a spot.",
        "One line at a time.",
        "petting",
        "What number?",
    ];
    assert!(
        text.as_ref()
            .and_then(Value::as_str)
            .is_some_and(|text| lines.contains(&text)),
        "{text:?}"
    );

    let mut f = Fixture::new(&json!({"language":"ko","characterMode":"claude"}))?;
    let text = f.tick(0.0)?.bubble.map(|b| b["text"].clone());
    let book: Value = serde_json::from_str(include_str!("../data/quotes-claude-ko.json"))?;
    let known = text.as_ref().and_then(Value::as_str).is_some_and(|text| {
        let flat = book.to_string().replace("{?name:{name}님, }", "");
        flat.contains(text)
    });
    assert!(known, "{text:?}");
    Ok(())
}

#[test]
fn switching_characters_plays_a_highfive_then_resumes_the_pose() -> TestResult {
    let mut f = Fixture::new(&json!({"language":"en","transitionMode":"immediate"}))?;
    f.hook("gemini-4-neon", "idle", 0.0)?;
    assert_eq!(f.tick(0.0)?.snapshot.character["duet"], Value::Null);
    f.hook("claude-sonnet-5-5", "idle", 1_000.0)?;
    let tick = f.tick(1_000.0)?;
    assert_eq!(tick.snapshot.character["duet"], "highfive");
    assert_eq!(f.frame_dir(&tick), "cache/_duets/highfive");
    assert_eq!((tick.frame_index, tick.frame_count), (0, 120));
    assert_eq!(tick.snapshot.pose_layout["srcWidth"], json!(392.0));
    let next = f.engine.next_wake_at(NOW + 1_000.0).ok_or("no deadline")?;
    assert!(next - NOW - 1_000.0 <= 42.0, "{next}");
    let tick = f.tick(3_500.0)?;
    assert_eq!(tick.frame_index, 60);
    // The last frame holds until the duet's 5.2 seconds are over.
    assert_eq!(f.tick(6_100.0)?.frame_index, 119);
    let tick = f.tick(6_200.0)?;
    assert_eq!(tick.snapshot.character["duet"], Value::Null);
    assert!(
        f.frame_dir(&tick)
            .starts_with("plugin/assets/characters/claude")
    );
    // A switch inside the cooldown does not replay it.
    f.hook("gemini-4-neon", "idle", 7_000.0)?;
    assert_eq!(f.tick(7_000.0)?.snapshot.character["duet"], Value::Null);
    Ok(())
}

#[test]
fn an_error_aborts_the_duet() -> TestResult {
    let mut f = Fixture::new(&json!({"language":"en","transitionMode":"immediate"}))?;
    f.hook("gemini-4-neon", "idle", 0.0)?;
    f.tick(0.0)?;
    f.hook("claude-sonnet-5-5", "idle", 1_000.0)?;
    assert_eq!(f.tick(1_000.0)?.snapshot.character["duet"], "highfive");
    f.sessions(
        &json!({"conv":{"conversationId":"conv","mainConversation":true,
        "turnId":"turn","event":"PostToolUse","state":"error","modelSlug":"claude-sonnet-5-5",
        "errorUntil":NOW + 5_000.0,"updatedAt":NOW + 2_000.0}}),
    )?;
    let tick = f.tick(2_000.0)?;
    assert_eq!(tick.pose, "error");
    assert_eq!(tick.snapshot.character["duet"], Value::Null);
    Ok(())
}

#[test]
fn an_exhausted_quota_hands_over_with_relief_and_concurrent_work_with_parallel() -> TestResult {
    let mut f = Fixture::new(&json!({"language":"en","transitionMode":"immediate"}))?;
    f.hook("gemini-4-neon", "idle", 0.0)?;
    f.tick(0.0)?;
    f.quota.0.set(0.0);
    f.hook("claude-sonnet-5-5", "idle", 1_000.0)?;
    assert_eq!(f.tick(1_000.0)?.snapshot.character["duet"], "relief");

    let mut f = Fixture::new(&json!({"language":"en","transitionMode":"immediate"}))?;
    let session = |id: &str, model: &str, at: f64| {
        json!({"conversationId":id,"mainConversation":true,"turnId":"turn",
            "event":"PreToolUse","state":"coding","modelSlug":model,"updatedAt":NOW + at})
    };
    f.sessions(&json!({"conv":session("conv", "gemini-4-neon", 0.0)}))?;
    f.tick(0.0)?;
    f.sessions(&json!({"conv":session("conv", "gemini-4-neon", 1_000.0),
        "other":session("other", "claude-opus-5-5", 900.0)}))?;
    assert_eq!(f.tick(1_000.0)?.snapshot.character["duet"], "parallel");
    Ok(())
}
