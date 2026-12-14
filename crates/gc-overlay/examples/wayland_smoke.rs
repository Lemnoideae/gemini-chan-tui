//! Live compositor smoke test for the three overlay windows.
//!
//! `cargo run --release -p gc-overlay --example wayland_smoke -- --seconds 30`
//!
//! Uses the installed plugin assets with a temporary runtime directory, so saved
//! overlay settings are never modified. A fixed script cycles poses, skins, ring
//! modes, the layer and character visibility, then stays idle. Commit counts and RSS go to stderr.
//!
//! The windows react to the pointer. `--menu-demo` replaces the script with a
//! programmatic walk through the context menu, and `--menu-mode
//! <catcher|focus-grab>` selects how menus are dismissed. `--interactive` runs
//! without any script, for manual pointer checks.

use std::{
    error::Error,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use calloop::{
    EventLoop, Interest, Mode, PostAction,
    generic::Generic,
    timer::{TimeoutAction, Timer},
};
use gc_core::paths::Paths;
use gc_engine::{
    clock::LocalClock,
    engine::{companion::EngineOptions, files::EngineFilePaths, paths::CompanionPaths},
    random::Mulberry32,
    sources::PresenceSource,
};
use gc_overlay::{
    cli::MenuMode,
    controller::{Command, Controller},
    geometry::ring_visible_rect,
    hud::HudRenderer,
    input::{Button, ButtonPress, Cursor, DragContext, Effect, Input, Target, hover_cursor},
    menu::build_menu_spec,
    rings::{RingDrawKey, RingKind, RingRenderer},
    shadow,
    sprite::{CacheKey, CachedImage, RenderCache, Sprite},
    surfaces::{LayoutOptions, SurfaceLayout, Window, layout},
    wayland::{
        CommitCounts, LayerWindow, PointerKind, SpriteFrame, SpriteSurfaces, UiEvent, WaylandClient,
    },
};
use serde_json::{Value, json};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const TICK: Duration = Duration::from_millis(250);
/// Time after which the script makes no further changes.
const IDLE_FROM: f64 = 23.0;

struct Present;
impl PresenceSource for Present {
    fn is_present(&mut self, _: f64, _: Option<&Value>, _: Option<&Value>) -> bool {
        true
    }
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64() * 1000.0)
}

fn controller(runtime: &std::path::Path) -> Result<Controller<Mulberry32>> {
    let host = Paths::from_env().ok_or("missing home directory")?;
    let mut paths = CompanionPaths::new(
        host.plugin_dir,
        runtime.to_owned(),
        host.frame_cache_dir.clone(),
    );
    paths.skin_packs_dir = host.skin_packs_dir;
    let files = EngineFilePaths {
        hook: paths.hook_state_path.clone(),
        active_conversation: runtime.join("active-conversation.json"),
        telemetry: paths.telemetry_path.clone(),
        quota_snapshot: Some(paths.quota_snapshot_path.clone()),
        hint: paths.hook_hint_path.clone(),
    };
    let input = EngineOptions {
        plugin: paths.plugin_dir.clone(),
        cache: paths.frame_cache_dir.clone(),
        files,
        custom_quotes: None,
        config_output: None,
        saved: json!({}),
        options: json!({"skin":"default","language":"ko"}),
        environment: json!({}),
        now: now_ms(),
        clock: LocalClock::new(jiff::tz::TimeZone::system()),
    };
    let overrides = json!({
        "alwaysShow": true,
        "showCharacter": true,
        "showBubble": true,
        "ctxRingDisplay": "always",
        "quotaRingDisplay": "always",
    });
    let mut controller = Controller::new(input, Mulberry32::new(1), paths, &overrides, None)?;
    controller.engine_mut().set_presence_source(Present);
    Ok(controller)
}

fn rings_config(mode: &str) -> Command {
    Command::SetConfig(json!({"ctxRingDisplay": mode, "quotaRingDisplay": mode}))
}

struct Ring {
    kind: RingKind,
    window: LayerWindow,
    key: Option<RingDrawKey>,
    generation: u64,
    card_open: bool,
}

/// Work waiting for the next loop iteration.
struct Due {
    tick: bool,
    redraw: bool,
}

struct App {
    client: WaylandClient,
    controller: Controller<Mulberry32>,
    hud: HudRenderer,
    renderer: RingRenderer,
    sprite_surfaces: SpriteSurfaces,
    character: LayerWindow,
    rings: [Ring; 2],
    cache: RenderCache,
    frame: Option<(String, (u32, u32))>,
    frame_generation: u64,
    revealed: bool,
    step: usize,
    input: Input,
    drag_margins: [Option<(i32, i32)>; 3],
    menu_mode: MenuMode,
    demo_step: usize,
    quit: bool,
    due: Due,
    error: Option<String>,
}

/// Scale of a window as the value the renderers and the layout both use.
fn device_scale(client: &WaylandClient, window: &LayerWindow) -> Result<f32> {
    Ok(f32::from(u16::try_from(client.window_scale120(window))?) / 120.0)
}

impl App {
    fn layout_for(&self, window: &LayerWindow) -> Result<(SurfaceLayout, f32)> {
        let snapshot = self.controller.snapshot().ok_or("missing snapshot")?;
        let scale = device_scale(&self.client, window)?;
        let frame_size = match &self.frame {
            Some((_, (width, height))) => Some((i32::try_from(*width)?, i32::try_from(*height)?)),
            None => None,
        };
        let options = LayoutOptions {
            output: self.client.window_output_size(window),
            scale: f64::from(scale),
            frame_size,
            rings_revealed: self.revealed,
            context_card: self.rings[0].card_open,
            quota_card: self.rings[1].card_open,
            drag_margins: self.drag_margins,
        };
        Ok((
            layout(snapshot, options).ok_or("invalid surface layout")?,
            scale,
        ))
    }

    fn load_frame(&mut self) -> Result<()> {
        let path = self
            .controller
            .snapshot()
            .and_then(|snapshot| snapshot["framePath"].as_str())
            .filter(|path| !path.is_empty());
        if path != self.frame.as_ref().map(|(old, _)| old.as_str()) {
            self.frame = match path {
                Some(path) => {
                    let sprite = Sprite::load(path.as_ref())?;
                    let dimensions = sprite.dimensions();
                    let owned = path.to_owned();
                    self.cache
                        .insert(CacheKey::Sprite(path.into()), CachedImage::Sprite(sprite));
                    Some((owned, dimensions))
                }
                None => None,
            };
            self.frame_generation += 1;
        }
        Ok(())
    }

    fn render(&mut self) -> Result<()> {
        self.load_frame()?;
        let snapshot = self
            .controller
            .snapshot()
            .ok_or("missing snapshot")?
            .clone();

        let (surfaces, scale) = self.layout_for(&self.character)?;
        let geometry: &Window = &surfaces.character;
        let (width, height) = geometry.size;
        self.hud
            .render(&snapshot, width, height, scale)
            .ok_or("HUD allocation failed")?;
        let generation = self.hud.generation();
        let pixmap = self
            .hud
            .render(&snapshot, width, height, scale)
            .ok_or("HUD allocation failed")?;
        self.client
            .present(&mut self.character, geometry, pixmap, generation)?;
        match (&self.frame, surfaces.sprite) {
            (Some((path, _)), Some(placement)) if geometry.visible => {
                let preset = shadow::preset(
                    snapshot["overlayConfig"]["shadow"]
                        .as_str()
                        .unwrap_or("medium"),
                );
                let frame = SpriteFrame {
                    path: path.as_ref(),
                    generation: self.frame_generation,
                };
                self.client.present_sprite(
                    &self.character,
                    &mut self.sprite_surfaces,
                    &frame,
                    placement,
                    preset,
                    &mut self.cache,
                )?;
            }
            _ => self
                .client
                .clear_sprite(&self.character, &mut self.sprite_surfaces),
        }

        for index in 0..self.rings.len() {
            let (surfaces, scale) = self.layout_for(&self.rings[index].window)?;
            let ring = &mut self.rings[index];
            let geometry = match ring.kind {
                RingKind::Context => &surfaces.context,
                RingKind::Quota => &surfaces.quota,
            };
            let key = RingDrawKey::new(&snapshot, ring.kind, ring.card_open, scale);
            if ring.key.as_ref() != Some(&key) {
                ring.key = Some(key);
                ring.generation += 1;
            }
            let pixmap = self
                .renderer
                .render(&snapshot, ring.kind, ring.card_open, scale)
                .ok_or("ring allocation failed")?;
            self.client
                .present(&mut ring.window, geometry, pixmap, ring.generation)?;
        }
        Ok(())
    }

    fn window(&self, target: Target) -> &LayerWindow {
        match target {
            Target::Character => &self.character,
            Target::Context => &self.rings[0].window,
            Target::Quota => &self.rings[1].window,
        }
    }

    fn target_of<T: PartialEq>(&self, id: &T, of: impl Fn(&LayerWindow) -> T) -> Option<Target> {
        [Target::Character, Target::Context, Target::Quota]
            .into_iter()
            .find(|target| of(self.window(*target)) == *id)
    }

    fn config(&self) -> Value {
        self.controller
            .snapshot()
            .map_or(Value::Null, |snapshot| snapshot["overlayConfig"].clone())
    }

    fn drag_context(&self, target: Target, config: &Value) -> DragContext {
        let window = self.window(target);
        let geometry = window.geometry();
        let visible_rect = geometry.input.first().map_or((0, 0, 0, 0), |ring| {
            ring_visible_rect(*ring, geometry.input.get(1).copied())
        });
        DragContext {
            anchor: config["anchor"]
                .as_str()
                .unwrap_or("bottom-right")
                .to_owned(),
            margins: geometry.margins,
            size: geometry.size,
            output: self.client.window_output_size(window),
            visible_rect,
        }
    }

    fn open_menu(&mut self, target: Target, at: (i32, i32), serial: Option<u32>) -> Result<()> {
        let items = build_menu_spec(self.controller.snapshot().ok_or("missing snapshot")?);
        let window = match target {
            Target::Character => &self.character,
            Target::Context => &self.rings[0].window,
            Target::Quota => &self.rings[1].window,
        };
        self.client
            .open_menu(window, items, at, serial, self.menu_mode)
    }

    /// Run a bridge command from input or the menu; failures are reported, not fatal.
    fn bridge(&mut self, value: &Value) {
        let Some(command) = Command::from_json(value) else {
            eprintln!("ignored command: {value}");
            return;
        };
        eprintln!("command: {value}");
        self.quit |= command == Command::Quit;
        if let Err(error) = self.command(command) {
            eprintln!("command failed: {error}");
        }
    }

    fn apply(&mut self, effects: Vec<Effect>) -> Result<()> {
        for effect in effects {
            self.due.redraw = true;
            match effect {
                Effect::DismissMenus => self.client.close_menu(),
                Effect::Command(value) => self.bridge(&value),
                Effect::ToggleRingReveal => self.revealed = !self.revealed,
                Effect::ToggleCard(target) => {
                    if let Some(ring) = target.index().checked_sub(1) {
                        self.rings[ring].card_open = !self.rings[ring].card_open;
                    }
                }
                Effect::OpenMenu { target, at, serial } => {
                    self.open_menu(target, at, Some(serial))?;
                }
                Effect::Move { target, margins } => {
                    self.drag_margins[target.index()] = Some(margins);
                    self.client.request_frame(self.window(target));
                    // One commit per frame: present before reading more motion.
                    self.render()?;
                }
                Effect::DragFinished(target) => self.drag_margins[target.index()] = None,
            }
        }
        Ok(())
    }

    fn pointer(&mut self, target: Target, at: (f64, f64), kind: PointerKind) -> Result<()> {
        let config = self.config();
        let (surfaces, _) = self.layout_for(self.window(target))?;
        let hits = surfaces.hits;
        let effects = match kind {
            PointerKind::Press { button, serial } => match Button::from_code(button) {
                Some(button) => {
                    let context = self.drag_context(target, &config);
                    let menu_open = self.client.menu_is_open();
                    let press = ButtonPress {
                        target,
                        button,
                        at,
                        serial,
                        hits,
                        context,
                    };
                    self.input.press(press, &config, menu_open)
                }
                None => Vec::new(),
            },
            PointerKind::Release { button } if Button::from_code(button) == Some(Button::Left) => {
                self.input.release(&config)
            }
            PointerKind::Enter | PointerKind::Motion => self.input.motion(at, Instant::now()),
            PointerKind::Scroll { value120, distance } => self
                .input
                .scroll(target, at, &hits, value120, distance, &config),
            PointerKind::Release { .. } | PointerKind::Leave => Vec::new(),
        };
        self.apply(effects)?;
        self.client.set_cursor(if self.input.is_dragging() {
            Cursor::Grabbing
        } else {
            hover_cursor(target, &hits, at)
        });
        Ok(())
    }

    fn events(&mut self) -> Result<()> {
        for event in self.client.take_events() {
            match event {
                UiEvent::Pointer { window, at, kind } => {
                    if let Some(target) = self.target_of(&window, LayerWindow::id) {
                        self.pointer(target, at, kind)?;
                    }
                }
                UiEvent::Frame(_) => {
                    let effects = self.input.frame_done(Instant::now());
                    self.apply(effects)?;
                }
                UiEvent::Menu(value) => {
                    self.bridge(&value);
                    self.due.redraw = true;
                }
            }
        }
        let effects = self.input.frame_timeout(Instant::now());
        self.apply(effects)?;
        if let Some(error) = self.client.take_menu_error() {
            return Err(format!("menu: {error}").into());
        }
        Ok(())
    }

    /// Programmatic walk through the context menu, one level per step.
    fn demo(&mut self, elapsed: f64) -> Result<()> {
        const TIMES: [f64; 9] = [2.0, 3.0, 3.5, 5.5, 8.0, 8.5, 9.0, 9.5, 11.0];
        while TIMES.get(self.demo_step).is_some_and(|at| elapsed >= *at) {
            let step = self.demo_step;
            self.demo_step += 1;
            let (label, ok) = match step {
                0 => {
                    self.open_menu(Target::Character, (142, 196), None)?;
                    ("open character menu", true)
                }
                1 => ("hover poses", self.client.menu_hover(0, "poses")),
                2 => (
                    "hover work poses",
                    self.client.menu_hover(1, "poseGroup.work"),
                ),
                3 => ("hover language", self.client.menu_hover(0, "language")),
                4 | 8 => {
                    self.client.close_menu();
                    ("close menu", true)
                }
                5 => {
                    self.open_menu(Target::Quota, (46, 46), None)?;
                    ("open quota menu", true)
                }
                6 => ("hover widgets", self.client.menu_hover(0, "widgets")),
                _ => ("hover ctx", self.client.menu_hover(1, "ctx")),
            };
            eprintln!("t={elapsed:5.2} demo: {label}");
            if !ok {
                return Err(format!("demo step '{label}' found no drawn entry").into());
            }
        }
        Ok(())
    }

    fn command(&mut self, command: Command) -> Result<()> {
        self.controller.handle(command, now_ms())?;
        Ok(())
    }

    fn pose(&self, index: usize) -> Option<String> {
        self.controller.snapshot()?["actions"]
            .as_array()?
            .iter()
            .filter(|action| action["oneShot"] != true)
            .filter_map(|action| action["id"].as_str())
            .nth(index)
            .map(str::to_owned)
    }

    fn skin(&self, index: usize) -> Option<String> {
        self.controller.snapshot()?["availableSkins"]
            .as_array()?
            .get(index)?["id"]
            .as_str()
            .map(str::to_owned)
    }

    fn script(&mut self, elapsed: f64) -> Result<()> {
        const TIMES: [f64; 14] = [
            3.0, 6.0, 7.0, 9.0, 10.0, 11.0, 12.0, 13.0, 14.0, 16.0, 19.0, 20.0, 21.0, 22.0,
        ];
        while TIMES.get(self.step).is_some_and(|at| elapsed >= *at) {
            let step = self.step;
            self.step += 1;
            let label = match step {
                0 | 1 => {
                    let pose = self.pose(step * 3 + 1);
                    let label = format!("pose {pose:?}");
                    self.command(Command::SelectPose(pose))?;
                    label
                }
                2 => {
                    if let Some(skin) = self.skin(1) {
                        let label = format!("skin {skin}");
                        self.command(Command::SetSkin(skin))?;
                        label
                    } else {
                        "skin skipped: only the default skin is installed".to_owned()
                    }
                }
                3 => {
                    self.command(Command::SetSkin("default".to_owned()))?;
                    "skin default".to_owned()
                }
                4 => {
                    self.command(rings_config("click"))?;
                    "rings click (concealed)".to_owned()
                }
                5 => {
                    self.revealed = true;
                    "rings click (revealed)".to_owned()
                }
                6 => {
                    self.rings[0].card_open = true;
                    "context card open".to_owned()
                }
                7 => {
                    self.rings[0].card_open = false;
                    self.rings[1].card_open = true;
                    "quota card open".to_owned()
                }
                8 => {
                    self.rings[1].card_open = false;
                    self.revealed = false;
                    self.command(rings_config("hidden"))?;
                    "rings hidden".to_owned()
                }
                9 => {
                    self.command(rings_config("always"))?;
                    self.command(Command::SetConfig(json!({"layer":"overlay"})))?;
                    "rings always, layer overlay".to_owned()
                }
                10 => {
                    self.command(Command::SetConfig(json!({"layer":"top"})))?;
                    "layer top".to_owned()
                }
                11 => {
                    self.command(Command::SetConfig(json!({"showCharacter":false})))?;
                    "character hidden".to_owned()
                }
                12 => {
                    self.command(Command::SetConfig(json!({"showCharacter":true})))?;
                    "character shown".to_owned()
                }
                _ => {
                    self.command(Command::SelectPose(None))?;
                    "pose auto".to_owned()
                }
            };
            eprintln!("t={elapsed:5.2} step: {label}");
        }
        Ok(())
    }

    /// Names of windows that should be on screen but were never configured.
    fn unmapped(&self) -> Result<Vec<&'static str>> {
        let mut missing = Vec::new();
        for (name, window) in [
            ("character", &self.character),
            ("ctx", &self.rings[0].window),
            ("quota", &self.rings[1].window),
        ] {
            let (surfaces, _) = self.layout_for(window)?;
            let visible = match name {
                "character" => surfaces.character.visible,
                "ctx" => surfaces.context.visible,
                _ => surfaces.quota.visible,
            };
            if visible && !self.client.is_mapped(window) {
                missing.push(name);
            }
        }
        Ok(missing)
    }

    fn describe_windows(&self) -> String {
        [
            ("character", &self.character),
            ("ctx", &self.rings[0].window),
            ("quota", &self.rings[1].window),
        ]
        .map(|(name, window)| {
            format!(
                "{name}[scale120={} output={:?}]",
                self.client.window_scale120(window),
                self.client.window_output_size(window)
            )
        })
        .join(" ")
    }
}

fn rss_mib() -> Result<f64> {
    let status = std::fs::read_to_string("/proc/self/status")?;
    let kib: u32 = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))
        .and_then(|value| value.split_whitespace().next())
        .ok_or("missing VmRSS")?
        .parse()?;
    Ok(f64::from(kib) / 1024.0)
}

fn total(counts: CommitCounts) -> u64 {
    counts.character + counts.sprite + counts.shadow + counts.context + counts.quota
}

/// Once-a-second commit and memory report.
#[derive(Default)]
struct Report {
    reported: u32,
    previous: CommitCounts,
    idle_from: f64,
    /// Commits and seconds after the last scripted change.
    idle: (u64, u32),
    unmapped: Vec<&'static str>,
}

impl Report {
    fn update(&mut self, app: &App, elapsed: Duration) -> Result<()> {
        if elapsed < Duration::from_secs(u64::from(self.reported) + 1) {
            return Ok(());
        }
        self.reported += 1;
        let now = app.client.commit_counts();
        let previous = self.previous;
        let delta = CommitCounts {
            character: now.character - previous.character,
            sprite: now.sprite - previous.sprite,
            shadow: now.shadow - previous.shadow,
            context: now.context - previous.context,
            quota: now.quota - previous.quota,
        };
        self.previous = now;
        eprintln!(
            "t={:5.2} commits/s total={} character={} sprite={} shadow={} ctx={} quota={} rss_mib={:.1}",
            elapsed.as_secs_f64(),
            total(delta),
            delta.character,
            delta.sprite,
            delta.shadow,
            delta.context,
            delta.quota,
            rss_mib()?
        );
        if f64::from(self.reported) > self.idle_from {
            self.idle.0 += total(delta);
            self.idle.1 += 1;
        }
        // A configure may be in flight once, never for two reports in a row.
        let missing = app.unmapped()?;
        if let Some(name) = missing.iter().find(|name| self.unmapped.contains(*name)) {
            return Err(format!("{name} window was never configured").into());
        }
        self.unmapped = missing;
        if self.reported == 2 {
            eprintln!("{}", app.describe_windows());
        }
        Ok(())
    }
}

struct Arguments {
    seconds: u64,
    demo: bool,
    interactive: bool,
    menu_mode: MenuMode,
}

fn arguments() -> Result<Arguments> {
    let mut args = std::env::args().skip(1);
    let mut seconds = None;
    let mut demo = false;
    let mut interactive = false;
    let mut menu_mode = MenuMode::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--seconds" => {
                seconds = Some(args.next().ok_or("--seconds needs a value")?.parse()?);
            }
            "--menu-demo" => demo = true,
            "--interactive" => interactive = true,
            "--menu-mode" => {
                menu_mode = args
                    .next()
                    .and_then(|value| MenuMode::parse(&value))
                    .ok_or("--menu-mode needs catcher or focus-grab")?;
            }
            other => return Err(format!("unknown argument: {other}").into()),
        }
    }
    Ok(Arguments {
        seconds: seconds.unwrap_or(if demo { 14 } else { 30 }),
        demo,
        interactive,
        menu_mode,
    })
}

fn open(runtime: &std::path::Path) -> Result<App> {
    let mut controller = controller(runtime)?;
    controller.tick(now_ms())?;
    let mut client = WaylandClient::connect()?;
    eprintln!(
        "fractional-scale={} cursor-shape={} first-output={:?}",
        client.supports_fractional_scale(),
        client.supports_cursor_shape(),
        client.first_output_size()
    );
    let snapshot = controller.snapshot().ok_or("missing snapshot")?;
    client.set_preferred_output(snapshot["overlayConfig"]["monitor"].as_str());
    let initial = layout(
        snapshot,
        LayoutOptions {
            output: client.first_output_size(),
            ..LayoutOptions::default()
        },
    )
    .ok_or("invalid surface layout")?;
    let character = client.create_window(&initial.character)?;
    let sprite_surfaces = client.create_sprite_surfaces(&character)?;
    let mut ring = |kind, geometry| -> Result<Ring> {
        Ok(Ring {
            kind,
            window: client.create_window(geometry)?,
            key: None,
            generation: 0,
            card_open: false,
        })
    };
    let rings = [
        ring(RingKind::Context, &initial.context)?,
        ring(RingKind::Quota, &initial.quota)?,
    ];
    Ok(App {
        client,
        controller,
        hud: HudRenderer::new()?,
        renderer: RingRenderer::new()?,
        sprite_surfaces,
        character,
        rings,
        cache: RenderCache::new(),
        frame: None,
        frame_generation: 0,
        revealed: false,
        step: 0,
        input: Input::default(),
        drag_margins: [None; 3],
        menu_mode: MenuMode::default(),
        demo_step: 0,
        quit: false,
        due: Due {
            tick: true,
            redraw: false,
        },
        error: None,
    })
}

fn main() -> Result<()> {
    let Arguments {
        seconds,
        demo,
        interactive,
        menu_mode,
    } = arguments()?;
    let interrupted = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
        signal_hook::flag::register(signal, Arc::clone(&interrupted))?;
    }
    let runtime = tempfile::tempdir()?;
    let mut app = open(runtime.path())?;
    app.menu_mode = menu_mode;

    let mut event_loop: EventLoop<App> = EventLoop::try_new()?;
    let handle = event_loop.handle();
    handle.insert_source(
        Generic::new(app.client.poll_fd()?, Interest::READ, Mode::Level),
        |_, _, app: &mut App| {
            if let Err(error) = app.client.read_events() {
                app.error = Some(error.to_string());
            }
            Ok(PostAction::Continue)
        },
    )?;
    handle.insert_source(Timer::immediate(), |_, (), app: &mut App| {
        app.due.tick = true;
        TimeoutAction::ToDuration(TICK)
    })?;

    let start = Instant::now();
    let end = Duration::from_secs(seconds);
    let mut report = Report {
        idle_from: if demo { 12.0 } else { IDLE_FROM + 1.0 },
        ..Report::default()
    };
    while start.elapsed() < end && !app.quit && !interrupted.load(Ordering::Relaxed) {
        app.client.dispatch_pending()?;
        app.client.flush()?;
        let timeout = app.input.frame_deadline().map_or(TICK, |deadline| {
            deadline.saturating_duration_since(Instant::now()).min(TICK)
        });
        event_loop.dispatch(timeout, &mut app)?;
        if let Some(error) = app.error.take() {
            return Err(error.into());
        }
        app.events()?;
        let changed = app.client.take_layout_change() | std::mem::take(&mut app.due.redraw);
        if app.due.tick {
            app.due.tick = false;
            let elapsed = start.elapsed().as_secs_f64();
            if demo {
                app.demo(elapsed)?;
            } else if !interactive {
                app.script(elapsed)?;
            }
            app.controller.tick(now_ms())?;
            app.render()?;
        } else if changed {
            app.render()?;
        }
        report.update(&app, start.elapsed())?;
    }
    eprintln!("{}", app.describe_windows());
    if report.idle.1 > 0 {
        eprintln!(
            "idle commits: {} over {} s; final rss_mib={:.1}",
            report.idle.0,
            report.idle.1,
            rss_mib()?
        );
    }
    app.controller.shutdown();
    Ok(())
}
