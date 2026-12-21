//! The whole application driven with a fake terminal, clock and clipboard over a synthetic
//! plugin: C1 deadlines, C3 silent frames, commands, modals, mouse, graphics and shutdown.

use std::{
    cell::{Cell, RefCell},
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

use gc_engine::{
    clock::LocalClock,
    engine::{
        companion::{Engine, EngineOptions},
        files::EngineFilePaths,
        paths::CompanionPaths,
    },
    random::Mulberry32,
};
use gc_tui::{
    debug_log::{BubbleDebugLogger, CappedJsonlWriter, InputDebugLogger},
    input::TuiAction,
    render::kitty::{DEFAULT_MAX_IMAGES, KittyBox, KittyRenderOptions, KittyRenderer},
    runner::{
        AppSettings, ClipboardSink, ClockSource, RESIZE_SETTLE_MS, TuiApp, TuiOutput, WakeEvent,
    },
    signals::SignalEvent,
    text::{grapheme_width, split_graphemes},
};
use serde_json::{Value, json};

type Result = std::result::Result<(), Box<dyn std::error::Error>>;
const START: f64 = 1_700_000_000_000.0;

#[derive(Clone)]
struct Screen {
    bytes: Rc<RefCell<Vec<u8>>>,
    size: Rc<Cell<(i32, i32)>>,
    /// The cell aspect ratio the terminal reports synchronously; `None` when it does not.
    aspect: Rc<Cell<Option<f64>>>,
    /// Whether the terminal can be asked for its cell size with `CSI 16 t`.
    query: Rc<Cell<bool>>,
}

impl TuiOutput for Screen {
    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.bytes.borrow_mut().extend_from_slice(bytes);
        Ok(())
    }
    fn size(&self) -> (i32, i32) {
        self.size.get()
    }
    fn cell_aspect(&self) -> Option<f64> {
        self.aspect.get()
    }
    fn supports_cell_size_query(&self) -> bool {
        self.query.get()
    }
}

struct Time(Rc<Cell<f64>>);
impl ClockSource for Time {
    fn now_ms(&self) -> f64 {
        self.0.get()
    }
}

struct Clipboard(Rc<RefCell<Vec<String>>>);
impl ClipboardSink for Clipboard {
    fn copy(&mut self, text: &str) {
        self.0.borrow_mut().push(text.to_owned());
    }
}

struct Harness {
    app: TuiApp<Screen>,
    screen: Screen,
    time: Rc<Cell<f64>>,
    copied: Rc<RefCell<Vec<String>>>,
    root: PathBuf,
    /// The image budget before the test renderer replaced the built one.
    default_budget: usize,
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0_u32, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |c, _| {
            (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg())
        })
    })
}

/// An opaque 2x2 RGBA image in one stored deflate block.
fn png(shade: u8) -> Vec<u8> {
    let row = [0, shade, 20, 30, 255, shade, 20, 30, 255];
    let data = [row, row].concat();
    let (a, b) = data.iter().fold((1_u32, 0_u32), |(a, b), &x| {
        let a = (a + u32::from(x)) % 65521;
        (a, (b + a) % 65521)
    });
    let mut zlib = vec![0x78, 0x01, 0x01, 18, 0, !18, 0xff];
    zlib.extend_from_slice(&data);
    zlib.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![137, 80, 78, 71, 13, 10, 26, 10];
    let mut chunk = |kind: &[u8], body: &[u8]| {
        out.extend_from_slice(&u32::try_from(body.len()).unwrap_or(0).to_be_bytes());
        let tagged = [kind, body].concat();
        out.extend_from_slice(&tagged);
        out.extend_from_slice(&crc(&tagged).to_be_bytes());
    };
    chunk(b"IHDR", &[0, 0, 0, 2, 0, 0, 0, 2, 8, 6, 0, 0, 0]);
    chunk(b"IDAT", &zlib);
    chunk(b"IEND", &[]);
    out
}

struct Setup {
    frames: usize,
    renderer: &'static str,
    always_show: bool,
    /// Serve the frames from a 392x252 cache manifest, as extracted clips are.
    wide: bool,
}

const STILL: Setup = Setup {
    frames: 1,
    renderer: "halfblock",
    always_show: true,
    wide: false,
};

/// A version-2 clip cache (392x252) for every action, as extracted clips are.
fn write_wide_cache(cache: &Path, names: &[String]) -> io::Result<()> {
    for id in ["idle", "sleeping", "coding", "petting", "thinking"] {
        let dir = cache.join(id);
        fs::create_dir_all(&dir)?;
        for (shade, name) in (40..).step_by(40).zip(names) {
            fs::write(dir.join(name), png(shade))?;
        }
        let manifest = json!({"version":2,"fps":24,"width":392,"height":252,"frames":names});
        fs::write(dir.join(".manifest.json"), manifest.to_string())?;
    }
    Ok(())
}

fn harness(setup: &Setup) -> std::result::Result<Harness, Box<dyn std::error::Error>> {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "gc-tui-run-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = fs::remove_dir_all(&root);
    let (plugin, runtime, cache) = (root.join("plugin"), root.join("run"), root.join("cache"));
    let states = plugin.join("assets/states");
    let sidecar = plugin.join("sidecars/gemini_chan");
    for dir in [&states, &sidecar, &runtime, &cache] {
        fs::create_dir_all(dir)?;
    }
    let names: Vec<_> = (0..setup.frames).map(|i| format!("f{i}.png")).collect();
    for (shade, name) in (40..).step_by(40).zip(&names) {
        fs::write(states.join(name), png(shade))?;
    }
    let actions: Vec<Value> = [
        ("idle", false),
        ("sleeping", false),
        ("coding", false),
        ("petting", true),
        ("thinking", false),
    ]
    .iter()
    .map(|(id, one_shot)| json!({"id":id,"label":id,"frames":names,"oneShot":one_shot}))
    .collect();
    fs::write(
        sidecar.join("actions.json"),
        Value::from(actions).to_string(),
    )?;

    if setup.wide {
        write_wide_cache(&cache, &names)?;
    }
    let paths = CompanionPaths::new(plugin.clone(), runtime.clone(), cache.clone());
    let mut engine = Engine::new_with_companion_paths(
        EngineOptions {
            plugin,
            cache,
            files: EngineFilePaths {
                hook: paths.hook_state_path.clone(),
                active_conversation: runtime.join("active-conversation.json"),
                telemetry: paths.telemetry_path.clone(),
                quota_snapshot: None,
                hint: paths.hook_hint_path.clone(),
            },
            custom_quotes: None,
            config_output: Some(paths.tui_config_path.clone()),
            saved: json!({}),
            options: json!({"language":"en","skin":"default","renderer":setup.renderer}),
            environment: json!({}),
            now: START,
            clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        },
        Mulberry32::new(1),
        paths,
    )?;
    if setup.always_show {
        engine.set_always_show(true);
    }
    let screen = Screen {
        bytes: Rc::default(),
        size: Rc::new(Cell::new((60, 30))),
        aspect: Rc::default(),
        query: Rc::default(),
    };
    let time = Rc::new(Cell::new(START));
    let copied = Rc::default();
    let settings = AppSettings {
        mouse_enabled: true,
        local_clock: LocalClock::new(jiff::tz::TimeZone::UTC),
        input_log: InputDebugLogger::new(runtime.join("input-debug.log"), true),
        bubble_log: BubbleDebugLogger::new(runtime.join("bubble-debug.log"), true),
    };
    let mut app = TuiApp::new(
        engine,
        screen.clone(),
        Box::new(Time(Rc::clone(&time))),
        Box::new(Clipboard(Rc::clone(&copied))),
        settings,
    );
    let default_budget = app.kitty_max_images();
    app.set_kitty_renderer(KittyRenderer::with_options(
        DEFAULT_MAX_IMAGES,
        |path: &Path| fs::read(path),
    ));
    Ok(Harness {
        app,
        screen,
        time,
        copied,
        root,
        default_budget,
    })
}

impl Harness {
    fn take(&self) -> String {
        String::from_utf8_lossy(&std::mem::take(&mut *self.screen.bytes.borrow_mut())).into_owned()
    }
    fn advance(&mut self, ms: f64) -> io::Result<String> {
        self.time.set(self.time.get() + ms);
        self.app.step()?;
        Ok(self.take())
    }
    fn send(&mut self, bytes: &str) -> io::Result<String> {
        self.app
            .handle(WakeEvent::Stdin(bytes.as_bytes().to_vec()))?;
        self.advance(1.0)
    }
    fn sleep_for(&self) -> f64 {
        self.app.next_deadline(self.time.get()) - self.time.get()
    }
    fn config(&self, key: &str) -> Value {
        self.app.engine().config()[key].clone()
    }
}

#[test]
fn unchanged_frames_are_silent() -> Result {
    for renderer in ["halfblock", "kitty"] {
        let mut h = harness(&Setup { renderer, ..STILL })?;
        assert!(h.advance(0.0)?.contains("\x1b[?2026h"));
        h.advance(0.0)?;
        assert_eq!(h.advance(0.0)?, "", "{renderer}");
        assert_eq!(h.advance(0.0)?, "", "{renderer}");
    }
    Ok(())
}

#[test]
fn sleep_follows_the_active_timers() -> Result {
    let mut still = harness(&STILL)?;
    for _ in 0..3 {
        still.advance(1000.0)?;
    }
    assert!(still.sleep_for() > 100.0, "{}", still.sleep_for());
    assert!(still.sleep_for() <= 2000.0);
    still.app.set_fallback(true);
    assert!(still.sleep_for() <= 500.0);

    let mut moving = harness(&Setup { frames: 3, ..STILL })?;
    moving.advance(0.0)?;
    moving.advance(1.0)?;
    assert!(moving.sleep_for() <= 42.0, "{}", moving.sleep_for());

    let hook = json!({"event":"PreToolUse","state":"coding","eventId":"w","turnId":"t",
        "timestamp":START + 5000.0,"updatedAt":START + 5000.0});
    fs::write(still.root.join("run/state.json"), hook.to_string())?;
    still.app.set_fallback(false);
    still.advance(5000.0)?;
    still.advance(10.0)?;
    let working = still.app.snapshot().is_some_and(|s| s.is_agent_working);
    assert!(working, "the hook file should report work");
    assert!(still.sleep_for() <= 33.0, "{}", still.sleep_for());
    Ok(())
}

#[test]
fn standby_is_idle_and_ends() -> Result {
    let mut h = harness(&Setup {
        frames: 3,
        always_show: false,
        ..STILL
    })?;
    h.advance(0.0)?;
    assert!(h.app.snapshot().is_some_and(|s| !s.character_visible));
    h.advance(100.0)?;
    assert!(h.sleep_for() > 33.0, "{}", h.sleep_for());
    h.send("h")?;
    h.advance(100.0)?;
    assert!(h.app.snapshot().is_some_and(|s| s.character_visible));
    Ok(())
}

#[test]
fn every_action_runs() -> Result {
    use TuiAction as A;
    let mut h = harness(&STILL)?;
    h.advance(0.0)?;
    let now = START + 10.0;
    let scale = h.config("scale");
    h.app.action(A::ScaleUp, now)?;
    assert_ne!(h.config("scale"), scale);
    h.app.action(A::ScaleDown, now)?;
    assert_eq!(h.config("scale"), scale);
    h.app.action(A::ToggleRenderer, now)?;
    assert_eq!(h.config("renderer"), "kitty");
    assert!(h.advance(10.0)?.contains("\x1b_G"));
    h.app.action(A::ToggleRenderer, now)?;
    assert!(h.advance(10.0)?.contains("a=d"), "placements are removed");
    h.app.action(A::ToggleMouse, now)?;
    assert!(!h.app.mouse_enabled());
    assert!(h.take().contains("\x1b[?1000l"));
    h.app.action(A::ToggleMouse, now)?;
    assert!(h.take().contains("\x1b[?1000h"));
    for action in [
        A::ToggleVisibility,
        A::ToggleVisibility,
        A::Pet,
        A::Poke,
        A::Feed,
        A::PinNext,
        A::PinPrev,
        A::Auto,
        A::CycleSkin,
        A::CycleLanguage,
        A::CycleScale,
        A::SetScaleAuto,
        A::SetScale1x,
        A::SetScale2x,
        A::SetScale3x,
        A::SetScale4x,
        A::SetScale5x,
        A::SetScale6x,
        A::ToggleBubbles,
        A::CycleQuotaPool,
        A::RefreshQuota,
        A::CycleToy,
        A::PlayToy,
        A::ToggleHelp,
        A::ToggleHelp,
    ] {
        h.app.action(action, now)?;
        h.advance(10.0)?;
        assert!(!h.app.should_quit(), "{}", action.as_str());
    }
    h.app.action(A::Quit, now)?;
    assert!(h.app.should_quit());
    Ok(())
}

#[test]
fn modals_and_escape_hold() -> Result {
    let mut h = harness(&STILL)?;
    h.advance(0.0)?;
    h.send("m")?;
    assert!(h.app.picker().active);
    h.send("\x1b")?;
    assert!(h.app.picker().active, "a lone ESC is held");
    assert!(h.sleep_for() <= 30.0);
    h.advance(30.0)?;
    assert!(!h.app.picker().active);
    h.send("m")?;
    h.send("j")?;
    h.send("\r")?;
    assert!(!h.app.picker().active);
    assert!(h.config("pinned").is_string());

    h.send("n")?;
    assert!(h.app.name_edit().active);
    h.send("\x15abcd\x7f")?;
    assert_eq!(h.app.name_edit().draft, "abc");
    h.send("\r")?;
    assert!(!h.app.name_edit().active);
    assert_eq!(h.config("playerName"), "abc");

    h.send("q")?;
    assert!(h.app.should_quit());
    let log = fs::read_to_string(h.root.join("run/input-debug.log"))?;
    assert!(log.contains("\"raw\""));
    assert!(log.contains("\"actions\":[\"open_pose_picker\"]"), "{log}");
    assert!(log.contains("\"textEvents\":[{\"type\":\"insert\",\"text\":\"a\"}]"));
    Ok(())
}

#[test]
fn dragging_selects_text_or_grabs_the_sprite() -> Result {
    let mut h = harness(&STILL)?;
    h.advance(0.0)?;
    h.send("\x1b[<0;1;1M")?;
    assert!(h.send("\x1b[<32;20;1M")?.contains("\x1b[0;7m"), "highlight");
    h.send("\x1b[<0;20;1m")?;
    assert_eq!(h.copied.borrow().len(), 1);
    assert!(h.copied.borrow()[0].contains("Gemini"));

    h.send("\x1b[<0;30;10M")?;
    h.send("\x1b[<32;32;12M")?;
    h.send("\x1b[<0;32;12m")?;
    assert_eq!(h.copied.borrow().len(), 1, "a sprite drag copies nothing");
    Ok(())
}

#[test]
fn graphics_errors_upload_and_place_again() -> Result {
    let mut h = harness(&Setup {
        renderer: "kitty",
        ..STILL
    })?;
    assert!(h.advance(0.0)?.contains("a=p"));
    h.advance(0.0)?;
    let missing = h.send("\x1b_Gi=1;ENOENT:gone\x1b\\")?;
    assert!(missing.contains("a=p"), "{missing:?}");
    let memory = h.send("\x1b_Gi=999;ENOMEM:full\x1b\\")?;
    assert!(memory.contains("a=p"), "{memory:?}");

    h.screen.size.set((70, 32));
    h.app.handle(WakeEvent::Signal(SignalEvent::Resize))?;
    h.advance(1.0)?;
    assert!(h.sleep_for() <= 120.0);
    let settled = h.advance(120.0)?;
    assert!(settled.starts_with("\x1b[2J"), "{settled:?}");
    Ok(())
}

#[test]
fn default_image_budget_keeps_a_looping_clip_uploaded() -> Result {
    let h = harness(&STILL)?;
    assert!(h.default_budget >= 288, "{}", h.default_budget);
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&reads);
    let mut kitty = KittyRenderer::with_options(h.default_budget, move |_| {
        counted.fetch_add(1, Ordering::SeqCst);
        Ok(vec![0; 16])
    });
    for pose in 0..39 {
        kitty.preload_frame(Path::new(&format!("first/{pose}.png")), true)?;
    }
    let area = KittyBox {
        row: 1,
        col: 1,
        cols: 40,
        rows: 20,
    };
    // `wave` once, then `idle` looping.
    for (clip, uploads) in [("wave", 120), ("idle", 120), ("idle", 0), ("wave", 0)] {
        let before = reads.load(Ordering::SeqCst);
        for frame in 0..120 {
            let path = PathBuf::from(format!("{clip}/{frame}.png"));
            let shown = kitty.render_frame(&path, area, KittyRenderOptions::default())?;
            assert!(!shown.sequence.contains("d=I"), "{clip}/{frame}");
        }
        assert_eq!(reads.load(Ordering::SeqCst) - before, uploads, "{clip}");
    }
    assert_eq!(kitty.cached_count(), 279);
    Ok(())
}

#[test]
fn shutdown_saves_and_deletes_images() -> Result {
    let mut h = harness(&Setup {
        renderer: "kitty",
        ..STILL
    })?;
    h.advance(0.0)?;
    h.send("p")?;
    h.app.handle(WakeEvent::StdinEof)?;
    assert!(h.app.should_quit());
    h.app.shutdown()?;
    assert!(h.take().contains("a=d"));
    let config: Value =
        serde_json::from_str(&fs::read_to_string(h.root.join("run/tui-config.json"))?)?;
    assert_eq!(config["petCount"].as_f64(), Some(1.0));
    h.app.shutdown()?;
    assert_eq!(h.take(), "");
    Ok(())
}

#[test]
fn debug_log_stops_at_its_cap() -> Result {
    let dir = std::env::temp_dir().join(format!("gc-tui-log-{}", std::process::id()));
    let path = dir.join("log.jsonl");
    let mut writer = CappedJsonlWriter::new(path.clone(), true, 20);
    for _ in 0..10 {
        writer.write(&json!({"a":1}));
    }
    assert_eq!(fs::read_to_string(&path)?.lines().count(), 3);
    CappedJsonlWriter::new(path.clone(), true, 20).write(&json!(1));
    assert_eq!(fs::read_to_string(&path)?.lines().count(), 3);
    CappedJsonlWriter::new(dir.join("off"), false, 20).write(&json!(1));
    assert!(!dir.join("off").exists());
    fs::remove_dir_all(dir)?;
    Ok(())
}

/// The text a terminal shows: cursor moves and printed graphemes, ignoring styles and images.
struct Terminal(Vec<Vec<String>>);

impl Terminal {
    fn new() -> Self {
        Self(vec![vec![" ".to_owned(); 60]; 30])
    }

    fn feed(&mut self, bytes: &str) {
        let (mut row, mut col) = (0, 0);
        let mut rest = bytes;
        while !rest.is_empty() {
            if let Some(apc) = rest.strip_prefix("\x1b_") {
                rest = apc.split_once("\x1b\\").map_or("", |(_, tail)| tail);
            } else if let Some(csi) = rest.strip_prefix("\x1b[") {
                let Some(end) = csi.find(|c: char| ('@'..='~').contains(&c)) else {
                    break;
                };
                if csi[end..].starts_with('H') {
                    let mut at = csi[..end]
                        .split(';')
                        .map(|n| n.parse::<usize>().unwrap_or(1) - 1);
                    (row, col) = (at.next().unwrap_or(0), at.next().unwrap_or(0));
                }
                rest = &csi[end + 1..];
            } else {
                let (text, tail) = rest.split_at(rest.find('\x1b').unwrap_or(rest.len()));
                rest = tail;
                for grapheme in split_graphemes(text) {
                    let width = grapheme_width(grapheme);
                    for offset in 0..width {
                        if let Some(cell) =
                            self.0.get_mut(row).and_then(|r| r.get_mut(col + offset))
                        {
                            if offset == 0 { grapheme } else { "" }.clone_into(cell);
                        }
                    }
                    col += width;
                }
            }
        }
    }

    fn row(&self, row: usize) -> String {
        self.0.get(row).map_or_default(|r| r.concat())
    }

    fn text(&self) -> String {
        (0..self.0.len()).map(|row| self.row(row) + "\n").collect()
    }
}

/// A settled graphics application and the screen it has drawn.
fn graphics(frames: usize) -> std::result::Result<(Harness, Terminal), Box<dyn std::error::Error>> {
    let mut h = harness(&Setup {
        frames,
        renderer: "kitty",
        ..STILL
    })?;
    let mut terminal = Terminal::new();
    for _ in 0..8 {
        terminal.feed(&h.advance(42.0)?);
    }
    Ok((h, terminal))
}

/// The engine serializes `srcWidth`/`srcHeight` as JSON floats (`392.0`); the renderer must
/// still use them instead of its 256x256 fallback.
#[test]
fn engine_float_sprite_sizes_reach_the_kitty_placement() -> Result {
    use TuiAction as A;
    let mut h = harness(&Setup {
        renderer: "kitty",
        wide: true,
        ..STILL
    })?;
    h.screen.size.set((100, 30));
    h.app.handle(WakeEvent::Signal(SignalEvent::Resize))?;
    h.app.action(A::SetScale4x, START + 1.0)?;
    assert_eq!(h.config("scale"), "4x");
    let mut output = h.take();
    for _ in 0..8 {
        output.push_str(&h.advance(42.0)?);
    }
    let layout = h.app.snapshot().map(|snap| snap.pose_layout.clone());
    let layout = layout.unwrap_or_default();
    assert_eq!(layout["srcWidth"], json!(392.0), "{layout}");
    assert_eq!(layout["srcHeight"], json!(252.0), "{layout}");
    // The pane leaves 20 rows for the sprite after the chrome; the 392x252 source keeps its
    // full width (`w=392`) instead of the 256x256 fallback (`c=48`).
    assert!(output.contains("w=392,h=210,c=75,r=20"), "{output:?}");
    assert!(!output.contains("c=48,"), "{output:?}");
    Ok(())
}

const CELL_SIZE_QUERY: &str = "\x1b[16t";
const REAL_ASPECT: f64 = 28.0 / 13.0;
/// Placement of the 392x252 sprite at 4x in the 20 sprite rows of a 100x30 screen.
const PLACED_2_0: &str = "w=392,h=210,c=75,r=20";
const PLACED_REAL: &str = "w=392,h=210,c=80,r=20";
const PLACED_2_4: &str = "w=392,h=210,c=90,r=20";

/// A wide sprite at 4x on a 100x30 Kitty screen, with its first frames not yet drawn.
fn aspect_harness(
    aspect: Option<f64>,
    query: bool,
) -> std::result::Result<Harness, Box<dyn std::error::Error>> {
    let mut h = harness(&Setup {
        renderer: "kitty",
        wide: true,
        ..STILL
    })?;
    h.screen.size.set((100, 30));
    h.screen.aspect.set(aspect);
    h.screen.query.set(query);
    h.app.action(TuiAction::SetScale4x, START)?;
    assert_eq!(h.config("scale"), "4x");
    Ok(h)
}

fn frames(
    h: &mut Harness,
    count: usize,
) -> std::result::Result<String, Box<dyn std::error::Error>> {
    let mut output = h.take();
    for _ in 0..count {
        output.push_str(&h.advance(42.0)?);
    }
    Ok(output)
}

#[test]
fn a_measured_cell_aspect_places_the_sprite_without_a_query() -> Result {
    for query in [true, false] {
        let mut h = aspect_harness(Some(REAL_ASPECT), query)?;
        let output = frames(&mut h, 8)?;
        assert!(output.contains(PLACED_REAL), "{output:?}");
        assert!(!output.contains(PLACED_2_0), "{output:?}");
        assert!(!output.contains(CELL_SIZE_QUERY), "{output:?}");
        // A reply cannot override what the terminal reports.
        h.app.handle(WakeEvent::Stdin(b"\x1b[6;24;10t".to_vec()))?;
        let after = frames(&mut h, 4)?;
        assert!(!after.contains("a=p"), "{after:?}");
    }
    Ok(())
}

#[test]
fn a_cell_size_reply_places_the_sprite_again() -> Result {
    let mut h = aspect_harness(None, true)?;
    let first = frames(&mut h, 8)?;
    assert_eq!(first.matches(CELL_SIZE_QUERY).count(), 1, "{first:?}");
    assert!(first.contains(PLACED_2_0), "{first:?}");

    // `ESC [ 6 ; <height> ; <width> t`: 24 / 10 = 2.4.
    h.app.handle(WakeEvent::Stdin(b"\x1b[6;24;10t".to_vec()))?;
    let after = frames(&mut h, 4)?;
    assert!(after.contains(PLACED_2_4), "{after:?}");
    assert!(!after.contains(PLACED_2_0), "{after:?}");
    assert!(!after.contains(CELL_SIZE_QUERY), "{after:?}");
    assert_eq!(
        h.app.snapshot().map(|snap| snap.config["scale"].clone()),
        Some(json!("4x"))
    );
    Ok(())
}

#[test]
fn a_reply_is_read_while_a_name_or_pose_prompt_is_open() -> Result {
    let reply = || WakeEvent::Stdin(b"\x1b[6;24;10t".to_vec());

    let mut h = aspect_harness(None, true)?;
    frames(&mut h, 4)?;
    h.send("n")?;
    h.app.handle(reply())?;
    let mut after = h.send("\r")?;
    after.push_str(&frames(&mut h, 4)?);
    assert!(after.contains(PLACED_2_4), "{after:?}");

    let mut h = aspect_harness(None, true)?;
    frames(&mut h, 4)?;
    h.send("m")?;
    h.app.handle(reply())?;
    let mut after = h.send("q")?;
    after.push_str(&frames(&mut h, 4)?);
    assert!(after.contains(PLACED_2_4), "{after:?}");
    Ok(())
}

#[test]
fn without_a_reply_the_default_aspect_stays_and_the_query_is_not_repeated() -> Result {
    let mut h = aspect_harness(None, true)?;
    let first = frames(&mut h, 8)?;
    assert_eq!(first.matches(CELL_SIZE_QUERY).count(), 1, "{first:?}");
    assert!(first.contains(PLACED_2_0), "{first:?}");
    let later = frames(&mut h, 24)?;
    assert!(!later.contains(CELL_SIZE_QUERY), "{later:?}");
    assert!(
        !later.contains(PLACED_REAL) && !later.contains(PLACED_2_4),
        "{later:?}"
    );

    let mut quiet = aspect_harness(None, false)?;
    let output = frames(&mut quiet, 8)?;
    assert!(!output.contains(CELL_SIZE_QUERY), "{output:?}");
    assert!(output.contains(PLACED_2_0), "{output:?}");
    Ok(())
}

#[test]
fn a_settled_resize_asks_for_the_cell_size_once_more() -> Result {
    let mut h = aspect_harness(None, true)?;
    let first = frames(&mut h, 8)?;
    assert_eq!(first.matches(CELL_SIZE_QUERY).count(), 1, "{first:?}");

    h.app.handle(WakeEvent::Signal(SignalEvent::Resize))?;
    let waiting = h.advance(1.0)?;
    assert!(!waiting.contains(CELL_SIZE_QUERY), "{waiting:?}");
    let settled = h.advance(RESIZE_SETTLE_MS)?;
    assert_eq!(settled.matches(CELL_SIZE_QUERY).count(), 1, "{settled:?}");
    let next = frames(&mut h, 8)?;
    assert!(!next.contains(CELL_SIZE_QUERY), "{next:?}");
    Ok(())
}

#[test]
fn frame_advances_emit_only_graphics() -> Result {
    let (mut h, mut terminal) = graphics(3)?;
    let shown = terminal.text();
    assert!(shown.contains("Gemini-chan"), "{shown}");
    let mut placed = 0;
    for _ in 0..12 {
        let out = h.advance(42.0)?;
        assert!(!out.contains("\x1b[0"), "text was redrawn: {out:?}");
        placed += usize::from(out.contains("a=p"));
        terminal.feed(&out);
    }
    assert!(placed > 0);
    assert_eq!(terminal.text(), shown);
    Ok(())
}

#[test]
fn chrome_changes_reach_a_graphics_screen() -> Result {
    use TuiAction as A;
    let (mut h, mut terminal) = graphics(3)?;
    let step = |h: &mut Harness, terminal: &mut Terminal, keys: &str| -> io::Result<String> {
        let out = h.send(keys)?;
        terminal.feed(&out);
        Ok(out)
    };
    let act = |h: &mut Harness, terminal: &mut Terminal, action: A| -> io::Result<()> {
        h.app.action(action, h.time.get())?;
        terminal.feed(&h.take());
        terminal.feed(&h.advance(1.0)?);
        Ok(())
    };

    // Name editor.
    step(&mut h, &mut terminal, "n")?;
    step(&mut h, &mut terminal, "\x15zed")?;
    assert!(terminal.text().contains("> zed"), "{}", terminal.text());
    step(&mut h, &mut terminal, "\r")?;
    assert!(!terminal.text().contains("> zed"), "{}", terminal.text());

    // Picker: the footer hint follows the editing mode.
    let footer = terminal.row(29);
    step(&mut h, &mut terminal, "m")?;
    let normal = terminal.row(29);
    assert_ne!(normal, footer);
    step(&mut h, &mut terminal, "i")?;
    assert_ne!(terminal.row(29), normal);
    step(&mut h, &mut terminal, "\x1b")?;
    terminal.feed(&h.advance(30.0)?);
    step(&mut h, &mut terminal, "\x1b")?;
    terminal.feed(&h.advance(30.0)?);
    assert!(!h.app.picker().active);
    assert_eq!(terminal.row(29), footer);

    // Configuration, bubble and pose.
    for action in [A::ToggleMouse, A::Pet, A::ToggleBubbles, A::CycleScale] {
        let before = terminal.text();
        act(&mut h, &mut terminal, action)?;
        assert_ne!(terminal.text(), before, "{}", action.as_str());
    }

    // Selection highlight and its removal, with mouse reporting back on.
    act(&mut h, &mut terminal, A::ToggleMouse)?;
    step(&mut h, &mut terminal, "\x1b[<0;1;1M")?;
    assert!(step(&mut h, &mut terminal, "\x1b[<32;20;1M")?.contains("\x1b[0;7m"));
    let out = step(&mut h, &mut terminal, "\x1b[<0;20;1m")?;
    assert!(
        !out.contains("\x1b[0;7m") && out.contains("\x1b[1;1H"),
        "{out:?}"
    );

    // Standby replaces the pane, and the graphics frame blanks its text again.
    let visible = terminal.row(14);
    act(&mut h, &mut terminal, A::ToggleVisibility)?;
    assert!(h.app.snapshot().is_some_and(|s| !s.character_visible));
    let standby = terminal.text();
    act(&mut h, &mut terminal, A::ToggleVisibility)?;
    assert_ne!(terminal.text(), standby);
    assert_eq!(terminal.row(14), visible);
    Ok(())
}

#[test]
fn the_working_sweep_keeps_moving() -> Result {
    let (mut h, _) = graphics(3)?;
    let now = h.time.get();
    let hook = json!({"event":"PreToolUse","state":"coding","eventId":"w","turnId":"t",
        "timestamp":now,"updatedAt":now});
    fs::write(h.root.join("run/state.json"), hook.to_string())?;
    h.advance(10.0)?;
    h.advance(10.0)?;
    assert!(h.app.snapshot().is_some_and(|s| s.is_agent_working));
    for _ in 0..4 {
        let out = h.advance(66.0)?;
        assert!(out.contains("\x1b[0;38;"), "{out:?}");
    }
    Ok(())
}

#[test]
fn unreadable_and_recovered_frames_replace_the_pane() -> Result {
    let (mut h, mut terminal) = graphics(3)?;
    h.app
        .set_kitty_renderer(KittyRenderer::with_options(DEFAULT_MAX_IMAGES, |_| {
            Err(io::Error::from(io::ErrorKind::NotFound))
        }));
    terminal.feed(&h.advance(42.0)?);
    assert!(
        terminal.text().contains("(missing frame asset)"),
        "{}",
        terminal.text()
    );
    assert!(terminal.text().contains("Gemini-chan"));
    h.app.set_kitty_renderer(KittyRenderer::new());
    terminal.feed(&h.advance(42.0)?);
    assert!(!terminal.text().contains("(missing"), "{}", terminal.text());

    // Halfblock cells are blanked when graphics take over again.
    for halfblock in [true, false] {
        h.app.action(TuiAction::ToggleRenderer, h.time.get())?;
        terminal.feed(&h.advance(42.0)?);
        assert_eq!(terminal.text().contains(['▀', '▄']), halfblock);
    }
    Ok(())
}
