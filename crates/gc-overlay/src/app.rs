//! The overlay application: one `calloop` loop over Wayland, signals, the
//! runtime watcher, the quota worker and the tray.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    error::Error,
    io::{self, Read as _},
    os::unix::net::UnixStream,
    panic,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use calloop::{EventLoop, Interest, LoopHandle, Mode, PostAction, channel, generic::Generic, ping};
use gc_core::json::read_json;
use gc_core::watch::{DEBOUNCE, FALLBACK_POLL, RuntimeWatcher};
use gc_engine::{
    clock::LocalClock,
    engine::{
        companion::EngineOptions,
        files::EngineFilePaths,
        live_sources::{EngineSources, HostSourceOptions},
        paths::CompanionPaths,
    },
    random::Mulberry32,
};
use gc_frames::decode::DecodeError;
use serde_json::{Value, json};
use signal_hook::consts::{SIGINT, SIGTERM, SIGUSR1, SIGUSR2};

use crate::{
    cli::MenuMode,
    controller::{Command, Controller, Emission, HqExtract, TickChange, Visibility},
    geometry::ring_visible_rect,
    hud::{HudDrawKey, HudRenderer},
    input::{Button, ButtonPress, Cursor, DragContext, Effect, Input, Target, hover_cursor},
    menu::{build_menu_spec, build_tray_menu_spec},
    monitor::{self, RebindDecision},
    pid,
    quality::{
        ExtractEvent, ExtractEventKind, Quality, QualityDirs, QualityState, Readiness, Status,
        Step, Worker,
    },
    rings::{RingDrawKey, RingKind, RingRenderer},
    shadow,
    signals::{self, RemoteMessage, Visibility as RemoteVisibility},
    sprite::{CacheKey, CachedImage, DiskSpriteCache, RenderCache, Sprite},
    surfaces::{self, LayoutOptions, SpritePlacement, SurfaceLayout, layout},
    text::TextRenderer,
    tray::{TrayEvent, TrayHandle},
    wayland::{LayerWindow, PointerKind, SpriteFrame, SpriteSurfaces, UiEvent, WaylandClient},
};

/// Shortest sleep for an overdue engine deadline, so that the loop cannot spin.
pub const MIN_WAIT_MS: f64 = 10.0;
/// Longest sleep, matching the presence and background source intervals.
pub const IDLE_CEILING_MS: f64 = 2000.0;

/// Sprite and shadow cache of the application, below the M1 limit so that the
/// process stays within its memory target. A whole 120-frame clip still fits.
pub const APP_CACHE_BUDGET: usize = 11 * 1024 * 1024;
/// The same when frames can be read back from the disk cache, where a miss is
/// cheap and only the frames around the current one need to stay.
pub const DISK_BACKED_CACHE_BUDGET: usize = 4 * 1024 * 1024;
/// How long a frame-quality status bubble stays.
const STATUS_BUBBLE_MS: f64 = 5000.0;

/// Everything [`run`] needs.
pub struct AppConfig {
    /// Companion files; the runtime directory is watched.
    pub paths: CompanionPaths,
    /// Home directory used by the host sources.
    pub home: PathBuf,
    /// Session-only overlay settings from the command line.
    pub overrides: Value,
    /// Session-only skin selection.
    pub skin: Option<String>,
    /// How menus are dismissed.
    pub menu_mode: MenuMode,
    /// Run the background quota worker.
    pub quota_polling: bool,
    /// PID file to own, if single-instance behaviour is wanted.
    pub pid_path: Option<PathBuf>,
    /// Message file read on `SIGUSR2`.
    pub signal_path: PathBuf,
    /// Publish a tray icon.
    pub tray: bool,
    /// Quit after this long.
    pub duration: Option<Duration>,
    /// Report wakeups, commits and memory to stderr.
    pub stats: bool,
}

/// Inputs of the dynamic scheduler, in engine milliseconds.
#[derive(Debug, Clone, Copy, Default)]
pub struct Deadlines {
    /// Current time.
    pub now: f64,
    /// Next animation or bubble deadline; `None` while the character is not shown.
    pub engine_wake: Option<f64>,
    /// Pending settings save.
    pub persist: Option<f64>,
    /// The watcher fell back to polling.
    pub fallback: bool,
}

/// Time of the next tick: the earliest known deadline, never sooner than
/// [`MIN_WAIT_MS`] and never later than the source ceiling.
#[must_use]
pub fn next_tick_at(deadlines: Deadlines) -> f64 {
    let ceiling = if deadlines.fallback {
        FALLBACK_POLL.as_secs_f64() * 1000.0
    } else {
        IDLE_CEILING_MS
    };
    [deadlines.engine_wake, deadlines.persist]
        .into_iter()
        .flatten()
        .map(|at| at.max(deadlines.now + MIN_WAIT_MS))
        .fold(deadlines.now + ceiling, f64::min)
}

/// Next tick after a state change. Animation deadlines are ignored while the
/// character is not shown.
#[must_use]
pub fn reschedule_at(shown: bool, deadlines: Deadlines) -> f64 {
    next_tick_at(Deadlines {
        engine_wake: deadlines.engine_wake.filter(|_| shown),
        ..deadlines
    })
}

/// Whether anything the tray shows differs between two snapshots. Animation
/// frames alone do not.
#[must_use]
pub fn tray_changed(old: &Value, new: &Value) -> bool {
    [
        "poseLabel",
        "logoPath",
        "characterVisible",
        "overlayConfig",
        "config",
        "availableSkins",
        "toy",
        "labels",
        "actions",
        "hqExtract",
        "character",
        "monitors",
    ]
    .iter()
    .any(|key| old[key] != new[key])
        || ["selection", "pools"]
            .iter()
            .any(|key| old["quota"][key] != new["quota"][key])
}

/// Click-mode rings stay revealed only while the character is shown and at
/// least one ring is still in click mode.
#[must_use]
pub fn sync_revealed(revealed: bool, snapshot: &Value) -> bool {
    revealed
        && snapshot["characterVisible"].as_bool() == Some(true)
        && ["ctxRingDisplay", "quotaRingDisplay"]
            .iter()
            .any(|key| snapshot["overlayConfig"][key] == "click")
}

/// The command reporting a docking change; `None` while it stays as reported.
/// The state is stored first, so the resulting render cannot report it again.
pub fn docking_change(reported: &mut bool, docked: bool) -> Option<Command> {
    (std::mem::replace(reported, docked) != docked).then_some(Command::SetEdgeDocked(docked))
}

/// A process signal the overlay reacts to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// `SIGINT` or `SIGTERM`.
    Quit,
    /// `SIGUSR1`.
    Toggle,
    /// `SIGUSR2`: read the message file.
    Remote,
}

/// What a signal asks the overlay to do.
#[derive(Debug, Clone, PartialEq)]
pub enum SignalAction {
    /// A bridge command.
    Command(Command),
    /// Move to the next connected monitor; needs the live output list.
    NextMonitor,
}

/// The action for a signal; `Remote` consumes the message file.
#[must_use]
pub fn signal_action(signal: Signal, signal_path: &Path) -> SignalAction {
    match signal {
        Signal::Quit => SignalAction::Command(Command::Quit),
        Signal::Toggle => SignalAction::Command(Command::SetVisibility(Visibility::Toggle)),
        Signal::Remote => match signals::consume(signal_path) {
            RemoteMessage::Visibility(RemoteVisibility::Show) => {
                SignalAction::Command(Command::SetVisibility(Visibility::Show))
            }
            RemoteMessage::Visibility(RemoteVisibility::Hide) => {
                SignalAction::Command(Command::SetVisibility(Visibility::Hide))
            }
            RemoteMessage::SetMonitor(target) => {
                SignalAction::Command(Command::SetConfig(json!({"monitor": target})))
            }
            RemoteMessage::NextMonitor => SignalAction::NextMonitor,
        },
    }
}

/// Unregisters the signal pipes when dropped.
pub struct SignalGuard(Vec<signal_hook::SigId>);

impl Drop for SignalGuard {
    fn drop(&mut self) {
        for id in self.0.drain(..) {
            signal_hook::low_level::unregister(id);
        }
    }
}

/// Add one self-pipe source per signal kind, so that kinds are never confused.
///
/// # Errors
/// Returns an error if a pipe, handler or event source cannot be created.
pub fn insert_signal_sources<D: 'static>(
    handle: &LoopHandle<'_, D>,
    on_signal: fn(&mut D, Signal),
) -> Result<SignalGuard, Box<dyn Error>> {
    let mut guard = SignalGuard(Vec::new());
    for (kind, numbers) in [
        (Signal::Quit, &[SIGINT, SIGTERM][..]),
        (Signal::Toggle, &[SIGUSR1][..]),
        (Signal::Remote, &[SIGUSR2][..]),
    ] {
        let (receiver, sender) = UnixStream::pair()?;
        receiver.set_nonblocking(true)?;
        for &number in numbers {
            guard.0.push(signal_hook::low_level::pipe::register(
                number,
                sender.try_clone()?,
            )?);
        }
        handle
            .insert_source(
                Generic::new(receiver, Interest::READ, Mode::Level),
                move |_, stream, data| {
                    let mut buffer = [0; 64];
                    match (&**stream).read(&mut buffer) {
                        Ok(0) => return Ok(PostAction::Remove),
                        Ok(_) => on_signal(data, kind),
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                        Err(error) => return Err(error),
                    }
                    Ok(PostAction::Continue)
                },
            )
            .map_err(|error| io::Error::other(error.to_string()))?;
    }
    Ok(guard)
}

/// Remove the owned PID file if the process panics; release builds abort, so
/// destructors would not run.
pub fn install_pid_panic_hook(pid_path: PathBuf, owner: u64) {
    let previous = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        pid::remove_owned_pid(&pid_path, owner);
        previous(info);
    }));
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64() * 1000.0)
}

fn controller(
    config: &AppConfig,
    quota: ping::Ping,
) -> Result<Controller<Mulberry32>, Box<dyn Error>> {
    let paths = config.paths.clone();
    let files = EngineFilePaths {
        hook: paths.hook_state_path.clone(),
        active_conversation: paths.runtime_dir.join("active-conversation.json"),
        telemetry: paths.telemetry_path.clone(),
        quota_snapshot: Some(paths.quota_snapshot_path.clone()),
        hint: paths.hook_hint_path.clone(),
    };
    let environment: BTreeMap<String, String> = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        .collect();
    let zone = jiff::tz::TimeZone::system();
    let sources = EngineSources::host(HostSourceOptions {
        files: files.clone(),
        home: config.home.clone(),
        data_dir: None,
        environment: environment.clone(),
        quota_executable: None,
        zone: zone.clone(),
        enable_quota_polling: config.quota_polling,
        quota_interval: None,
        fetcher: None,
        clock: Box::new(now_ms),
        quota_waker: Some(Arc::new(move || quota.ping())),
    })?;
    let mut options = serde_json::Map::new();
    if let Some(skin) = &config.skin {
        options.insert("skin".to_owned(), json!(skin));
    }
    let input = EngineOptions {
        plugin: paths.plugin_dir.clone(),
        cache: paths.frame_cache_dir.clone(),
        files,
        custom_quotes: Some(paths.custom_quotes_path.clone()),
        config_output: Some(paths.tui_config_path.clone()),
        saved: read_json(&paths.tui_config_path).unwrap_or_else(|| json!({})),
        options: Value::Object(options),
        environment: Value::Object(
            environment
                .into_iter()
                .map(|(key, value)| (key, value.into()))
                .collect(),
        ),
        now: now_ms(),
        clock: LocalClock::new(zone),
    };
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |elapsed| elapsed.subsec_nanos() ^ std::process::id());
    Controller::new(
        input,
        Mulberry32::new(seed),
        paths,
        &config.overrides,
        Some(sources),
    )
}

struct Ring {
    kind: RingKind,
    window: LayerWindow,
    key: Option<RingDrawKey>,
    generation: u64,
    card_open: bool,
}

/// Windows, renderers and pointer state.
struct Scene {
    client: WaylandClient,
    hud: HudRenderer,
    hud_key: Option<HudDrawKey>,
    hud_generation: u64,
    renderer: RingRenderer,
    character: LayerWindow,
    /// Child surfaces of `character`. They must be dropped before that window's surface
    /// is replaced or destroyed, so this is `None` in between.
    sprite_surfaces: Option<SpriteSurfaces>,
    rings: [Ring; 2],
    cache: RenderCache,
    sprites: Option<DiskSpriteCache>,
    /// Path and pixel dimensions of the frame on screen.
    frame: Option<(PathBuf, (u32, u32))>,
    frame_generation: u64,
    /// Where and how the sprite on screen was placed, and its pixel size.
    sprite: Option<(SpritePlacement, Option<shadow::Preset>, (u32, u32))>,
    revealed: bool,
    input: Input,
    drag_margins: [Option<(i32, i32)>; 3],
    menu_mode: MenuMode,
}

/// The disk sprite cache of `quality` for the frames below `frame_cache_dir`, pruned,
/// and the matching in-memory budget.
fn open_sprites(frame_cache_dir: &Path, quality: Quality) -> (Option<DiskSpriteCache>, usize) {
    let sprites =
        DiskSpriteCache::from_frame_cache_dir_named(frame_cache_dir, quality.sprite_dir()).inspect(
            |cache| {
                let _ = cache.prune();
            },
        );
    let budget = if sprites.is_some() {
        DISK_BACKED_CACHE_BUDGET
    } else {
        APP_CACHE_BUDGET
    };
    (sprites, budget)
}

fn load_sprite(sprites: Option<&DiskSpriteCache>, path: &Path) -> Result<Sprite, DecodeError> {
    sprites.map_or_else(|| Sprite::load(path), |sprites| sprites.load(path))
}

/// Scale of a window as the value both the renderers and the layout use.
fn device_scale(client: &WaylandClient, window: &LayerWindow) -> Result<f32, Box<dyn Error>> {
    Ok(f32::from(u16::try_from(client.window_scale120(window))?) / 120.0)
}

impl Scene {
    fn new(
        snapshot: &Value,
        menu_mode: MenuMode,
        frame_cache_dir: &Path,
        quality: Quality,
    ) -> Result<Self, Box<dyn Error>> {
        let mut client = WaylandClient::connect()?;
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
        let sprite_surfaces = Some(client.create_sprite_surfaces(&character)?);
        let mut ring = |kind, geometry| -> Result<Ring, Box<dyn Error>> {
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
        // One font system for the HUD, the rings and the menus.
        let text = Rc::new(RefCell::new(TextRenderer::new()?));
        client.set_text_renderer(Rc::clone(&text));
        let (sprites, budget) = open_sprites(frame_cache_dir, quality);
        Ok(Self {
            client,
            hud: HudRenderer::with_text(Rc::clone(&text)),
            hud_key: None,
            hud_generation: 0,
            renderer: RingRenderer::with_text(text),
            character,
            sprite_surfaces,
            rings,
            cache: RenderCache::with_budget(budget),
            sprites,
            frame: None,
            frame_generation: 0,
            sprite: None,
            revealed: false,
            input: Input::default(),
            drag_margins: [None; 3],
            menu_mode,
        })
    }

    /// Decode the frames below `frame_cache_dir` through their own disk cache,
    /// forgetting every sprite of the previous resolution.
    fn set_sprite_cache(&mut self, frame_cache_dir: &Path, hq: bool) {
        let quality = if hq { Quality::Hq } else { Quality::Standard };
        let (sprites, budget) = open_sprites(frame_cache_dir, quality);
        self.sprites = sprites;
        self.cache = RenderCache::with_budget(budget);
        self.frame = None;
        self.sprite = None;
        self.frame_generation += 1;
    }

    fn window(&self, target: Target) -> &LayerWindow {
        match target {
            Target::Character => &self.character,
            Target::Context => &self.rings[0].window,
            Target::Quota => &self.rings[1].window,
        }
    }

    fn layout_for(
        &self,
        snapshot: &Value,
        target: Target,
    ) -> Result<(SurfaceLayout, f32), Box<dyn Error>> {
        let output = self.client.window_output_size(self.window(target));
        self.layout_on(snapshot, target, output)
    }

    /// [`Self::layout_for`] on an output of the given logical size.
    fn layout_on(
        &self,
        snapshot: &Value,
        target: Target,
        output: Option<(i32, i32)>,
    ) -> Result<(SurfaceLayout, f32), Box<dyn Error>> {
        let window = self.window(target);
        let scale = device_scale(&self.client, window)?;
        let frame_size = match &self.frame {
            Some((_, (width, height))) => Some((i32::try_from(*width)?, i32::try_from(*height)?)),
            None => None,
        };
        let options = LayoutOptions {
            output,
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

    /// Drop the sprite children and what was presented on them. Call this before the
    /// character window's surface is replaced or destroyed.
    fn drop_sprite_surfaces(&mut self) {
        self.sprite_surfaces = None;
        self.sprite = None;
    }

    /// Create the sprite children of the character window when they are missing.
    fn ensure_sprite_surfaces(&mut self) -> Result<(), Box<dyn Error>> {
        if self.sprite_surfaces.is_none() {
            self.sprite_surfaces = Some(self.client.create_sprite_surfaces(&self.character)?);
        }
        Ok(())
    }

    /// Recreate the layer surface of a window on the output now preferred.
    fn rebind(&mut self, target: Target, geometry: &surfaces::Window) {
        match target {
            Target::Character => self.client.rebind_window(&mut self.character, geometry),
            Target::Context => self
                .client
                .rebind_window(&mut self.rings[0].window, geometry),
            Target::Quota => self
                .client
                .rebind_window(&mut self.rings[1].window, geometry),
        }
    }

    /// Forget the vanished output a window remembers, keeping its surface.
    fn clear_bound(&mut self, target: Target) {
        match target {
            Target::Character => self.client.clear_bound_output(&mut self.character),
            Target::Context => self.client.clear_bound_output(&mut self.rings[0].window),
            Target::Quota => self.client.clear_bound_output(&mut self.rings[1].window),
        }
    }

    /// Recreate windows whose surface the compositor closed, e.g. on output removal.
    fn revive(&mut self, snapshot: &Value) -> Result<(), Box<dyn Error>> {
        if self.client.first_output_size().is_none() {
            return Ok(());
        }
        for target in [Target::Character, Target::Context, Target::Quota] {
            if !self.client.is_closed(self.window(target)) {
                continue;
            }
            let (surfaces, _) = self.layout_for(snapshot, target)?;
            let geometry = match target {
                Target::Character => &surfaces.character,
                Target::Context => &surfaces.context,
                Target::Quota => &surfaces.quota,
            };
            let fresh = self.client.create_window(geometry)?;
            if target == Target::Character {
                // The children go before the surface they hang from.
                self.drop_sprite_surfaces();
            }
            let slot = match target {
                Target::Character => &mut self.character,
                Target::Context => &mut self.rings[0].window,
                Target::Quota => &mut self.rings[1].window,
            };
            let old = std::mem::replace(slot, fresh);
            self.client.destroy_window(old);
            if target == Target::Character {
                self.ensure_sprite_surfaces()?;
            }
        }
        Ok(())
    }

    /// Decode a frame, through the disk cache when there is one.
    fn load_sprite(&self, path: &Path) -> Result<Sprite, DecodeError> {
        load_sprite(self.sprites.as_ref(), path)
    }

    /// Make the snapshot's frame resident, decoding it only on a cache miss.
    fn load_frame(&mut self, snapshot: &Value) -> Result<(), Box<dyn Error>> {
        let Some(path) = snapshot["framePath"]
            .as_str()
            .filter(|path| !path.is_empty())
        else {
            self.frame = None;
            return Ok(());
        };
        let path = Path::new(path);
        // Only presenting counts as a use of the frame.
        let dimensions = if let Some(sprite) = self.cache.peek_sprite(path) {
            sprite.dimensions()
        } else {
            let sprite = self.load_sprite(path)?;
            let dimensions = sprite.dimensions();
            self.cache.insert(
                CacheKey::Sprite(path.to_path_buf()),
                CachedImage::Sprite(sprite),
            );
            dimensions
        };
        if self.frame.as_ref().is_none_or(|(old, _)| old != path) {
            self.frame = Some((path.to_path_buf(), dimensions));
            self.frame_generation += 1;
        }
        Ok(())
    }

    /// Show the frame on screen on the sprite children, or clear them.
    fn sync_sprite(
        &mut self,
        snapshot: &Value,
        placement: Option<SpritePlacement>,
        visible: bool,
    ) -> Result<(), Box<dyn Error>> {
        self.sprite = None;
        match (&self.frame, placement) {
            (Some((path, dimensions)), Some(placement)) if visible => {
                let preset = shadow::preset(
                    snapshot["overlayConfig"]["shadow"]
                        .as_str()
                        .unwrap_or("medium"),
                );
                let frame = SpriteFrame {
                    path,
                    generation: self.frame_generation,
                };
                if let Some(children) = &mut self.sprite_surfaces {
                    self.client.present_sprite(
                        &self.character,
                        children,
                        &frame,
                        placement,
                        preset,
                        &mut self.cache,
                    )?;
                    self.sprite = Some((placement, preset, *dimensions));
                }
            }
            _ => {
                if let Some(children) = &mut self.sprite_surfaces {
                    self.client.clear_sprite(&self.character, children);
                }
            }
        }
        Ok(())
    }

    /// Present all windows; returns the edge-docking state of the character.
    fn render(&mut self, snapshot: &Value) -> Result<bool, Box<dyn Error>> {
        self.revealed = sync_revealed(self.revealed, snapshot);
        self.load_frame(snapshot)?;
        self.revive(snapshot)?;
        self.ensure_sprite_surfaces()?;
        let (mut surfaces, mut scale) = self.layout_for(snapshot, Target::Character)?;
        let mut layout_input = self.layout_input(Target::Character);
        let geometry = &surfaces.character;
        let geometry_visible = geometry.visible;
        let (width, height) = geometry.size;
        let key = HudDrawKey::new(snapshot, width, height, scale);
        if self.hud_key.as_ref() != Some(&key) {
            self.hud_key = Some(key);
            self.hud_generation += 1;
        }
        if self.character.geometry() != geometry
            || !self.client.is_current(&self.character, self.hud_generation)
        {
            if !geometry.visible || self.client.holds(&self.character, self.hud_generation) {
                self.client
                    .present_retained(&mut self.character, geometry, self.hud_generation)?;
            } else {
                let pixmap = self
                    .hud
                    .render(snapshot, width, height, scale)
                    .ok_or("HUD allocation failed")?;
                if self.client.present(
                    &mut self.character,
                    geometry,
                    pixmap,
                    self.hud_generation,
                )? {
                    // The compositor has its copy in shared memory now.
                    self.hud.release_pixmap();
                }
            }
        }
        self.sync_sprite(snapshot, surfaces.sprite, geometry_visible)?;
        for (index, target) in [Target::Context, Target::Quota].into_iter().enumerate() {
            // Windows on the same output at the same scale share one layout.
            let input = self.layout_input(target);
            if input != layout_input {
                (surfaces, scale) = self.layout_for(snapshot, target)?;
                layout_input = input;
            }
            let ring = &mut self.rings[index];
            let geometry = match ring.kind {
                RingKind::Context => &surfaces.context,
                RingKind::Quota => &surfaces.quota,
            };
            let key = RingDrawKey::new(snapshot, ring.kind, ring.card_open, scale);
            if ring.key.as_ref() != Some(&key) {
                ring.key = Some(key);
                ring.generation += 1;
            }
            if ring.window.geometry() != geometry
                || !self.client.is_current(&ring.window, ring.generation)
            {
                if !geometry.visible || self.client.holds(&ring.window, ring.generation) {
                    self.client
                        .present_retained(&mut ring.window, geometry, ring.generation)?;
                } else {
                    let pixmap = self
                        .renderer
                        .render(snapshot, ring.kind, ring.card_open, scale)
                        .ok_or("ring allocation failed")?;
                    if self
                        .client
                        .present(&mut ring.window, geometry, pixmap, ring.generation)?
                    {
                        self.renderer.release_pixmaps();
                    }
                }
            }
        }
        Ok(surfaces.edge_docked)
    }

    /// The window-dependent inputs of [`Self::layout_for`].
    fn layout_input(&self, target: Target) -> (u32, Option<(i32, i32)>) {
        let window = self.window(target);
        (
            self.client.window_scale120(window),
            self.client.window_output_size(window),
        )
    }

    /// Replace only the sprite of the frame on screen. Returns `false` when the
    /// placement is unknown or no longer fits, so that a full render is needed.
    fn render_frame_only(&mut self, snapshot: &Value) -> Result<bool, Box<dyn Error>> {
        let Some((placement, preset, size)) = self.sprite else {
            return Ok(false);
        };
        if self.sprite_surfaces.is_none() {
            // Only a full render recreates the children.
            return Ok(false);
        }
        self.load_frame(snapshot)?;
        let Some((path, dimensions)) = &self.frame else {
            return Ok(false);
        };
        if *dimensions != size {
            return Ok(false);
        }
        let frame = SpriteFrame {
            path,
            generation: self.frame_generation,
        };
        let Some(children) = self.sprite_surfaces.as_mut() else {
            return Ok(false);
        };
        self.client.present_sprite(
            &self.character,
            children,
            &frame,
            placement,
            preset,
            &mut self.cache,
        )?;
        Ok(true)
    }

    fn drag_context(&self, target: Target, config: &Value) -> DragContext {
        let window = self.window(target);
        let geometry = window.geometry();
        DragContext {
            anchor: config["anchor"]
                .as_str()
                .unwrap_or("bottom-right")
                .to_owned(),
            margins: geometry.margins,
            size: geometry.size,
            output: self.client.window_output_size(window),
            visible_rect: geometry.input.first().map_or((0, 0, 0, 0), |ring| {
                ring_visible_rect(*ring, geometry.input.get(1).copied())
            }),
        }
    }
}

/// Rebuild the tray when something it shows changed since `source`.
fn sync_tray(tray: &mut TrayHandle, source: &mut Value, value: &Value) {
    if tray_changed(source, value) {
        tray.sync(
            &build_tray_menu_spec(value),
            value["logoPath"].as_str().map(Path::new),
            value["poseLabel"].as_str().unwrap_or(""),
        );
        source.clone_from(value);
    }
}

/// Frame quality state and the one extraction worker that may run.
struct QualityRuntime {
    state: QualityState,
    dirs: QualityDirs,
    worker: Option<Worker>,
    sender: channel::Sender<ExtractEvent>,
}

/// State shared with the event sources.
struct App {
    scene: Scene,
    controller: Controller<Mulberry32>,
    tray: TrayHandle,
    /// Snapshot the tray was last built from.
    tray_source: Value,
    /// Frame paths last handed to the prefetcher.
    prefetched: Vec<PathBuf>,
    /// The runtime watcher is polling.
    fallback: bool,
    signal_path: PathBuf,
    signals: Vec<Signal>,
    tray_events: Vec<TrayEvent>,
    watch_ping: bool,
    due: Due,
    /// Docking state last reported to the engine.
    docked: bool,
    quit: Option<Instant>,
    failure: Option<String>,
    next_tick: f64,
    settle: Option<f64>,
    quality: QualityRuntime,
}

/// Work waiting for the current loop iteration.
#[derive(Default)]
struct Due {
    tick: bool,
    render: bool,
    /// Only the animation frame changed.
    frame: bool,
}

impl App {
    fn snapshot(&self) -> Result<Value, Box<dyn Error>> {
        Ok(self
            .controller
            .snapshot()
            .ok_or("missing snapshot")?
            .clone())
    }

    fn emitted(&mut self, result: Result<Option<Emission>, Box<dyn Error>>) {
        match result {
            Ok(Some(emission)) if emission.changed => {
                self.due.render = true;
                sync_tray(&mut self.tray, &mut self.tray_source, &emission.value);
            }
            Ok(_) => {}
            // Engine errors are logged and the overlay keeps running.
            Err(error) => eprintln!("engine: {error}"),
        }
        self.prefetch();
        self.reschedule();
    }

    /// [`Self::emitted`] for a tick, which leaves its snapshot in the controller.
    fn ticked(&mut self, result: Result<Option<TickChange>, Box<dyn Error>>) {
        match result {
            Ok(Some(TickChange::Full)) => {
                self.due.render = true;
                if let Some(value) = self.controller.snapshot() {
                    sync_tray(&mut self.tray, &mut self.tray_source, value);
                }
            }
            Ok(Some(TickChange::FrameOnly)) => self.due.frame = true,
            Ok(_) => {}
            Err(error) => eprintln!("engine: {error}"),
        }
        self.prefetch();
        self.reschedule();
    }

    fn shown(&self) -> bool {
        self.controller.snapshot().is_some_and(|snapshot| {
            snapshot["characterVisible"] == true
                && snapshot["overlayConfig"]["showCharacter"] != false
        })
    }

    /// Decode the first frames of the next pose before they are needed.
    fn prefetch(&mut self) {
        let paths = self.controller.pending_frame_paths();
        // An emptied list means the pose started; keep what was fetched for it.
        if paths.is_empty() || paths == self.prefetched.as_slice() || !self.shown() {
            return;
        }
        self.prefetched = paths.to_vec();
        let sprites = self.scene.sprites.as_ref();
        self.scene
            .cache
            .prefetch(&self.prefetched, |path| load_sprite(sprites, path).ok());
    }

    fn reschedule(&mut self) {
        let now = now_ms();
        let shown = self.shown();
        let engine = self.controller.engine_mut();
        self.next_tick = reschedule_at(
            shown,
            Deadlines {
                now,
                engine_wake: engine.next_wake_at(now),
                persist: engine.persist_deadline(),
                fallback: self.fallback,
            },
        );
    }

    fn command(&mut self, command: Command) {
        if command == Command::Quit {
            self.quit.get_or_insert_with(Instant::now);
            return;
        }
        let result = self.controller.handle(command, now_ms());
        self.emitted(result);
        self.sync_quality();
    }

    /// Follow a changed `frameQuality` setting.
    fn sync_quality(&mut self) {
        let wanted = Quality::parse(&self.controller.frame_quality().0);
        if wanted == self.quality.state.desired() {
            return;
        }
        let readiness = if wanted == Quality::Hq {
            self.quality.dirs.readiness()
        } else {
            Readiness::Ready
        };
        let steps = self.quality.state.desire(wanted, readiness);
        self.apply_quality(steps);
    }

    /// Handle a report of the extraction worker.
    fn quality_event(&mut self, event: &ExtractEvent) {
        if let ExtractEventKind::Failed(error) = &event.kind {
            eprintln!("frame quality: {error}");
        }
        let dirs = &self.quality.dirs;
        let steps = self
            .quality
            .state
            .on_event(event, || dirs.readiness() == Readiness::Ready);
        if !self.quality.state.extracting()
            && let Some(worker) = self.quality.worker.take()
        {
            // Its last report arrived, so the thread is ending.
            worker.join();
        }
        self.apply_quality(steps);
    }

    /// Carry out the steps of the quality state machine; the next tick emits them.
    fn apply_quality(&mut self, steps: Vec<Step>) {
        self.due.tick |= !steps.is_empty();
        for step in steps {
            match step {
                Step::Use(quality) => {
                    let dir = self.quality.dirs.frame_cache_dir(quality).to_path_buf();
                    self.scene.set_sprite_cache(&dir, quality == Quality::Hq);
                    self.prefetched.clear();
                    self.controller.set_frame_cache_dir(dir);
                    self.due.render = true;
                }
                Step::Spawn(generation) => {
                    let sender = self.quality.sender.clone();
                    let spawned =
                        Worker::spawn(self.quality.dirs.clone(), generation, move |event| {
                            // The loop is gone only while the overlay shuts down.
                            let _ = sender.send(event);
                        });
                    match spawned {
                        Ok(worker) => self.quality.worker = Some(worker),
                        Err(error) => {
                            let kind = ExtractEventKind::Failed(error.to_string());
                            // The failure replaces the remaining steps of this run.
                            return self.quality_event(&ExtractEvent { generation, kind });
                        }
                    }
                }
                Step::Cancel => {
                    if let Some(worker) = self.quality.worker.take() {
                        worker.stop();
                    }
                }
                Step::Progress(progress) => {
                    self.controller
                        .set_hq_extract(progress.map_or(HqExtract::Idle, |(done, total)| {
                            HqExtract::Extracting { done, total }
                        }));
                }
                Step::Status(status) => {
                    let values = match status {
                        Status::Started { total } => json!({"done":0,"total":total}),
                        Status::Completed | Status::Failed => Value::Null,
                    };
                    if let Err(error) = self.controller.show_status(
                        status.key(),
                        &values,
                        now_ms(),
                        STATUS_BUBBLE_MS,
                    ) {
                        eprintln!("frame quality: {error}");
                    }
                }
                Step::Revert => {
                    if let Err(error) = self.controller.revert_frame_quality() {
                        eprintln!("settings: {error}");
                    }
                }
            }
        }
    }

    fn bridge(&mut self, value: &Value) {
        match Command::from_json(value) {
            Some(command) => self.command(command),
            None => eprintln!("ignored command: {value}"),
        }
    }

    fn apply(&mut self, effects: Vec<Effect>) -> Result<(), Box<dyn Error>> {
        for effect in effects {
            self.due.render = true;
            let scene = &mut self.scene;
            match effect {
                Effect::DismissMenus => scene.client.close_menu(),
                Effect::Command(value) => self.bridge(&value),
                Effect::ToggleRingReveal => scene.revealed = !scene.revealed,
                Effect::ToggleCard(target) => {
                    if let Some(ring) = target.index().checked_sub(1) {
                        scene.rings[ring].card_open = !scene.rings[ring].card_open;
                    }
                }
                Effect::OpenMenu { target, at, serial } => {
                    let snapshot = self.controller.snapshot().ok_or("missing snapshot")?;
                    let window = match target {
                        Target::Character => &scene.character,
                        Target::Context => &scene.rings[0].window,
                        Target::Quota => &scene.rings[1].window,
                    };
                    scene.client.open_menu(
                        window,
                        build_menu_spec(snapshot),
                        at,
                        Some(serial),
                        scene.menu_mode,
                    )?;
                }
                Effect::Move { target, margins } => {
                    scene.drag_margins[target.index()] = Some(margins);
                    let window = match target {
                        Target::Character => &scene.character,
                        Target::Context => &scene.rings[0].window,
                        Target::Quota => &scene.rings[1].window,
                    };
                    scene.client.request_frame(window);
                    // One commit per frame: present before reading more motion.
                    self.render();
                }
                Effect::DragFinished(target) => scene.drag_margins[target.index()] = None,
            }
        }
        Ok(())
    }

    fn pointer(
        &mut self,
        target: Target,
        at: (f64, f64),
        kind: PointerKind,
    ) -> Result<(), Box<dyn Error>> {
        let snapshot = self.snapshot()?;
        let config = &snapshot["overlayConfig"];
        let hits = self.scene.layout_for(&snapshot, target)?.0.hits;
        let effects = match kind {
            PointerKind::Press { button, serial } => match Button::from_code(button) {
                Some(button) => {
                    let press = ButtonPress {
                        target,
                        button,
                        at,
                        serial,
                        hits,
                        context: self.scene.drag_context(target, config),
                    };
                    let menu_open = self.scene.client.menu_is_open();
                    self.scene.input.press(press, config, menu_open)
                }
                None => Vec::new(),
            },
            PointerKind::Release { button } if Button::from_code(button) == Some(Button::Left) => {
                self.scene.input.release(config)
            }
            PointerKind::Enter | PointerKind::Motion => self.scene.input.motion(at, Instant::now()),
            PointerKind::Scroll { value120, distance } => self
                .scene
                .input
                .scroll(target, at, &hits, value120, distance, config),
            PointerKind::Release { .. } | PointerKind::Leave => Vec::new(),
        };
        self.apply(effects)?;
        self.scene
            .client
            .set_cursor(if self.scene.input.is_dragging() {
                Cursor::Grabbing
            } else {
                hover_cursor(target, &hits, at)
            });
        Ok(())
    }

    fn ui_events(&mut self) -> Result<(), Box<dyn Error>> {
        for event in self.scene.client.take_events() {
            match event {
                UiEvent::Pointer { window, at, kind } => {
                    let target = [Target::Character, Target::Context, Target::Quota]
                        .into_iter()
                        .find(|target| self.scene.window(*target).id() == window);
                    if let Some(target) = target {
                        self.pointer(target, at, kind)?;
                    }
                }
                UiEvent::Frame(_) => {
                    let effects = self.scene.input.frame_done(Instant::now());
                    self.apply(effects)?;
                }
                UiEvent::Menu(value) => self.bridge(&value),
            }
        }
        let effects = self.scene.input.frame_timeout(Instant::now());
        self.apply(effects)?;
        if let Some(error) = self.scene.client.take_menu_error() {
            eprintln!("menu: {error}");
        }
        Ok(())
    }

    /// Follow the connected outputs and the `monitor` setting: publish the output list,
    /// and move windows whose output is no longer the wanted one.
    ///
    /// When every window already matches this does nothing, so a drag in progress is
    /// never disturbed. Saved margins and widget positions are left alone; layout clamps
    /// them to the new output.
    fn sync_monitor(&mut self) -> Result<(), Box<dyn Error>> {
        let monitors = self.scene.client.connected_monitors();
        if self.controller.set_monitors(monitors.clone()) {
            let result = self.controller.tick_in_place(now_ms());
            self.ticked(result);
        }
        let preferred = self
            .controller
            .snapshot()
            .and_then(|snapshot| snapshot["overlayConfig"]["monitor"].as_str())
            .map(str::to_owned);
        self.scene.client.set_preferred_output(preferred.as_deref());
        let desired = monitor::resolve_target(preferred.as_deref(), &monitors);
        let mut rebinds = Vec::new();
        for target in [Target::Character, Target::Context, Target::Quota] {
            let window = self.scene.window(target);
            let closed = self.scene.client.is_closed(window);
            match monitor::decide_rebind(&desired, window.bound_output(), closed) {
                RebindDecision::Keep => {}
                RebindDecision::ClearBoundFallback => self.scene.clear_bound(target),
                RebindDecision::Rebind(output) => rebinds.push((target, output)),
            }
        }
        if rebinds.is_empty() {
            return Ok(());
        }
        // A press or menu belongs to a surface that is about to go away.
        let effects = self.scene.input.cancel();
        self.apply(effects)?;
        self.scene.drag_margins = [None; 3];
        self.scene.client.close_menu();
        self.scene.client.set_cursor(Cursor::Default);
        let snapshot = self.snapshot()?;
        for (target, output) in rebinds {
            let size = self.scene.client.output_size(output.as_deref());
            let (surfaces, _) = self.scene.layout_on(&snapshot, target, size)?;
            let geometry = match target {
                Target::Character => &surfaces.character,
                Target::Context => &surfaces.context,
                Target::Quota => &surfaces.quota,
            };
            if target == Target::Character {
                // The children go before the surface they hang from.
                self.scene.drop_sprite_surfaces();
            }
            self.scene.rebind(target, geometry);
            if target == Target::Character {
                self.scene.ensure_sprite_surfaces()?;
            }
        }
        self.due.render = true;
        Ok(())
    }

    /// Save the monitor after the current one; the rebind follows from the new setting.
    fn next_monitor(&mut self) {
        let monitors = self.scene.client.connected_monitors();
        let preferred = self
            .controller
            .snapshot()
            .and_then(|snapshot| snapshot["overlayConfig"]["monitor"].as_str());
        let active = self
            .scene
            .client
            .window_entered_output(&self.scene.character)
            .or_else(|| self.scene.character.bound_output().map(str::to_owned));
        if let Some(next) = monitor::cycle_next_monitor(preferred, active.as_deref(), &monitors) {
            self.command(Command::SetConfig(json!({"monitor": next})));
        }
    }

    fn render_frame(&mut self) {
        self.due.frame = false;
        let done = self
            .controller
            .snapshot()
            .ok_or_else(|| Box::<dyn Error>::from("missing snapshot"))
            .and_then(|snapshot| self.scene.render_frame_only(snapshot));
        match done {
            Ok(true) => {}
            Ok(false) => self.render(),
            Err(error) => eprintln!("render: {error}"),
        }
    }

    fn render(&mut self) {
        self.due.render = false;
        self.due.frame = false;
        let docked = self
            .controller
            .snapshot()
            .ok_or_else(|| Box::<dyn Error>::from("missing snapshot"))
            .and_then(|snapshot| self.scene.render(snapshot));
        match docked {
            Ok(docked) => {
                if let Some(command) = docking_change(&mut self.docked, docked) {
                    self.command(command);
                }
            }
            Err(error) => eprintln!("render: {error}"),
        }
    }

    /// Work through everything the sources queued.
    fn process(&mut self, watcher: &mut RuntimeWatcher) -> Result<(), Box<dyn Error>> {
        if self.fallback != watcher.is_fallback() {
            self.fallback = watcher.is_fallback();
            self.reschedule();
        }
        for signal in std::mem::take(&mut self.signals) {
            match signal_action(signal, &self.signal_path) {
                SignalAction::Command(command) => self.command(command),
                SignalAction::NextMonitor => self.next_monitor(),
            }
        }
        for event in std::mem::take(&mut self.tray_events) {
            match event {
                TrayEvent::Activate => {
                    self.command(Command::SetVisibility(Visibility::Toggle));
                }
                TrayEvent::SecondaryActivate => {
                    self.bridge(&json!({"type":"action","name":"feed"}));
                }
                TrayEvent::Command(value) => self.bridge(&value),
            }
        }
        if self.quit.is_some() {
            return Ok(());
        }
        self.ui_events()?;
        let now = now_ms();
        if std::mem::take(&mut self.watch_ping) {
            // Let the writer finish and collect the events the debounce dropped.
            self.settle = Some(now + DEBOUNCE.as_secs_f64() * 1000.0);
        }
        if self.settle.is_some_and(|at| now >= at) {
            self.settle = None;
            self.due.tick = true;
        }
        if watcher.is_fallback() && now >= self.next_tick {
            self.due.tick |= watcher.poll_fallback_changes();
        }
        if self
            .controller
            .engine_mut()
            .persist_deadline()
            .is_some_and(|at| now >= at)
        {
            self.controller.engine_mut().service_persist(now);
        }
        if std::mem::take(&mut self.due.tick) || now >= self.next_tick {
            let result = self.controller.tick_in_place(now);
            self.ticked(result);
        }
        let layout_changed = self.scene.client.take_layout_change();
        self.due.render |= layout_changed;
        if (layout_changed || self.due.render)
            && let Err(error) = self.sync_monitor()
        {
            eprintln!("monitor: {error}");
        }
        if self.due.render {
            self.render();
        } else if self.due.frame {
            self.render_frame();
        }
        Ok(())
    }

    /// How long the loop may sleep.
    fn wait(&self) -> Duration {
        let now = now_ms();
        let until = |at: f64| Duration::from_secs_f64((at - now).max(0.0) / 1000.0);
        let mut wait = until(self.next_tick);
        if let Some(at) = self.settle {
            wait = wait.min(until(at));
        }
        if let Some(deadline) = self.scene.input.frame_deadline() {
            wait = wait.min(deadline.saturating_duration_since(Instant::now()));
        }
        wait
    }
}

/// Resident set size from `/proc/self/status`.
fn rss_mib() -> f64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find_map(|line| line.strip_prefix("VmRSS:"))
                .and_then(|value| value.split_whitespace().next()?.parse::<u32>().ok())
        })
        .map_or(0.0, |kib| f64::from(kib) / 1024.0)
}

/// Rates since the last report; reporting never adds a wakeup of its own.
struct Stats {
    since: Instant,
    wakeups: u32,
    commits: u64,
}

impl Stats {
    fn wake(&mut self, app: &App) {
        self.wakeups += 1;
        let elapsed = self.since.elapsed().as_secs_f64();
        if elapsed < 1.0 {
            return;
        }
        let counts = app.scene.client.commit_counts();
        let commits =
            counts.character + counts.sprite + counts.shadow + counts.context + counts.quota;
        let visible = app
            .controller
            .snapshot()
            .is_some_and(|snapshot| snapshot["characterVisible"] == true);
        eprintln!(
            "stats visible={visible} wakeups_per_s={:.2} commits_per_s={:.2} rss_mib={:.1}",
            f64::from(self.wakeups) / elapsed,
            f64::from(u32::try_from(commits - self.commits).unwrap_or(u32::MAX)) / elapsed,
            rss_mib()
        );
        self.since = Instant::now();
        self.wakeups = 0;
        self.commits = commits;
    }
}

struct PidFile(PathBuf, u64);

impl Drop for PidFile {
    fn drop(&mut self) {
        pid::remove_owned_pid(&self.0, self.1);
    }
}

fn insert<S, D>(
    handle: &LoopHandle<'_, D>,
    source: S,
    callback: impl FnMut(S::Event, &mut S::Metadata, &mut D) -> S::Ret + 'static,
) -> Result<(), Box<dyn Error>>
where
    S: calloop::EventSource + 'static,
    D: 'static,
{
    handle
        .insert_source(source, callback)
        .map(|_| ())
        .map_err(|error| io::Error::other(error.to_string()).into())
}

/// Run the overlay until it is told to quit.
///
/// # Errors
/// Returns an error if the PID file is taken, the compositor lacks a required
/// protocol or its connection fails, or the engine cannot start.
pub fn run(config: &AppConfig) -> Result<(), Box<dyn Error>> {
    let mut event_loop: EventLoop<App> = EventLoop::try_new()?;
    let handle = event_loop.handle();
    // Installed first, so an early signal cannot kill us with the PID file held.
    let _signals = insert_signal_sources(&handle, |app: &mut App, signal| {
        app.signals.push(signal);
    })?;
    let pid_file = match &config.pid_path {
        Some(path) => {
            pid::acquire(path)?;
            let owner = u64::from(std::process::id());
            install_pid_panic_hook(path.clone(), owner);
            Some(PidFile(path.clone(), owner))
        }
        None => None,
    };

    let (mut app, mut watcher) = start(config, &handle)?;
    main_loop(config, &mut event_loop, &mut app, &mut watcher)?;

    let quit = app.quit.unwrap_or_else(Instant::now);
    // Cancel a running extraction and reap its ffmpeg before anything else stops.
    if let Some(worker) = app.quality.worker.take() {
        worker.stop();
    }
    app.controller.shutdown();
    app.tray.shutdown();
    drop(pid_file);
    if config.stats {
        eprintln!(
            "shutdown_ms={:.2} rss_mib={:.1}",
            quit.elapsed().as_secs_f64() * 1000.0,
            rss_mib()
        );
    }
    Ok(())
}

/// Frame quality at startup: ready high-quality frames are shown from the first frame
/// on, so that step is carried out here. Returns the directories, the state, the
/// wanted quality and its readiness.
fn initial_quality(
    config: &AppConfig,
    controller: &mut Controller<Mulberry32>,
) -> (QualityDirs, QualityState, Quality, Readiness) {
    let dirs = QualityDirs::new(
        &config.paths.plugin_dir,
        &config.paths.skin_packs_dir,
        &config.paths.frame_cache_dir,
    );
    let mut state = QualityState::default();
    let wanted = Quality::parse(&controller.frame_quality().0);
    let readiness = if wanted == Quality::Hq {
        dirs.readiness()
    } else {
        Readiness::Ready
    };
    if wanted == Quality::Hq && readiness == Readiness::Ready {
        state.desire(Quality::Hq, Readiness::Ready);
        controller.set_frame_cache_dir(dirs.hq.clone());
    }
    (dirs, state, wanted, readiness)
}

/// Create the engine, watcher, tray and windows and register their sources.
fn start(
    config: &AppConfig,
    handle: &LoopHandle<'_, App>,
) -> Result<(App, RuntimeWatcher), Box<dyn Error>> {
    let (quota_ping, quota_source) = ping::make_ping()?;
    let mut controller = controller(config, quota_ping)?;
    insert(handle, quota_source, |(), (), app: &mut App| {
        app.due.tick = true;
    })?;
    let (watch_ping, watch_source) = ping::make_ping()?;
    insert(handle, watch_source, |(), (), app: &mut App| {
        app.watch_ping = true;
    })?;
    std::fs::create_dir_all(&config.paths.runtime_dir)?;
    let watcher = RuntimeWatcher::new(
        &config.paths.runtime_dir,
        Arc::new(move || watch_ping.ping()),
    );
    let (tray_sender, tray_source) = channel::channel();
    insert(handle, tray_source, |event, (), app: &mut App| {
        if let channel::Event::Msg(event) = event {
            app.tray_events.push(event);
        }
    })?;
    let tray = if config.tray {
        TrayHandle::spawn(tray_sender)
    } else {
        TrayHandle::disabled()
    };

    let (quality_sender, quality_source) = channel::channel();
    insert(handle, quality_source, |event, (), app: &mut App| {
        if let channel::Event::Msg(event) = event {
            app.quality_event(&event);
        }
    })?;
    let (dirs, quality, wanted, readiness) = initial_quality(config, &mut controller);

    let first = controller.tick(now_ms())?.ok_or("missing snapshot")?;
    let scene = Scene::new(
        &first.value,
        config.menu_mode,
        dirs.frame_cache_dir(quality.active()),
        quality.active(),
    )?;
    insert(
        handle,
        Generic::new(scene.client.poll_fd()?, Interest::READ, Mode::Level),
        |_, _, app: &mut App| {
            if let Err(error) = app.scene.client.read_events() {
                app.failure = Some(error.to_string());
            }
            Ok(PostAction::Continue)
        },
    )?;

    let mut app = App {
        scene,
        controller,
        tray,
        tray_source: Value::Null,
        prefetched: Vec::new(),
        fallback: watcher.is_fallback(),
        signal_path: config.signal_path.clone(),
        signals: Vec::new(),
        tray_events: Vec::new(),
        watch_ping: false,
        due: Due {
            tick: false,
            render: true,
            frame: false,
        },
        docked: false,
        quit: None,
        failure: None,
        next_tick: 0.0,
        settle: None,
        quality: QualityRuntime {
            state: quality,
            dirs,
            worker: None,
            sender: quality_sender,
        },
    };
    app.emitted(Ok(Some(Emission {
        value: first.value,
        changed: true,
    })));
    if wanted != app.quality.state.active() {
        // Standard frames show while the high-quality ones are extracted.
        let steps = app.quality.state.desire(wanted, readiness);
        app.apply_quality(steps);
    }
    if let Err(error) = app.sync_monitor() {
        eprintln!("monitor: {error}");
    }
    Ok((app, watcher))
}

/// Sleep until a source or deadline fires, then work through it, until quit.
fn main_loop(
    config: &AppConfig,
    event_loop: &mut EventLoop<'_, App>,
    app: &mut App,
    watcher: &mut RuntimeWatcher,
) -> Result<(), Box<dyn Error>> {
    let start = Instant::now();
    let mut stats = Stats {
        since: start,
        wakeups: 0,
        commits: 0,
    };
    while app.quit.is_none() {
        app.scene.client.dispatch_pending()?;
        app.process(watcher)?;
        if app.quit.is_some() {
            break;
        }
        app.scene.client.flush()?;
        let mut wait = app.wait();
        if let Some(duration) = config.duration {
            let left = duration.saturating_sub(start.elapsed());
            if left.is_zero() {
                app.command(Command::Quit);
                break;
            }
            wait = wait.min(left);
        }
        event_loop.dispatch(wait, app)?;
        if let Some(error) = app.failure.take() {
            return Err(error.into());
        }
        if config.stats {
            stats.wake(app);
        }
    }

    Ok(())
}
