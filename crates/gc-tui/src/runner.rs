//! The TUI application (`runTui` in `src/tui.mjs`) and its event loop.
//!
//! [`TuiApp`] holds all state and performs no OS access of its own beyond the engine: output,
//! time and the clipboard are handles, and input arrives as [`WakeEvent`]s. [`run_tui`] connects
//! it to the terminal. The loop sleeps until [`TuiApp::next_deadline`] or the next event, and a
//! frame equal to the shown one writes nothing.

use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, IsTerminal, Read, Write},
    sync::{
        Arc,
        mpsc::{self, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use gc_core::paths::Paths;
use gc_core::watch::{FALLBACK_POLL, RuntimeWatcher};
use gc_engine::{
    clock::LocalClock,
    engine::{
        companion::{Engine, EngineOptions},
        files::EngineFilePaths,
        live_sources::{EngineSources, HostSourceOptions},
        paths::CompanionPaths,
    },
    l10n::{player_name::sanitize_player_name, t},
    random::Mulberry32,
    snapshot::Snapshot,
};
use serde_json::{Map, Value, json};

use crate::{
    debug_log::{BubbleDebugLogger, InputDebugLogger, bubble_debug_enabled, input_debug_enabled},
    gesture::{DragSpan, GestureEffect, MouseGestureController, WheelGate},
    input::{
        CellSizeEvent, KittyErrorEvent, MouseButton, MouseEventKind, MouseInputEvent,
        TerminalInputParser, TextEditEvent, TuiAction,
    },
    pose_picker::{
        PosePickerActionRef, PosePickerEntry, PosePickerEvent, PosePickerEventOutcome,
        PosePickerFormatOptions, PosePickerKind, PosePickerMode, PosePickerState,
        apply_pose_picker_event, build_pose_picker_items, close_pose_picker,
        create_pose_picker_state, format_pose_picker_lines, get_picker_list_rows, open_pose_picker,
    },
    render::{
        cell_diff::CellBuffer,
        chrome::{
            MouseContext, NameEditState, ResolvedMouseAction, TuiLayout, compute_layout,
            format_bubble_box, format_footer, format_header, format_help_lines,
            format_metric_lines, format_standby_lines, format_too_small_lines,
            resolve_mouse_action,
        },
        halfblock::HalfblockRenderer,
        kitty::{KittyBox, KittyRenderOptions, KittyRenderer, PoseLayout, preload_pose_lookahead},
    },
    selection::{
        SelectionRange, copy_to_clipboard, extract_selected_text, highlight_row_line,
        normalize_selection,
    },
    signals::{SignalEvent, SignalWatcher},
    sprite_geometry::{
        DEFAULT_CELL_ASPECT, SpriteAnchor, cell_aspect_from_cell_px, cell_aspect_from_window,
        sanitize_cell_aspect,
    },
    terminal::{CrosstermBackend, TerminalGuard, install_panic_restore_hook},
    text::{split_graphemes, strip_ansi, truncate_display},
};

/// How long a lone ESC waits for the rest of a sequence.
pub const ESCAPE_HOLD_MS: f64 = 30.0;
/// How long a resize must be quiet before the screen is rebuilt.
pub const RESIZE_SETTLE_MS: f64 = 120.0;
/// Delay between a file notification and the read, so that writes can finish.
pub const FILE_SETTLE_MS: f64 = 5.0;
/// Frame interval of the working-bubble sweep.
pub const SWEEP_TICK_MS: f64 = 33.0;
/// Frame interval of sprite animation and of pending preloads.
pub const ANIMATION_TICK_MS: f64 = 42.0;
/// Longest sleep, matching the presence and background source intervals.
pub const IDLE_CEILING_MS: f64 = 2000.0;
/// Shortest sleep for an overdue engine deadline, so that the loop cannot spin.
const MIN_WAIT_MS: f64 = 10.0;
/// Smallest Kitty image budget of the application: the pinned first frames plus a whole clip
/// and two whole clips (`wave` followed by `idle`) must fit, or a looping clip evicts every
/// frame just before it is shown again.
const KITTY_RUNTIME_MIN_IMAGES: usize = 288;
/// Bytes of undecoded input kept for the input log.
const DEBUG_RAW_BYTES: usize = 8192;
const MOUSE_ON: &str = "\x1b[?1000h\x1b[?1002h\x1b[?1006h";
const MOUSE_OFF: &str = "\x1b[?1006l\x1b[?1002l\x1b[?1000l";
/// Asks the terminal for its cell size in pixels; the reply is `ESC [ 6 ; <h> ; <w> t`.
const CELL_SIZE_QUERY: &str = "\x1b[16t";
/// Cell aspect ratios closer than this count as unchanged.
const CELL_ASPECT_EPS: f64 = 1e-4;

/// Settings of one run, from the command line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TuiRunOptions {
    /// `kitty` or `halfblock`; `None` detects.
    pub renderer: Option<String>,
    /// Sprite scale.
    pub scale: Option<String>,
    /// UI language.
    pub language: Option<String>,
    /// Player name; empty clears it.
    pub player_name: Option<String>,
    /// Outfit.
    pub skin: Option<String>,
    /// API estimate provider for this session.
    pub api_provider: Option<String>,
    /// Session character mode: `auto`, `gemini` or `claude`.
    pub character: Option<String>,
    /// API estimate period for this session.
    pub api_period: Option<String>,
    /// Mouse reporting; on by default.
    pub mouse: Option<bool>,
    /// Show the character without Antigravity.
    pub always_show: bool,
}

/// Why the loop woke up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WakeEvent {
    /// Bytes from the terminal.
    Stdin(Vec<u8>),
    /// The terminal input closed.
    StdinEof,
    /// A signal.
    Signal(SignalEvent),
    /// A signal is queued on the watcher's own channel.
    SignalReady,
    /// A runtime file changed.
    FilesChanged,
    /// A quota fetch finished.
    QuotaUpdated,
}

/// Where frames go.
pub trait TuiOutput {
    /// Write and flush.
    ///
    /// # Errors
    /// Returns the underlying write error.
    fn write(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// Terminal size as `(cols, rows)`.
    fn size(&self) -> (i32, i32);
    /// Cell aspect ratio (`height / width`) measured synchronously, if available.
    fn cell_aspect(&self) -> Option<f64> {
        None
    }
    /// Whether this output supports querying cell size with `CSI 16 t`.
    fn supports_cell_size_query(&self) -> bool {
        false
    }
}

/// Wall time in epoch milliseconds.
pub trait ClockSource {
    /// The current time.
    fn now_ms(&self) -> f64;
}

/// Receiver of copied text.
pub trait ClipboardSink {
    /// Copy `text`, best effort.
    fn copy(&mut self, text: &str);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Picker,
    Help,
    Standby,
    TooSmall,
    Sprite,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ViewKey {
    kitty: bool,
    scale: String,
    view: View,
    skin: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Life {
    Running,
    Quitting,
    Closed,
}

/// What the pane cells hold on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaneCells {
    /// Possibly text or halfblocks, which the next graphics frame has to blank.
    Drawn,
    /// Nothing, under a graphics frame.
    Blank,
}

#[derive(Debug, Default)]
struct Pane {
    graphics: String,
    /// Columns, rows and pose of the drawn halfblock frame.
    halfblock: Option<(usize, usize, PoseLayout)>,
    /// Text rows of the pane; empty when the pane is only graphics or halfblock cells.
    lines: Vec<String>,
}

/// Everything outside the snapshot that the header, bubble, metrics and footer depend on.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ChromeKey {
    layout: TuiLayout,
    standby: bool,
    selection: Option<SelectionRange>,
    picker_active: bool,
    picker_mode: PosePickerMode,
    mouse_enabled: bool,
    name_edit: NameEditState,
}

/// Whether every snapshot member that the chrome reads is unchanged.
fn chrome_snapshot_unchanged(prev: &Snapshot, next: &Snapshot) -> bool {
    let icon = |snap: &Snapshot| snap.action.as_ref().map(|action| action["icon"].clone());
    prev.active_skin_id == next.active_skin_id
        && prev.pose == next.pose
        && prev.pose_label == next.pose_label
        && prev.is_agent_working == next.is_agent_working
        && prev.bubble == next.bubble
        && prev.context == next.context
        && prev.quota == next.quota
        && prev.api_value == next.api_value
        && prev.toy == next.toy
        && prev.model_name == next.model_name
        && prev.tool == next.tool
        && prev.config == next.config
        && prev.character == next.character
        && icon(prev) == icon(next)
}

/// Construction settings of a [`TuiApp`].
#[derive(Debug)]
pub struct AppSettings {
    /// Whether mouse reporting starts on.
    pub mouse_enabled: bool,
    /// Time zone for time-of-day labels.
    pub local_clock: LocalClock,
    /// Input log.
    pub input_log: InputDebugLogger,
    /// Bubble log.
    pub bubble_log: BubbleDebugLogger,
}

/// The running application.
pub struct TuiApp<O: TuiOutput> {
    engine: Engine<Mulberry32>,
    out: O,
    clock: Box<dyn ClockSource>,
    clipboard: Box<dyn ClipboardSink>,
    settings: AppSettings,
    kitty: KittyRenderer,
    halfblock: HalfblockRenderer,
    cells: CellBuffer,
    size: (i32, i32),
    parser: TerminalInputParser,
    picker: PosePickerState,
    name_edit: NameEditState,
    gesture: MouseGestureController,
    wheel: WheelGate,
    grab: Option<(usize, usize)>,
    selection: Option<SelectionRange>,
    chrome: BTreeMap<usize, String>,
    last_chrome_key: Option<ChromeKey>,
    pane_cells: PaneCells,
    frame_buf: String,
    snapshot: Option<Snapshot>,
    view_key: Option<ViewKey>,
    force_place: bool,
    csi_cell_aspect: Option<f64>,
    queried_cell_size_for: Option<(i32, i32)>,
    last_cell_aspect: f64,
    pinned: VecDeque<std::path::PathBuf>,
    preload_busy: bool,
    debug_raw: Vec<u8>,
    escape_at: Option<f64>,
    resize_at: Option<f64>,
    files_at: Option<f64>,
    fallback: bool,
    life: Life,
}

impl<O: TuiOutput> std::fmt::Debug for TuiApp<O> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TuiApp")
            .field("size", &self.size)
            .field("life", &self.life)
            .finish_non_exhaustive()
    }
}

fn language(engine: &Engine<Mulberry32>) -> String {
    engine.config()["language"]
        .as_str()
        .unwrap_or("en")
        .to_owned()
}

fn translate(language: &str, key: &str, values: &Value) -> String {
    t(language, key, values).unwrap_or_default()
}

fn mouse_json(event: &MouseInputEvent) -> Value {
    let button = match event.button {
        MouseButton::Left => "left",
        MouseButton::Middle => "middle",
        MouseButton::Right => "right",
        MouseButton::WheelUp => "wheel_up",
        MouseButton::WheelDown => "wheel_down",
    };
    let kind = match event.kind {
        MouseEventKind::Press => "press",
        MouseEventKind::Release => "release",
        MouseEventKind::Drag => "drag",
        MouseEventKind::Wheel => "wheel",
    };
    json!({"type": "mouse", "button": button, "kind": kind, "col": event.col, "row": event.row,
        "shift": event.shift, "alt": event.alt, "ctrl": event.ctrl})
}

fn text_event_json(event: &TextEditEvent) -> Value {
    match event {
        TextEditEvent::Insert(text) => json!({"type": "insert", "text": text}),
        other => debug_json(other),
    }
}

/// `{"type": ...}` from the variant's debug form.
fn debug_json(event: &impl std::fmt::Debug) -> Value {
    json!({ "type": format!("{event:?}") })
}

fn kitty_config(snap: &Snapshot) -> bool {
    snap.config["renderer"] == "kitty"
}

impl<O: TuiOutput> TuiApp<O> {
    /// An application over an engine that already has its sources.
    pub fn new(
        engine: Engine<Mulberry32>,
        out: O,
        clock: Box<dyn ClockSource>,
        clipboard: Box<dyn ClipboardSink>,
        settings: AppSettings,
    ) -> Self {
        let pinned: VecDeque<_> = engine.get_first_frame_paths().into();
        let kitty_budget = KITTY_RUNTIME_MIN_IMAGES.max(pinned.len() + 256);
        Self {
            engine,
            out,
            clock,
            clipboard,
            settings,
            kitty: KittyRenderer::with_options(kitty_budget, |path| std::fs::read(path)),
            halfblock: HalfblockRenderer::new(),
            cells: CellBuffer::new(0, 0),
            size: (0, 0),
            parser: TerminalInputParser::new(),
            picker: create_pose_picker_state(),
            name_edit: NameEditState::default(),
            gesture: MouseGestureController::new(),
            wheel: WheelGate::default(),
            grab: None,
            selection: None,
            chrome: BTreeMap::new(),
            last_chrome_key: None,
            pane_cells: PaneCells::Drawn,
            frame_buf: String::new(),
            snapshot: None,
            view_key: None,
            force_place: true,
            csi_cell_aspect: None,
            queried_cell_size_for: None,
            last_cell_aspect: DEFAULT_CELL_ASPECT,
            pinned,
            preload_busy: false,
            debug_raw: Vec::new(),
            escape_at: None,
            resize_at: None,
            files_at: None,
            fallback: false,
            life: Life::Running,
        }
    }

    /// The cell aspect ratio in use: the measured one, else a `CSI 16 t` reply, else the default.
    fn resolved_cell_aspect(&self) -> f64 {
        sanitize_cell_aspect(self.out.cell_aspect().or(self.csi_cell_aspect))
    }

    /// Adopt the last valid `CSI 16 t` reply; a different ratio places the sprite again.
    fn apply_cell_sizes(&mut self, events: &[CellSizeEvent]) {
        let Some(aspect) = events
            .iter()
            .rev()
            .find_map(|e| cell_aspect_from_cell_px(e.width_px, e.height_px))
        else {
            return;
        };
        let previous = self.resolved_cell_aspect();
        self.csi_cell_aspect = Some(aspect);
        if (self.resolved_cell_aspect() - previous).abs() > CELL_ASPECT_EPS {
            self.force_place = true;
        }
    }

    /// Replace the graphics renderer, for example with one reading virtual files.
    pub fn set_kitty_renderer(&mut self, kitty: KittyRenderer) {
        self.kitty = kitty;
    }

    /// The image budget of the graphics renderer.
    #[must_use]
    pub const fn kitty_max_images(&self) -> usize {
        self.kitty.max_images()
    }

    /// The engine.
    #[must_use]
    pub const fn engine(&self) -> &Engine<Mulberry32> {
        &self.engine
    }

    /// The output handle.
    #[must_use]
    pub const fn output(&self) -> &O {
        &self.out
    }

    /// The output handle, mutably.
    pub const fn output_mut(&mut self) -> &mut O {
        &mut self.out
    }

    /// The snapshot of the last rendered frame.
    #[must_use]
    pub const fn snapshot(&self) -> Option<&Snapshot> {
        self.snapshot.as_ref()
    }

    /// Pose picker state.
    #[must_use]
    pub const fn picker(&self) -> &PosePickerState {
        &self.picker
    }

    /// Name editor state.
    #[must_use]
    pub const fn name_edit(&self) -> &NameEditState {
        &self.name_edit
    }

    /// Whether mouse reporting is on.
    #[must_use]
    pub const fn mouse_enabled(&self) -> bool {
        self.settings.mouse_enabled
    }

    /// Whether the loop should end.
    #[must_use]
    pub const fn should_quit(&self) -> bool {
        !matches!(self.life, Life::Running)
    }

    fn quit(&mut self) {
        if self.life == Life::Running {
            self.life = Life::Quitting;
        }
    }

    /// Shorten the sleep ceiling while the file watcher is in fallback mode.
    pub const fn set_fallback(&mut self, fallback: bool) {
        self.fallback = fallback;
    }

    /// Apply one event. Call [`Self::step`] afterwards to show the result.
    ///
    /// # Errors
    /// Returns an output write error.
    pub fn handle(&mut self, event: WakeEvent) -> io::Result<()> {
        let now = self.clock.now_ms();
        match event {
            WakeEvent::Stdin(bytes) => self.on_bytes(&bytes, now)?,
            WakeEvent::StdinEof | WakeEvent::Signal(SignalEvent::Terminate(_)) => self.quit(),
            WakeEvent::Signal(SignalEvent::Resize) => {
                self.reset_gesture(now);
                self.force_place = true;
                self.resize_at = Some(now + RESIZE_SETTLE_MS);
            }
            WakeEvent::FilesChanged => {
                // The latest report counts, so that the events it absorbed are read too.
                self.files_at = Some(now + FILE_SETTLE_MS);
            }
            // The next tick takes the worker's updates.
            WakeEvent::QuotaUpdated | WakeEvent::SignalReady => {}
        }
        Ok(())
    }

    /// Run the timers that are due and render.
    ///
    /// # Errors
    /// Returns an output write error.
    pub fn step(&mut self) -> io::Result<()> {
        if self.should_quit() {
            return Ok(());
        }
        let now = self.clock.now_ms();
        if self.escape_at.is_some_and(|at| now >= at) {
            self.escape_at = None;
            self.dispatch(b"\x1b", now)?;
        }
        if self.files_at.is_some_and(|at| now >= at) {
            self.files_at = None;
        }
        if self.engine.persist_deadline().is_some_and(|at| now >= at) {
            self.engine.service_persist(now);
        }
        if self.resize_at.is_some_and(|at| now >= at) {
            self.resize_at = None;
            let mut settle = "\x1b[2J".to_owned();
            if self.engine.config()["renderer"] == "kitty" {
                settle += &self.kitty.reset_cache();
                self.pinned = self.engine.get_first_frame_paths().into();
            }
            self.out.write(settle.as_bytes())?;
            self.cells.invalidate_all();
            self.force_place = true;
            self.queried_cell_size_for = None;
        }
        if self.should_quit() {
            return Ok(());
        }
        self.render()
    }

    /// The time at which [`Self::step`] must next run if no event arrives.
    #[must_use]
    pub fn next_deadline(&self, now: f64) -> f64 {
        let ceiling = if self.fallback {
            FALLBACK_POLL.as_secs_f64() * 1000.0
        } else {
            IDLE_CEILING_MS
        };
        let mut deadline = now + ceiling;
        let mut offer = |at: f64| deadline = deadline.min(at);
        for at in [self.escape_at, self.resize_at, self.files_at]
            .into_iter()
            .flatten()
        {
            offer(at);
        }
        if let Some(at) = self.engine.persist_deadline() {
            offer(at.max(now + MIN_WAIT_MS));
        }
        if let Some(at) = self.engine.next_wake_at(now) {
            offer(at.max(now + MIN_WAIT_MS));
        }
        if let Some(snap) = &self.snapshot {
            let view = self.view_key.as_ref().map(|key| key.view);
            let layout = compute_layout(self.size.0, self.size.1);
            if snap.is_agent_working
                && snap.pose != "error"
                && layout.show_bubble
                && snap.config["showBubble"] == true
                && view != Some(View::Standby)
                && !self.name_edit.active
            {
                offer(now + SWEEP_TICK_MS);
            }
            if view == Some(View::Sprite) && snap.frame_count > 1 {
                offer(now + ANIMATION_TICK_MS);
            }
        }
        if self.preload_busy {
            offer(now + ANIMATION_TICK_MS);
        }
        deadline
    }

    /// Delete the images, save the configuration and stop the sources. Later calls do nothing.
    ///
    /// # Errors
    /// Returns an output write error; the configuration is saved regardless.
    pub fn shutdown(&mut self) -> io::Result<()> {
        if self.life == Life::Closed {
            return Ok(());
        }
        self.life = Life::Closed;
        let now = self.clock.now_ms();
        self.reset_gesture(now);
        self.engine.flush_persist();
        self.engine.dispose();
        let reset = self.kitty.reset_cache();
        self.out.write(reset.as_bytes())
    }

    fn tick(&mut self, now: f64) -> Option<Snapshot> {
        // A malformed hook file skips this frame; the next tick reads it again.
        self.engine.tick_sources(now).ok().map(|tick| tick.snapshot)
    }

    fn layout(&self) -> TuiLayout {
        let (cols, rows) = self.out.size();
        compute_layout(cols, rows)
    }

    fn on_bytes(&mut self, bytes: &[u8], now: f64) -> io::Result<()> {
        for &byte in bytes {
            if self.should_quit() {
                break;
            }
            if self.escape_at.take().is_some() {
                if b"[O_]aA".contains(&byte) {
                    self.dispatch(&[0x1b, byte], now)?;
                    continue;
                }
                self.dispatch(b"\x1b", now)?;
            }
            if byte == 0x1b && self.parser.pending_len() == 0 {
                self.escape_at = Some(now + ESCAPE_HOLD_MS);
            } else {
                self.dispatch(&[byte], now)?;
            }
        }
        Ok(())
    }

    /// Keep the raw bytes of a split sequence until it decodes.
    fn log_input(&mut self, mut events: Value, errors: &[KittyErrorEvent]) {
        if !self.settings.input_log.enabled() {
            return;
        }
        if let Some(object) = events.as_object_mut() {
            let errors: Vec<_> = errors
                .iter()
                .map(|e| json!({"imageId": e.image_id, "message": e.message}))
                .collect();
            object.insert("kittyErrors".to_owned(), errors.into());
        }
        let empty = events.as_object().is_none_or(|object| {
            object
                .values()
                .all(|list| list.as_array().is_none_or(Vec::is_empty))
        });
        if empty && self.parser.pending_len() > 0 {
            return;
        }
        let raw = String::from_utf8_lossy(&self.debug_raw);
        self.settings.input_log.log(&raw, &events);
        self.debug_raw.clear();
    }

    fn dispatch(&mut self, chunk: &[u8], now: f64) -> io::Result<()> {
        if self.settings.input_log.enabled() {
            self.debug_raw.extend_from_slice(chunk);
            let excess = self.debug_raw.len().saturating_sub(DEBUG_RAW_BYTES);
            self.debug_raw.drain(..excess);
        }
        if self.name_edit.active {
            let batch = self.parser.feed_text(chunk);
            let events: Vec<_> = batch.text_events.iter().map(text_event_json).collect();
            self.log_input(json!({ "textEvents": events }), &batch.kitty_errors);
            self.kitty_errors(&batch.kitty_errors)?;
            self.apply_cell_sizes(&batch.cell_sizes);
            for event in batch.text_events {
                match event {
                    TextEditEvent::Quit => self.quit(),
                    TextEditEvent::Cancel => self.name_edit = NameEditState::default(),
                    TextEditEvent::Confirm => {
                        self.engine.set_player_name(&self.name_edit.draft, now);
                        self.name_edit = NameEditState::default();
                    }
                    TextEditEvent::Clear => self.name_edit.draft.clear(),
                    TextEditEvent::Backspace => {
                        let mut graphemes = split_graphemes(&self.name_edit.draft);
                        graphemes.pop();
                        self.name_edit.draft = graphemes.concat();
                    }
                    TextEditEvent::Insert(text) => {
                        let draft = format!("{}{text}", self.name_edit.draft);
                        self.name_edit.draft = sanitize_player_name(&draft, false);
                    }
                }
                if !self.name_edit.active {
                    break;
                }
            }
        } else if self.picker.active {
            let batch = self.parser.feed_picker(chunk, self.picker.mode);
            let events: Vec<_> = batch.picker_events.iter().map(debug_json).collect();
            let mouse: Vec<_> = batch.mouse_events.iter().map(mouse_json).collect();
            self.log_input(
                json!({"pickerEvents": events, "mouseEvents": mouse}),
                &batch.kitty_errors,
            );
            self.kitty_errors(&batch.kitty_errors)?;
            self.apply_cell_sizes(&batch.cell_sizes);
            for event in &batch.picker_events {
                self.picker_event(event, now);
            }
            self.mouse_events(&batch.mouse_events, now)?;
        } else {
            let batch = self.parser.feed(chunk);
            let actions: Vec<_> = batch.actions.iter().map(|a| a.as_str()).collect();
            let mouse: Vec<_> = batch.mouse_events.iter().map(mouse_json).collect();
            self.log_input(
                json!({"actions": actions, "mouseEvents": mouse}),
                &batch.kitty_errors,
            );
            self.kitty_errors(&batch.kitty_errors)?;
            self.apply_cell_sizes(&batch.cell_sizes);
            for action in batch.actions {
                self.action(action, now)?;
            }
            self.mouse_events(&batch.mouse_events, now)?;
        }
        Ok(())
    }

    fn kitty_errors(&mut self, errors: &[KittyErrorEvent]) -> io::Result<()> {
        if errors.is_empty() || self.engine.config()["renderer"] != "kitty" {
            return Ok(());
        }
        let mut invalidated = false;
        for error in errors {
            if let Some(id) = error.image_id {
                invalidated |= self.kitty.invalidate_image_id(id);
            }
        }
        let no_memory = errors.iter().any(|e| e.message.contains("ENOMEM"));
        if no_memory {
            let free = self.kitty.shrink_budget();
            self.out.write(free.as_bytes())?;
        }
        if invalidated || no_memory || errors.iter().any(|e| e.message.contains("ENOENT")) {
            self.force_place = true;
        }
        Ok(())
    }

    /// Run one command.
    ///
    /// # Errors
    /// Returns an output write error.
    pub fn action(&mut self, action: TuiAction, now: f64) -> io::Result<()> {
        if self.should_quit() {
            return Ok(());
        }
        match action {
            TuiAction::Quit => self.quit(),
            TuiAction::ToggleMouse => {
                if self.settings.mouse_enabled {
                    self.reset_gesture(now);
                }
                self.settings.mouse_enabled = !self.settings.mouse_enabled;
                let (sequence, key) = if self.settings.mouse_enabled {
                    (MOUSE_ON, "tui.mouse.enabled")
                } else {
                    (MOUSE_OFF, "tui.mouse.disabled")
                };
                self.out.write(sequence.as_bytes())?;
                let notice = translate(&language(&self.engine), key, &json!({}));
                self.engine
                    .show_notice(&notice, Some("speech"), now, Some(3000.0));
            }
            TuiAction::OpenPosePicker => {
                self.reset_gesture(now);
                if self.tick(now).is_some_and(|snap| snap.show_help) {
                    self.engine.handle_action("toggle_help", now);
                }
                let items = self.picker_items(now);
                let config = self.engine.config();
                open_pose_picker(
                    &mut self.picker,
                    &items,
                    config["pinned"].as_str(),
                    config["autoMode"] == true,
                );
            }
            TuiAction::EditName => {
                self.reset_gesture(now);
                if self.snapshot.as_ref().is_some_and(|snap| snap.show_help) {
                    self.engine.handle_action("toggle_help", now);
                }
                self.name_edit = NameEditState {
                    active: true,
                    draft: self.engine.config()["playerName"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                };
            }
            other => {
                if other == TuiAction::ToggleHelp {
                    self.reset_gesture(now);
                }
                self.engine.handle_action(other.as_str(), now);
            }
        }
        Ok(())
    }

    fn picker_items(&self, now: f64) -> Vec<PosePickerEntry> {
        let actions = self.engine.character_actions();
        let refs: Vec<_> = actions
            .iter()
            .map(|action| PosePickerActionRef {
                id: action["id"].as_str().unwrap_or_default(),
                icon: action["icon"].as_str(),
                label: action["label"].as_str(),
                one_shot: action["oneShot"] == true,
            })
            .collect();
        let language = language(&self.engine);
        build_pose_picker_items(
            &refs,
            &language,
            &|key| translate(&language, key, &json!({})),
            now,
            &self.settings.local_clock,
        )
    }

    fn picker_event(&mut self, event: &PosePickerEvent, now: f64) {
        if *event == PosePickerEvent::Quit {
            self.quit();
            return;
        }
        let rows = get_picker_list_rows(self.layout().sprite_rows);
        let items = self.picker_items(now);
        let outcome = apply_pose_picker_event(&mut self.picker, event, &items, rows);
        match outcome {
            PosePickerEventOutcome::None => {}
            PosePickerEventOutcome::Close => close_pose_picker(&mut self.picker),
            PosePickerEventOutcome::Confirm(selection) => {
                let id = (selection.kind != PosePickerKind::Auto).then_some(selection.id.as_str());
                let once = selection.mode == crate::pose_picker::OneShotPlayMode::Once;
                self.engine.select_pose(id, once, now);
                close_pose_picker(&mut self.picker);
            }
        }
    }

    fn mouse_events(&mut self, events: &[MouseInputEvent], now: f64) -> io::Result<()> {
        for event in events {
            if !self.settings.mouse_enabled || self.should_quit() {
                continue;
            }
            let layout = self.layout();
            let Some(snap) = self.tick(now) else {
                continue;
            };
            let modal = self.picker.active || snap.show_help || self.name_edit.active;
            let effects = if modal {
                self.reset_gesture(now);
                vec![GestureEffect::Passthrough(*event)]
            } else {
                self.gesture.handle_event(event, &layout)
            };
            for effect in effects {
                let (GestureEffect::Click(event) | GestureEffect::Passthrough(event)) = effect
                else {
                    self.gesture_effect(&effect, now);
                    continue;
                };
                let items = self.picker_items(now);
                let resolved = resolve_mouse_action(
                    &event,
                    &MouseContext {
                        layout: &layout,
                        snap: &snap,
                        scale_clamped: false,
                        picker: Some(&self.picker),
                        picker_items: &items,
                        show_help: snap.show_help,
                        name_edit_active: self.name_edit.active,
                        mouse_enabled: self.settings.mouse_enabled,
                    },
                );
                match resolved {
                    Some(ResolvedMouseAction::Action(action)) => {
                        let target = match action {
                            TuiAction::ScaleUp | TuiAction::ScaleDown => Some("scale"),
                            TuiAction::CycleQuotaPool => Some("quota"),
                            _ => None,
                        };
                        if event.kind == MouseEventKind::Wheel
                            && target.is_some_and(|key| !self.wheel.accept(key, event.button, now))
                        {
                            continue;
                        }
                        self.action(action, now)?;
                    }
                    Some(ResolvedMouseAction::Picker(PosePickerEvent::Escape)) => {
                        close_pose_picker(&mut self.picker);
                    }
                    Some(ResolvedMouseAction::Picker(event)) => self.picker_event(&event, now),
                    Some(ResolvedMouseAction::PickerItemToggle { index, item }) => {
                        let index = i64::try_from(index).unwrap_or(i64::MAX);
                        self.picker_event(
                            &PosePickerEvent::SelectIndex {
                                index,
                                confirm: false,
                            },
                            now,
                        );
                        if item.one_shot {
                            self.picker_event(&PosePickerEvent::ToggleOneShotMode, now);
                        }
                    }
                    None => {}
                }
            }
        }
        Ok(())
    }

    fn reset_gesture(&mut self, now: f64) {
        for effect in self.gesture.reset() {
            self.gesture_effect(&effect, now);
        }
    }

    fn gesture_effect(&mut self, effect: &GestureEffect, now: f64) {
        let range = |span: DragSpan| {
            let number = |v: usize| i64::try_from(v).unwrap_or(i64::MAX);
            normalize_selection(
                number(span.start_col),
                number(span.start_row),
                number(span.end_col),
                number(span.end_row),
            )
        };
        match *effect {
            GestureEffect::GrabStart { col, row } => {
                self.grab = Some((col, row));
                // A malformed hook file only loses the grab pose.
                let _ = self.engine.begin_grab(now);
            }
            GestureEffect::GrabMove { col, row } => {
                self.grab = Some((col, row));
                self.engine.refresh_grab_bubble(now);
            }
            GestureEffect::GrabEnd { .. } => {
                self.grab = None;
                self.engine.end_grab(now);
            }
            GestureEffect::SelectStart(span) | GestureEffect::SelectMove(span) => {
                self.selection = Some(range(span));
            }
            GestureEffect::SelectEnd(span) => {
                self.selection = None;
                let selected = extract_selected_text(&self.plain_rows(), range(span));
                if !selected.is_empty() {
                    self.clipboard.copy(&selected);
                    let count = split_graphemes(&selected).len();
                    let notice = translate(
                        &language(&self.engine),
                        "tui.copy.done",
                        &json!({ "n": count }),
                    );
                    self.engine
                        .show_notice(&notice, Some("speech"), now, Some(2000.0));
                }
            }
            GestureEffect::SelectCancel => self.selection = None,
            GestureEffect::Click(_) | GestureEffect::Passthrough(_) => {}
        }
    }

    fn plain_rows(&self) -> BTreeMap<usize, String> {
        self.chrome
            .iter()
            .map(|(row, line)| (*row, strip_ansi(line)))
            .collect()
    }

    fn chrome_lines(
        &self,
        snap: &Snapshot,
        layout: &TuiLayout,
        standby: bool,
        now: f64,
    ) -> BTreeMap<usize, String> {
        let cols = layout.cols;
        let language = snap.config["language"].as_str().unwrap_or("en");
        let edit = &self.name_edit;
        let mut lines = BTreeMap::new();
        let header = if edit.active && !layout.show_bubble && !layout.show_footer {
            let prompt = format!("> {}▏ (Enter/Esc)", edit.draft);
            format!(
                "\x1b[1m\x1b[38;5;141m{}\x1b[0m",
                truncate_display(&prompt, cols)
            )
        } else {
            format_header(snap, cols, false, self.settings.mouse_enabled)
        };
        lines.insert(1, header);
        if layout.show_bubble {
            let bubble = format_bubble_box(snap, cols, Some(edit), Some(now));
            for (index, line) in bubble.into_iter().enumerate() {
                lines.insert(2 + index, if standby { String::new() } else { line });
            }
        }
        let bottom = layout.sprite_start_row + layout.sprite_rows;
        let metrics = format_metric_lines(snap, cols, layout.metrics_count);
        for (index, line) in metrics.into_iter().enumerate() {
            lines.insert(bottom + index, line);
        }
        if layout.show_footer {
            let footer = format_footer(
                cols,
                language,
                Some(edit),
                layout.show_bubble,
                Some(&self.picker),
            );
            lines.insert(bottom + layout.metrics_count, footer);
        }
        lines
    }

    fn render(&mut self) -> io::Result<()> {
        let now = self.clock.now_ms();
        let Some(snap) = self.tick(now) else {
            return Ok(());
        };
        self.settings.bubble_log.log(&snap);
        let size = self.out.size();
        let layout = compute_layout(size.0, size.1);
        let mut pre = self.apply_size(size, &layout, now);
        let sync_aspect = self.out.cell_aspect();
        let aspect = sanitize_cell_aspect(sync_aspect.or(self.csi_cell_aspect));
        if (aspect - self.last_cell_aspect).abs() > CELL_ASPECT_EPS {
            self.last_cell_aspect = aspect;
            self.force_place = true;
        }
        if sync_aspect.is_none()
            && self.out.supports_cell_size_query()
            && self.queried_cell_size_for != Some(size)
        {
            pre.push_str(CELL_SIZE_QUERY);
            self.queried_cell_size_for = Some(size);
        }
        let kitty = kitty_config(&snap);
        let standby = !snap.character_visible
            && !snap.show_help
            && !self.picker.active
            && !self.name_edit.active;
        let view = self.view(&snap, &layout, standby);
        pre += &self.apply_view(&snap, kitty, view);
        // The bubble border moves with time while the agent works.
        let sweep_active = snap.is_agent_working
            && snap.pose != "error"
            && layout.show_bubble
            && snap.config["showBubble"] == true
            && !standby
            && !self.name_edit.active;
        let chrome_key = ChromeKey {
            layout,
            standby,
            selection: self.selection,
            picker_active: self.picker.active,
            picker_mode: self.picker.mode,
            mouse_enabled: self.settings.mouse_enabled,
            name_edit: self.name_edit.clone(),
        };
        let chrome_same = !sweep_active
            && self.last_chrome_key.as_ref() == Some(&chrome_key)
            && self
                .snapshot
                .as_ref()
                .is_some_and(|prev| chrome_snapshot_unchanged(prev, &snap));
        let graphics_only = kitty && view == View::Sprite && snap.frame_path.is_some();

        // When only the graphics can have changed, the cells are left as they are shown.
        let untouched = chrome_same
            && graphics_only
            && self.pane_cells == PaneCells::Blank
            && !self.cells.is_dirty_all();
        if !untouched {
            self.compose_chrome(&snap, &layout, standby, now, !chrome_same);
        }
        let pane = self.compose_pane(&snap, &layout, view, kitty, aspect, now);
        // An unreadable frame turns the pane into text after all.
        let diff = if untouched && pane.lines.is_empty() {
            String::new()
        } else {
            if untouched {
                self.compose_chrome(&snap, &layout, standby, now, false);
            }
            self.write_pane_lines(&layout, &pane.lines);
            self.cells.flush_diff()
        };
        self.pane_cells = if graphics_only && pane.lines.is_empty() {
            PaneCells::Blank
        } else {
            PaneCells::Drawn
        };
        self.last_chrome_key = Some(chrome_key);

        if !(pre.is_empty() && diff.is_empty() && pane.graphics.is_empty()) {
            self.frame_buf.clear();
            for part in ["\x1b[?2026h", &pre, &diff, &pane.graphics, "\x1b[?2026l"] {
                self.frame_buf.push_str(part);
            }
            self.out.write(self.frame_buf.as_bytes())?;
        }
        // A frame that fails to decode is reported when it is rendered.
        let decoding = pane.halfblock.as_ref().is_some_and(|(cols, rows, pose)| {
            self.halfblock
                .prefetch_one_for_layout(*cols, *rows, Some(pose))
                .unwrap_or(false)
        });
        let preload = self.preload(&snap, view, kitty);
        if !preload.is_empty() {
            self.out.write(preload.as_bytes())?;
        }
        self.preload_busy = decoding
            || !preload.is_empty()
            || (kitty && view == View::Sprite && !self.pinned.is_empty());
        self.snapshot = Some(snap);
        Ok(())
    }

    /// Adopt a new terminal size, returning the graphics sequences it needs.
    fn apply_size(&mut self, size: (i32, i32), layout: &TuiLayout, now: f64) -> String {
        if size == self.size {
            return String::new();
        }
        let first = self.size == (0, 0);
        if self.selection.is_some() || self.grab.is_some() {
            self.reset_gesture(now);
        }
        self.size = size;
        self.cells.resize(layout.cols, layout.rows);
        self.force_place = true;
        if !first {
            self.resize_at = Some(now + RESIZE_SETTLE_MS);
        }
        // Uploaded images stay cached across a resize; only placements go.
        self.kitty.clear_placements()
    }

    /// What the sprite pane shows.
    fn view(&self, snap: &Snapshot, layout: &TuiLayout, standby: bool) -> View {
        if self.picker.active {
            View::Picker
        } else if snap.show_help && layout.sprite_rows > 0 {
            View::Help
        } else if standby {
            View::Standby
        } else if layout.sprite_rows < 2 || layout.cols < 4 {
            View::TooSmall
        } else {
            View::Sprite
        }
    }

    /// Remove placements when the renderer, scale, pane content or skin changes.
    fn apply_view(&mut self, snap: &Snapshot, kitty: bool, view: View) -> String {
        let key = ViewKey {
            kitty,
            scale: snap.config["scale"].as_str().unwrap_or("auto").to_owned(),
            view,
            // Character and skin both replace the sprite's frame set.
            skin: format!(
                "{}/{}",
                snap.character["id"].as_str().unwrap_or_default(),
                snap.active_skin_id
            ),
        };
        if self.view_key.as_ref() == Some(&key) {
            return String::new();
        }
        if self.view_key.as_ref().is_some_and(|k| k.skin != key.skin) {
            self.pinned = self.engine.get_first_frame_paths().into();
        }
        self.force_place = true;
        self.view_key = Some(key);
        self.kitty.clear_placements()
    }

    /// Put the header, bubble, metrics, footer and selection highlight into the cell buffer,
    /// formatting the lines again if `reformat` is set.
    fn compose_chrome(
        &mut self,
        snap: &Snapshot,
        layout: &TuiLayout,
        standby: bool,
        now: f64,
        reformat: bool,
    ) {
        // Selected text must not change under the pointer.
        if reformat && self.selection.is_none() {
            self.chrome = self.chrome_lines(snap, layout, standby, now);
        }
        self.cells.clear_next();
        for (&row, line) in &self.chrome {
            match self.selection {
                Some(range) if (range.start_row..=range.end_row).contains(&row) => {
                    let start = if row == range.start_row {
                        range.start_col
                    } else {
                        1
                    };
                    let end = if row == range.end_row {
                        range.end_col
                    } else {
                        usize::MAX
                    };
                    let marked = highlight_row_line(&strip_ansi(line), start, end);
                    self.cells.write_ansi_line(row - 1, &marked);
                }
                _ => self.cells.write_ansi_line(row - 1, line),
            }
        }
    }

    fn write_pane_lines(&mut self, layout: &TuiLayout, lines: &[String]) {
        for (index, line) in lines.iter().take(layout.sprite_rows).enumerate() {
            self.cells
                .write_ansi_line(layout.sprite_start_row - 1 + index, line);
        }
    }

    /// Draw halfblock cells and collect the graphics sequences and text rows of the sprite pane.
    fn compose_pane(
        &mut self,
        snap: &Snapshot,
        layout: &TuiLayout,
        view: View,
        kitty: bool,
        aspect: f64,
        now: f64,
    ) -> Pane {
        let (cols, rows, top) = (layout.cols, layout.sprite_rows, layout.sprite_start_row);
        let mut pane = Pane::default();
        let language = snap.config["language"].as_str().unwrap_or("en").to_owned();
        let missing = || {
            let mut lines = vec![String::new(); rows];
            if let Some(line) = lines.get_mut(rows / 2) {
                "  (missing frame asset)".clone_into(line);
            }
            lines
        };
        pane.lines = match view {
            View::Picker => {
                let items = self.picker_items(now);
                format_pose_picker_lines(
                    &self.picker,
                    &items,
                    PosePickerFormatOptions {
                        cols,
                        rows,
                        active_pinned_id: snap.config["pinned"].as_str(),
                        auto_mode: snap.config["autoMode"] == true,
                        translate: &|key| translate(&language, key, &json!({})),
                    },
                )
            }
            View::Help => format_help_lines(cols, rows, &language),
            View::Standby => format_standby_lines(cols, rows, snap.antigravity_running, &language),
            View::TooSmall => format_too_small_lines(cols, rows, &language),
            View::Sprite => match &snap.frame_path {
                None => missing(),
                Some(path) if kitty => {
                    let mut pose = PoseLayout::from_value(&snap.pose_layout);
                    pose.cell_aspect = Some(aspect);
                    if let Some((col, row)) = self.grab {
                        pose.anchor = Some(anchor(col, row, 0));
                    }
                    let area = KittyBox {
                        row: cell(top),
                        col: 1,
                        cols: cell(cols),
                        rows: cell(rows),
                    };
                    let options = KittyRenderOptions {
                        force_place: self.force_place,
                        layout: Some(&pose),
                    };
                    match self.kitty.render_frame(path, area, options) {
                        Ok(result) => {
                            pane.graphics = result.sequence;
                            self.force_place = false;
                            Vec::new()
                        }
                        Err(_) => missing(),
                    }
                }
                Some(path) => {
                    let mut pose = PoseLayout::from_value(&snap.pose_layout);
                    pose.cell_aspect = Some(aspect);
                    if let Some((col, row)) = self.grab {
                        pose.anchor = Some(anchor(col.saturating_sub(1), row, top));
                    }
                    let pending = snap
                        .pending_pose
                        .is_some()
                        .then_some(&*snap.pending_frame_paths);
                    self.halfblock
                        .advance_pose(&snap.frame_paths, snap.frame_index, pending);
                    let drawn = self.halfblock.write_frame_to_cells(
                        path,
                        cols,
                        rows,
                        Some(&pose),
                        top - 1,
                        &mut self.cells,
                    );
                    match drawn {
                        Ok(()) => {
                            pane.halfblock = Some((cols, rows, pose));
                            Vec::new()
                        }
                        Err(_) => missing(),
                    }
                }
            },
        };
        pane
    }

    /// Upload at most two pinned first frames, or else one lookahead frame.
    fn preload(&mut self, snap: &Snapshot, view: View, kitty: bool) -> String {
        let mut sequence = String::new();
        let blocked = matches!(view, View::Picker | View::Help | View::Standby);
        if !kitty || blocked || snap.show_help || self.name_edit.active {
            return sequence;
        }
        let mut uploaded = 0;
        while uploaded < 2 {
            let Some(path) = self.pinned.pop_front() else {
                break;
            };
            // An unreadable first frame is skipped.
            if let Ok(upload) = self.kitty.preload_frame(&path, true) {
                uploaded += usize::from(!upload.is_empty());
                sequence += &upload;
            }
        }
        if uploaded == 0 {
            sequence += &preload_pose_lookahead(snap, &mut self.kitty).unwrap_or_default();
        }
        sequence
    }
}

fn cell(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

fn anchor(col: usize, row: usize, origin: usize) -> SpriteAnchor {
    SpriteAnchor {
        col: f64::from(cell(col)),
        row: f64::from(cell(row)) - f64::from(cell(origin)),
    }
}

struct Stdout;

impl TuiOutput for Stdout {
    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        let mut out = io::stdout().lock();
        out.write_all(bytes)?;
        out.flush()
    }

    fn size(&self) -> (i32, i32) {
        crossterm::terminal::size().map_or((40, 24), |(cols, rows)| (cols.into(), rows.into()))
    }

    fn cell_aspect(&self) -> Option<f64> {
        crossterm::terminal::window_size()
            .ok()
            .and_then(|ws| cell_aspect_from_window(ws.columns, ws.rows, ws.width, ws.height))
    }

    fn supports_cell_size_query(&self) -> bool {
        io::stdin().is_terminal() && io::stdout().is_terminal()
    }
}

struct SystemClock;

impl ClockSource for SystemClock {
    fn now_ms(&self) -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
            .floor()
    }
}

struct HostClipboard;

impl ClipboardSink for HostClipboard {
    fn copy(&mut self, text: &str) {
        let _ = copy_to_clipboard(text);
    }
}

fn spawn_stdin_reader(sender: Sender<WakeEvent>) -> io::Result<()> {
    thread::Builder::new()
        .name("stdin-reader".into())
        .spawn(move || {
            let mut input = io::stdin().lock();
            let mut buffer = [0_u8; 4096];
            loop {
                let event = match input.read(&mut buffer) {
                    Ok(0) => WakeEvent::StdinEof,
                    Ok(read) => WakeEvent::Stdin(buffer[..read].to_vec()),
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => WakeEvent::StdinEof,
                };
                let end = event == WakeEvent::StdinEof;
                if sender.send(event).is_err() || end {
                    break;
                }
            }
        })?;
    Ok(())
}

/// Engine configuration overrides from the command line.
fn engine_options(options: &TuiRunOptions) -> Value {
    let entries = [
        ("renderer", &options.renderer),
        ("scale", &options.scale),
        ("language", &options.language),
        ("playerName", &options.player_name),
        ("skin", &options.skin),
        ("apiProvider", &options.api_provider),
        ("apiPeriod", &options.api_period),
        ("characterMode", &options.character),
    ];
    Value::Object(
        entries
            .into_iter()
            .filter_map(|(key, value)| Some((key.to_owned(), value.clone()?.into())))
            .collect(),
    )
}

/// Build the host engine for `options`.
fn host_engine(
    options: &TuiRunOptions,
    quota_waker: Arc<dyn Fn() + Send + Sync>,
) -> anyhow::Result<Engine<Mulberry32>> {
    let (Some(paths), Some(home)) = (Paths::from_env(), std::env::home_dir()) else {
        anyhow::bail!("could not determine the home directory");
    };
    let companion = CompanionPaths::new(
        paths.plugin_dir.clone(),
        paths.runtime_dir.clone(),
        paths.frame_cache_dir.clone(),
    );
    let files = EngineFilePaths {
        hook: companion.hook_state_path.clone(),
        active_conversation: paths.runtime_dir.join("active-conversation.json"),
        telemetry: companion.telemetry_path.clone(),
        quota_snapshot: Some(companion.quota_snapshot_path.clone()),
        hint: companion.hook_hint_path.clone(),
    };
    let environment: BTreeMap<String, String> = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)))
        .collect();
    let zone = jiff::tz::TimeZone::system();
    let sources = EngineSources::host(HostSourceOptions {
        files: files.clone(),
        home,
        data_dir: None,
        environment: environment.clone(),
        quota_executable: None,
        zone: zone.clone(),
        enable_quota_polling: true,
        quota_interval: None,
        fetcher: None,
        clock: Box::new(|| SystemClock.now_ms()),
        quota_waker: Some(quota_waker),
    })?;
    let environment: Map<String, Value> = environment
        .into_iter()
        .map(|(key, value)| (key, value.into()))
        .collect();
    let now = SystemClock.now_ms();
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |d| d.subsec_nanos() ^ std::process::id());
    let input = EngineOptions {
        plugin: paths.plugin_dir,
        cache: paths.frame_cache_dir,
        files,
        custom_quotes: Some(paths.custom_quotes_path),
        config_output: Some(paths.tui_config_path.clone()),
        saved: gc_core::json::read_json(&paths.tui_config_path).unwrap_or_else(|| json!({})),
        options: engine_options(options),
        environment: Value::Object(environment),
        now,
        clock: LocalClock::new(zone),
    };
    let mut engine = Engine::new_with_companion_paths(input, Mulberry32::new(seed), companion)
        .map_err(|error| anyhow::anyhow!("{error}"))?
        .with_sources(sources);
    if options.always_show {
        engine.set_always_show(true);
    }
    Ok(engine)
}

/// Run the TUI until quit, a termination signal or the end of input.
///
/// # Errors
/// Returns an error if the engine or the terminal cannot be set up, or output fails.
#[expect(
    clippy::needless_pass_by_value,
    reason = "the command line hands the settings over"
)]
pub fn run_tui(options: TuiRunOptions) -> anyhow::Result<()> {
    install_panic_restore_hook();
    let (sender, events) = mpsc::channel();
    let waker = |event: WakeEvent| {
        let sender = sender.clone();
        Arc::new(move || {
            // The loop is gone during shutdown.
            let _ = sender.send(event.clone());
        }) as Arc<dyn Fn() + Send + Sync>
    };
    let engine = host_engine(&options, waker(WakeEvent::QuotaUpdated))?;
    let runtime_dir = engine.paths().runtime_dir.clone();
    let mouse_enabled =
        options.mouse != Some(false) && io::stdin().is_terminal() && io::stdout().is_terminal();
    let settings = AppSettings {
        mouse_enabled,
        local_clock: LocalClock::system(),
        input_log: InputDebugLogger::new(
            runtime_dir.join("input-debug.log"),
            input_debug_enabled(),
        ),
        bubble_log: BubbleDebugLogger::new(
            runtime_dir.join("bubble-debug.log"),
            bubble_debug_enabled(),
        ),
    };
    let mut guard = TerminalGuard::new(CrosstermBackend::new(mouse_enabled))?;
    let (_signals, signals) = SignalWatcher::spawn(Some(waker(WakeEvent::SignalReady)))?;
    // A directory that cannot be created leaves the watcher polling.
    let _ = std::fs::create_dir_all(&runtime_dir);
    let mut watcher = RuntimeWatcher::new(&runtime_dir, waker(WakeEvent::FilesChanged));
    spawn_stdin_reader(sender.clone())?;
    let mut app = TuiApp::new(
        engine,
        Stdout,
        Box::new(SystemClock),
        Box::new(HostClipboard),
        settings,
    );
    let result = event_loop(&mut app, &events, &signals, &mut watcher);
    let shutdown = app.shutdown();
    let restore = guard.restore();
    result?;
    shutdown?;
    restore
}

fn event_loop(
    app: &mut TuiApp<Stdout>,
    events: &mpsc::Receiver<WakeEvent>,
    signals: &mpsc::Receiver<SignalEvent>,
    watcher: &mut RuntimeWatcher,
) -> anyhow::Result<()> {
    app.step()?;
    while !app.should_quit() {
        app.set_fallback(watcher.is_fallback());
        let now = SystemClock.now_ms();
        let wait = Duration::from_secs_f64((app.next_deadline(now) - now).max(0.0) / 1000.0);
        match events.recv_timeout(wait) {
            Ok(event) => {
                app.handle(event)?;
                while let Ok(event) = events.try_recv() {
                    app.handle(event)?;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                if watcher.is_fallback() && watcher.poll_fallback_changes() {
                    app.handle(WakeEvent::FilesChanged)?;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
        while let Ok(signal) = signals.try_recv() {
            app.handle(WakeEvent::Signal(signal))?;
        }
        app.step()?;
    }
    Ok(())
}
