//! Live compositor smoke test for the three overlay windows.
//!
//! `cargo run --release -p gc-overlay --example wayland_smoke -- --seconds 30`
//!
//! Uses the installed plugin assets with a temporary runtime directory, so saved
//! overlay settings are never modified. A fixed script cycles poses, skins, ring
//! modes, the layer and character visibility, then stays idle. Commit counts and RSS go to stderr.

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
    controller::{Command, Controller},
    hud::HudRenderer,
    rings::{RingDrawKey, RingKind, RingRenderer},
    shadow,
    sprite::Sprite,
    surfaces::{LayoutOptions, SurfaceLayout, Window, layout},
    wayland::{CommitCounts, LayerWindow, SpriteFrame, SpriteSurfaces, WaylandClient},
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

struct App {
    client: WaylandClient,
    controller: Controller<Mulberry32>,
    hud: HudRenderer,
    renderer: RingRenderer,
    sprite_surfaces: SpriteSurfaces,
    character: LayerWindow,
    rings: [Ring; 2],
    frame: Option<(String, Sprite)>,
    frame_generation: u64,
    revealed: bool,
    step: usize,
    tick_due: bool,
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
            Some((_, sprite)) => {
                let (width, height) = sprite.dimensions();
                Some((i32::try_from(width)?, i32::try_from(height)?))
            }
            None => None,
        };
        let options = LayoutOptions {
            output: self.client.window_output_size(window),
            scale: f64::from(scale),
            frame_size,
            rings_revealed: self.revealed,
            context_card: self.rings[0].card_open,
            quota_card: self.rings[1].card_open,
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
                Some(path) => Some((path.to_owned(), Sprite::load(path.as_ref())?)),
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
            (Some((_, sprite)), Some(placement)) if geometry.visible => {
                let preset = shadow::preset(
                    snapshot["overlayConfig"]["shadow"]
                        .as_str()
                        .unwrap_or("medium"),
                );
                let frame = SpriteFrame {
                    sprite,
                    size: sprite.dimensions(),
                    generation: self.frame_generation,
                };
                self.client.present_sprite(
                    &self.character,
                    &mut self.sprite_surfaces,
                    &frame,
                    placement,
                    preset,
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

fn seconds_argument() -> Result<u64> {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        None => Ok(30),
        Some("--seconds") => Ok(args.next().ok_or("--seconds needs a value")?.parse()?),
        Some(other) => Err(format!("unknown argument: {other}").into()),
    }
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
        frame: None,
        frame_generation: 0,
        revealed: false,
        step: 0,
        tick_due: true,
        error: None,
    })
}

fn main() -> Result<()> {
    let seconds = seconds_argument()?;
    let interrupted = Arc::new(AtomicBool::new(false));
    for signal in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM] {
        signal_hook::flag::register(signal, Arc::clone(&interrupted))?;
    }
    let runtime = tempfile::tempdir()?;
    let mut app = open(runtime.path())?;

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
        app.tick_due = true;
        TimeoutAction::ToDuration(TICK)
    })?;

    let start = Instant::now();
    let end = Duration::from_secs(seconds);
    let mut reported = 0_u32;
    let mut previous = CommitCounts::default();
    let mut idle = (0_u64, 0_u32);
    let mut unmapped = Vec::new();
    while start.elapsed() < end && !interrupted.load(Ordering::Relaxed) {
        app.client.dispatch_pending()?;
        app.client.flush()?;
        event_loop.dispatch(TICK, &mut app)?;
        if let Some(error) = app.error.take() {
            return Err(error.into());
        }
        let changed = app.client.take_layout_change();
        if app.tick_due {
            app.tick_due = false;
            app.script(start.elapsed().as_secs_f64())?;
            app.controller.tick(now_ms())?;
            app.render()?;
        } else if changed {
            app.render()?;
        }
        let elapsed = start.elapsed();
        if elapsed >= Duration::from_secs(u64::from(reported) + 1) {
            reported += 1;
            let now = app.client.commit_counts();
            let delta = CommitCounts {
                character: now.character - previous.character,
                sprite: now.sprite - previous.sprite,
                shadow: now.shadow - previous.shadow,
                context: now.context - previous.context,
                quota: now.quota - previous.quota,
            };
            previous = now;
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
            if f64::from(reported) > IDLE_FROM + 1.0 {
                idle.0 += total(delta);
                idle.1 += 1;
            }
            // A configure may be in flight once, never for two reports in a row.
            let missing = app.unmapped()?;
            if let Some(name) = missing.iter().find(|name| unmapped.contains(*name)) {
                return Err(format!("{name} window was never configured").into());
            }
            unmapped = missing;
            if reported == 2 {
                eprintln!("{}", app.describe_windows());
            }
        }
    }
    eprintln!("{}", app.describe_windows());
    if idle.1 > 0 {
        eprintln!(
            "idle commits: {} over {} s; final rss_mib={:.1}",
            idle.0,
            idle.1,
            rss_mib()?
        );
    }
    app.controller.shutdown();
    Ok(())
}
