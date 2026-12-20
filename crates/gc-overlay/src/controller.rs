//! In-process overlay bridge and its validated commands.
use crate::config::OverlaySession;
use crate::monitor::MonitorInfo;
use gc_core::runtime::validate_overlay_patch;
use gc_engine::upstream::quota_format::{
    normalize_weekly_quota_days, normalize_weekly_quota_segment_mode,
    normalize_weekly_quota_segments,
};
use gc_engine::{
    Rng,
    clock::LocalClock,
    engine::{
        companion::{Engine, EngineOptions},
        controls,
        live_sources::EngineSources,
        paths::CompanionPaths,
    },
    frames::characters::CharacterId,
    l10n,
    snapshot::Snapshot,
};
use serde_json::{Map, Value, json};
use std::{error::Error, path::PathBuf, sync::Arc};

const ACTIONS: &[&str] = &[
    "toggle_renderer",
    "toggle_visibility",
    "pet",
    "poke",
    "feed",
    "pin_next",
    "pin_prev",
    "open_pose_picker",
    "auto",
    "edit_name",
    "cycle_language",
    "cycle_scale",
    "scale_up",
    "scale_down",
    "toggle_mouse",
    "set_scale_auto",
    "set_scale_1x",
    "set_scale_2x",
    "set_scale_3x",
    "set_scale_4x",
    "set_scale_5x",
    "set_scale_6x",
    "toggle_bubbles",
    "cycle_quota_pool",
    "refresh_quota",
    "cycle_toy",
    "play_toy",
    "toggle_help",
    "quit",
];

/// An action accepted by the legacy bridge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Action(&'static str);
impl Action {
    /// Parse an allowed bridge action.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        ACTIONS
            .iter()
            .find(|item| **item == name)
            .copied()
            .map(Self)
    }
    /// Action identifier understood by the engine.
    #[must_use]
    pub const fn as_str(&self) -> &'static str {
        self.0
    }
}

/// Desired overlay visibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    /// Toggle current visibility.
    Toggle,
    /// Show the character.
    Show,
    /// Hide the character.
    Hide,
}
/// A toy selection accepted by the bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toy {
    /// Feather toy.
    Feather,
    /// Yarn toy.
    Yarn,
}
impl Toy {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Feather => "feather",
            Self::Yarn => "yarn",
        }
    }
}

/// A validated overlay bridge command.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Perform an action.
    Action(Action),
    /// Begin a grab.
    GrabStart,
    /// End a grab.
    GrabEnd,
    /// Change visibility.
    SetVisibility(Visibility),
    /// Select a pose or return to auto.
    SelectPose(Option<String>),
    /// Select a skin.
    SetSkin(String),
    /// Change language.
    SetLanguage(String),
    /// Select a quota pool.
    SetQuotaPool(Option<String>),
    /// Cycle quota pools; only -1 and 1 are emitted by the parser.
    CycleQuotaPool(i32),
    /// Select a toy or put it away.
    SetToy(Option<Toy>),
    /// Change edge docking.
    SetEdgeDocked(bool),
    /// Dismiss the bubble.
    PopBubble,
    /// Reset stored window positions.
    ResetPositions,
    /// Change the API estimate provider or period.
    SetApiValue(Value),
    /// Change the character mode: `auto`, `gemini` or `claude`.
    SetCharacter(String),
    /// Persist a settings patch.
    SetConfig(Value),
    /// Change and persist always-show.
    SetAlwaysShow(bool),
    /// Stop the bridge.
    Quit,
    /// Emit the current snapshot.
    Ping,
}
fn optional_string(value: Option<&Value>) -> Result<Option<String>, ()> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        _ => Err(()),
    }
}
impl Command {
    /// Validate JSON exactly as the JavaScript command dispatcher does.
    #[must_use]
    pub fn from_json(value: &Value) -> Option<Self> {
        let obj = value.as_object()?;
        let kind = obj.get("type")?.as_str()?;
        match kind {
            "action" => Some(Self::Action(Action::parse(obj.get("name")?.as_str()?)?)),
            "grab_start" => Some(Self::GrabStart),
            "grab_end" => Some(Self::GrabEnd),
            "set_visibility" => Some(Self::SetVisibility(match obj.get("mode")?.as_str()? {
                "toggle" => Visibility::Toggle,
                "show" => Visibility::Show,
                "hide" => Visibility::Hide,
                _ => return None,
            })),
            "select_pose" => Some(Self::SelectPose(optional_string(obj.get("poseId")).ok()?)),
            "set_skin" => Some(Self::SetSkin(obj.get("skinId")?.as_str()?.to_owned())),
            "set_language" => {
                let lang = obj.get("language")?.as_str()?;
                ["ko", "en", "ja", "zh", "zh-TW"]
                    .contains(&lang)
                    .then(|| Self::SetLanguage(lang.to_owned()))
            }
            "set_quota_pool" => Some(Self::SetQuotaPool(optional_string(obj.get("poolId")).ok()?)),
            "cycle_quota_pool" => Some(Self::CycleQuotaPool(
                if obj.get("delta").and_then(Value::as_f64) == Some(-1.0) {
                    -1
                } else {
                    1
                },
            )),
            "set_toy" => Some(Self::SetToy(match obj.get("kind") {
                None | Some(Value::Null) => None,
                Some(Value::String(s)) if s == "feather" => Some(Toy::Feather),
                Some(Value::String(s)) if s == "yarn" => Some(Toy::Yarn),
                _ => return None,
            })),
            "set_edge_docked" => Some(Self::SetEdgeDocked(obj.get("docked")?.as_bool()?)),
            "pop_bubble" => Some(Self::PopBubble),
            "reset_positions" => Some(Self::ResetPositions),
            "set_character" => {
                let mode = obj.get("mode")?.as_str()?;
                ["auto", "gemini", "claude"]
                    .contains(&mode)
                    .then(|| Self::SetCharacter(mode.to_owned()))
            }
            "set_api_value" => Some(Self::SetApiValue(
                obj.get("patch").cloned().unwrap_or(Value::Null),
            )),
            "set_config" => Some(Self::SetConfig(
                obj.get("patch").cloned().unwrap_or(Value::Null),
            )),
            "set_always_show" => Some(Self::SetAlwaysShow(obj.get("enabled")?.as_bool()?)),
            "quit" => Some(Self::Quit),
            "ping" => Some(Self::Ping),
            _ => None,
        }
    }
}

const LABEL_KEYS: &[&str] = &[
    "ringDisplay.always",
    "ringDisplay.click",
    "ringDisplay.hidden",
    "skin",
    "skinAuto",
    "skinDefault",
    "bubble",
    "ctx",
    "quota",
    "layer",
    "top",
    "overlay",
    "size",
    "pet",
    "poke",
    "feed",
    "auto",
    "next",
    "hide",
    "quit",
    "show",
    "alwaysShow",
    "widgets",
    "character",
    "actions",
    "poses",
    "poseGroup.work",
    "poseGroup.reaction",
    "poseGroup.vibe",
    "toy",
    "toyFeather",
    "toyYarn",
    "toyNone",
    "quotaPool",
    "refreshQuota",
    "ctxReadout",
    "percent",
    "tokens",
    "anchor",
    "anchor.bottom-right",
    "anchor.bottom-left",
    "anchor.top-right",
    "anchor.top-left",
    "resetPositions",
    "language",
    "ctxCardTitle",
    "quotaCardTitle",
    "cacheHit",
    "noData",
    "shadow",
    "shadow.off",
    "shadow.soft",
    "shadow.medium",
    "shadow.strong",
    "frameQuality",
    "frameQuality.standard",
    "frameQuality.hq",
    "frameQuality.extracting",
    "frameQuality.started",
    "frameQuality.completed",
    "frameQuality.failed",
    "monitor",
    "monitorAuto",
    "monitorDisconnected",
];

/// Menu labels that reuse upstream translation keys.
const WEEKLY_LABEL_KEYS: &[(&str, &str)] = &[
    ("weeklyQuota", "Weekly quota segments"),
    ("weeklyQuota.off", "Off"),
    ("weeklyQuota.schedule", "Weekly days"),
    ("weeklyQuota.custom", "Custom segments"),
    ("weekday.1", "Mon"),
    ("weekday.2", "Tue"),
    ("weekday.3", "Wed"),
    ("weekday.4", "Thu"),
    ("weekday.5", "Fri"),
    ("weekday.6", "Sat"),
    ("weekday.0", "Sun"),
    ("weeklyQuota.segments", "Segments"),
];

/// API estimate labels, from upstream translation keys.
const API_LABEL_KEYS: &[(&str, &str)] = &[
    ("apiValue", "API-equivalent value"),
    ("apiSaved", "Saved {amount}"),
    ("apiCacheHits", "Cache hits"),
    ("apiWeekly", "Weekly"),
];

/// Character menu labels, from upstream translation keys.
const CHARACTER_LABEL_KEYS: &[(&str, &str)] = &[
    ("characterSelect", "Character"),
    ("characterAuto", "Automatic"),
    ("hideClaude", "Hide Claude-chan"),
];

/// Progress of the background high-quality frame extraction, as emitted in `hqExtract`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HqExtract {
    /// No extraction is running.
    #[default]
    Idle,
    /// `done` of `total` entries are processed.
    Extracting {
        /// Entries finished, cached ones included.
        done: usize,
        /// All entries.
        total: usize,
    },
}
impl HqExtract {
    /// The snapshot value: `{"status":"idle"}` or `{"status":"extracting","done":…,"total":…}`.
    #[must_use]
    pub fn to_value(self) -> Value {
        match self {
            Self::Idle => json!({"status":"idle"}),
            Self::Extracting { done, total } => {
                json!({"status":"extracting","done":done,"total":total})
            }
        }
    }
}

/// An emitted snapshot and whether it differs from the previous emission.
#[derive(Debug, Clone)]
pub struct Emission {
    /// Snapshot in the bridge's JSON shape.
    pub value: Value,
    /// True when its serialized contents differ from the previous snapshot.
    pub changed: bool,
}

/// What a tick changed in the emitted snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TickChange {
    /// Nothing.
    Unchanged,
    /// Only the animation frame path.
    FrameOnly,
    /// Something else, possibly including the frame path.
    Full,
}

/// Whether two engine snapshots agree on every emitted field except the frame path.
fn same_but_frame(a: &Snapshot, b: &Snapshot) -> bool {
    a.active_skin_id == b.active_skin_id
        && a.pose == b.pose
        && a.pose_label == b.pose_label
        && a.pose_layout == b.pose_layout
        && a.is_agent_working == b.is_agent_working
        && a.antigravity_running == b.antigravity_running
        && a.visibility_override == b.visibility_override
        && a.character_visible == b.character_visible
        && a.background_tasks_active == b.background_tasks_active
        && a.active_work_category == b.active_work_category
        && a.bubble == b.bubble
        && a.context == b.context
        && a.quota == b.quota
        && a.api_value == b.api_value
        && a.toy == b.toy
        && a.model_name == b.model_name
        && a.tool == b.tool
        && a.config == b.config
        && a.character == b.character
        && a.available_skins == b.available_skins
}

/// The engine settings the overlay shows, with effective weekly quota values.
fn emitted_config(config: &Value) -> Map<String, Value> {
    let mut config_subset = Map::new();
    for key in [
        "language",
        "playerName",
        "petCount",
        "autoMode",
        "pinned",
        "showBubble",
        "skin",
    ] {
        if let Some(value) = config.get(key) {
            config_subset.insert(key.into(), value.clone());
        }
    }
    config_subset.insert(
        "weeklyQuotaSegmentMode".into(),
        json!(normalize_weekly_quota_segment_mode(config)),
    );
    config_subset.insert(
        "weeklyQuotaDays".into(),
        json!(normalize_weekly_quota_days(&config["weeklyQuotaDays"])),
    );
    config_subset.insert(
        "weeklyQuotaSegments".into(),
        json!(normalize_weekly_quota_segments(
            &config["weeklyQuotaSegments"]
        )),
    );
    config_subset
}

/// Owns an engine and an overlay settings session without scheduling timers.
pub struct Controller<R: Rng> {
    engine: Engine<R>,
    session: OverlaySession,
    clock: LocalClock,
    logo: PathBuf,
    grabbing: bool,
    stopped: bool,
    metadata: Option<(String, CharacterId)>,
    labels: Value,
    actions: Value,
    /// Language, raw skins and their localized form.
    skins: Option<(String, Vec<Value>, Value)>,
    pending_frames: Arc<[PathBuf]>,
    snapshot: Option<Value>,
    /// Engine snapshot behind `snapshot`, for cheap comparison.
    previous: Option<Snapshot>,
    /// Effective overlay settings; `None` after they may have changed.
    overlay_config: Option<Value>,
    /// Background high-quality extraction, emitted as `hqExtract`.
    hq_extract: HqExtract,
    /// Connected Wayland outputs, emitted as `monitors`.
    monitors: Vec<MonitorInfo>,
}
impl<R: Rng> Controller<R> {
    /// Build an engine with explicit paths, options, random stream and optional sources.
    ///
    /// Passing no sources disables host presence and quota polling, making tests hermetic.
    /// Language and player-name overrides come from `overrides`; skin may be supplied in
    /// `input.options`. No timers are started by this controller.
    ///
    /// # Errors
    /// Returns an error if the engine's action catalog cannot be loaded.
    pub fn new(
        mut input: EngineOptions,
        rng: R,
        paths: CompanionPaths,
        overrides: &Value,
        sources: Option<EngineSources>,
    ) -> Result<Self, Box<dyn Error>> {
        let session = OverlaySession::load(&paths.overlay_config_path, overrides);
        let clock = input.clock.clone();
        let mut options = input.options.as_object().cloned().unwrap_or_default();
        options.insert("edgePeekMode".into(), json!("docked-only"));
        options.insert(
            "alwaysShow".into(),
            session
                .effective()
                .get("alwaysShow")
                .cloned()
                .unwrap_or(json!(false)),
        );
        for key in [
            "language",
            "playerName",
            "apiProvider",
            "apiPeriod",
            "characterMode",
        ] {
            if let Some(value) = overrides.get(key).filter(|v| !v.is_null()) {
                options.insert(key.into(), value.clone());
            }
        }
        input.options = Value::Object(options);
        let logo = paths.plugin_dir.join("assets/logo.png");
        let mut engine = Engine::new_with_companion_paths(input, rng, paths)?;
        if let Some(sources) = sources {
            engine = engine.with_sources(sources);
        }
        Ok(Self {
            engine,
            session,
            clock,
            logo,
            grabbing: false,
            stopped: false,
            metadata: None,
            labels: json!({}),
            actions: json!([]),
            skins: None,
            pending_frames: Arc::from([]),
            snapshot: None,
            previous: None,
            overlay_config: None,
            hq_extract: HqExtract::Idle,
            monitors: Vec::new(),
        })
    }
    /// Skins with their display labels, relabelled only when something changed.
    fn localized_skins(&mut self, language: &str) -> Result<Value, Box<dyn Error>> {
        let raw = self.engine.available_skins();
        let skins = match &self.skins {
            Some((old_language, old_raw, localized))
                if old_language == language && *old_raw == raw =>
            {
                localized.clone()
            }
            _ => {
                let mut localized = raw.clone();
                for skin in &mut localized {
                    let label = l10n::skin_label(language, skin)?;
                    if let Some(obj) = skin.as_object_mut() {
                        obj.insert("label".into(), json!(label));
                    }
                }
                let localized = Value::Array(localized);
                self.skins = Some((language.to_owned(), raw, localized.clone()));
                localized
            }
        };
        Ok(skins)
    }
    /// Rebuild the labels and actions when the language changed.
    fn refresh_labels(&mut self, language: &str, now: f64) -> Result<(), Box<dyn Error>> {
        let metadata = (language.to_owned(), self.engine.character());
        if self.metadata.as_ref() == Some(&metadata) {
            return Ok(());
        }
        let mut labels = Map::new();
        for key in LABEL_KEYS {
            labels.insert(
                (*key).to_owned(),
                json!(l10n::t(language, &format!("overlay.{key}"), &Value::Null)?),
            );
        }
        for (label, key) in WEEKLY_LABEL_KEYS
            .iter()
            .chain(API_LABEL_KEYS)
            .chain(CHARACTER_LABEL_KEYS)
        {
            labels.insert(
                (*label).to_owned(),
                json!(l10n::t(language, key, &Value::Null)?),
            );
        }
        let actions = self.engine.character_actions().into_iter().map(|action| {
            let id = action.get("id").and_then(Value::as_str).unwrap_or("");
            let label = action.get("label").and_then(Value::as_str);
            json!({"id":id,"label":l10n::action_label(language,id,label,now,&self.clock),"group":action.get("group").and_then(Value::as_str).unwrap_or("vibe"),"oneShot":action.get("oneShot")==Some(&Value::Bool(true))})
        }).collect::<Vec<_>>();
        self.labels = Value::Object(labels);
        self.actions = json!(actions);
        self.metadata = Some(metadata);
        Ok(())
    }
    /// Frames the engine expects to show next, from the last tick. Not part of
    /// the emitted snapshot.
    #[must_use]
    pub fn pending_frame_paths(&self) -> &[PathBuf] {
        &self.pending_frames
    }
    /// Access the engine for scheduling and persistence integration.
    pub fn engine_mut(&mut self) -> &mut Engine<R> {
        &mut self.engine
    }
    /// Last emitted snapshot, if one has been generated.
    #[must_use]
    pub fn snapshot(&self) -> Option<&Value> {
        self.snapshot.as_ref()
    }
    /// Effective overlay configuration, including session overrides.
    #[must_use]
    pub fn overlay_config(&self) -> Map<String, Value> {
        self.session.effective()
    }
    /// Tick the engine, refreshing a held grab and returning an emission.
    ///
    /// # Errors
    /// Returns an error if engine processing or localization fails.
    pub fn tick(&mut self, now: f64) -> Result<Option<Emission>, Box<dyn Error>> {
        let Some(change) = self.tick_in_place(now)? else {
            return Ok(None);
        };
        Ok(self.snapshot.clone().map(|value| Emission {
            value,
            changed: change != TickChange::Unchanged,
        }))
    }
    /// [`Self::tick`] without returning a copy: the result is read from
    /// [`Self::snapshot`]. An animation frame alone only patches `framePath`.
    ///
    /// # Errors
    /// Returns an error if engine processing or localization fails.
    pub fn tick_in_place(&mut self, now: f64) -> Result<Option<TickChange>, Box<dyn Error>> {
        if self.stopped {
            return Ok(None);
        }
        if self.grabbing {
            self.engine.refresh_grab_bubble(now);
        }
        let tick = self.engine.tick_sources(now)?;
        self.pending_frames = Arc::clone(&tick.snapshot.pending_frame_paths);
        if self.overlay_config.is_some()
            && let Some(previous) = &self.previous
            && let Some(value) = &mut self.snapshot
            && same_but_frame(previous, &tick.snapshot)
        {
            let change = if previous.frame_path == tick.snapshot.frame_path {
                TickChange::Unchanged
            } else {
                value["framePath"] = serde_json::to_value(&tick.snapshot.frame_path)?;
                TickChange::FrameOnly
            };
            self.previous = Some(tick.snapshot);
            return Ok(Some(change));
        }
        let source = serde_json::to_value(&tick.snapshot)?;
        let config = &source["config"];
        let language = config
            .get("language")
            .and_then(Value::as_str)
            .unwrap_or("ko");
        self.refresh_labels(language, now)?;
        let skins = self.localized_skins(language)?;
        let mut out = Map::new();
        out.insert("type".into(), json!("snapshot"));
        for key in [
            "activeSkinId",
            "framePath",
            "pose",
            "poseLabel",
            "poseLayout",
            "isAgentWorking",
            "antigravityRunning",
            "visibilityOverride",
            "characterVisible",
            "backgroundTasksActive",
            "activeWorkCategory",
            "bubble",
            "context",
            "quota",
            "apiValue",
            "toy",
            "modelName",
            "tool",
        ] {
            out.insert(key.into(), source.get(key).cloned().unwrap_or(Value::Null));
        }
        out.insert("availableSkins".into(), skins);
        out.insert(
            "character".into(),
            source.get("character").cloned().unwrap_or(Value::Null),
        );
        let mut config_subset = emitted_config(config);
        if self.engine.character() == CharacterId::Claude {
            // The skin menu shows the displayed character's selection.
            config_subset.insert(
                "skin".into(),
                json!(controls::skin_selection(config, CharacterId::Claude)),
            );
        }
        out.insert("config".into(), Value::Object(config_subset));
        let overlay_config = self
            .overlay_config
            .get_or_insert_with(|| Value::Object(self.session.effective()));
        out.insert("overlayConfig".into(), overlay_config.clone());
        out.insert("labels".into(), self.labels.clone());
        out.insert("actions".into(), self.actions.clone());
        out.insert("logoPath".into(), json!(self.logo));
        out.insert("hqExtract".into(), self.hq_extract.to_value());
        out.insert(
            "monitors".into(),
            serde_json::to_value(&self.monitors).unwrap_or_else(|_| json!([])),
        );
        let value = Value::Object(out);
        // Comparing values avoids serializing the whole snapshot on every tick.
        let change = if self.snapshot.as_ref() == Some(&value) {
            TickChange::Unchanged
        } else {
            TickChange::Full
        };
        self.snapshot = Some(value);
        self.previous = Some(tick.snapshot);
        Ok(Some(change))
    }
    /// Execute a command and emit its updated snapshot; quit returns no emission.
    ///
    /// # Errors
    /// Returns an error from engine processing or a settings write.
    pub fn handle(
        &mut self,
        command: Command,
        now: f64,
    ) -> Result<Option<Emission>, Box<dyn Error>> {
        if self.stopped {
            return Ok(None);
        }
        match command {
            Command::Action(action) => {
                self.engine.handle_action(action.as_str(), now);
            }
            Command::GrabStart => {
                self.engine.begin_grab(now)?;
                self.grabbing = true;
            }
            Command::GrabEnd => {
                self.grabbing = false;
                self.engine.end_grab(now);
            }
            Command::SetVisibility(mode) => {
                let visible = self.engine.tick_sources(now)?.snapshot.character_visible;
                if mode == Visibility::Toggle
                    || (mode == Visibility::Show && !visible)
                    || (mode == Visibility::Hide && visible)
                {
                    self.engine.handle_action("toggle_visibility", now);
                }
            }
            Command::SelectPose(id) => {
                self.engine.select_pose(id.as_deref(), false, now);
            }
            Command::SetSkin(id) => {
                self.engine.set_skin(&id, now);
            }
            Command::SetLanguage(language) => {
                self.engine.set_language(&language, now);
            }
            Command::SetQuotaPool(id) => {
                self.engine.set_quota_selection(id.as_deref(), now)?;
            }
            Command::CycleQuotaPool(delta) => {
                self.engine
                    .cycle_quota_pool(if delta == -1 { -1 } else { 1 }, now)?;
            }
            Command::SetToy(toy) => {
                self.engine.set_toy(toy.map(Toy::as_str), now);
            }
            Command::SetEdgeDocked(docked) => {
                self.engine.set_edge_docked(docked, now);
            }
            Command::PopBubble => {
                self.engine.pop_bubble(now);
            }
            Command::ResetPositions => {
                self.overlay_config = None;
                self.session.reset_positions()?;
            }
            Command::SetConfig(patch) => self.set_config(&patch)?,
            // Engine settings only; the quota pool and the character stay as they are.
            Command::SetApiValue(patch) => self.engine.set_api_value(&patch),
            Command::SetCharacter(mode) => {
                self.engine.set_character_mode(&mode, now);
            }
            Command::SetAlwaysShow(enabled) => {
                self.overlay_config = None;
                self.session.set_always_show(enabled)?;
                self.engine.set_always_show(enabled);
            }
            Command::Quit => {
                self.shutdown();
                return Ok(None);
            }
            Command::Ping => {}
        }
        self.tick(now)
    }
    fn set_config(&mut self, patch: &Value) -> Result<(), Box<dyn Error>> {
        self.overlay_config = None;
        let validated = validate_overlay_patch(patch, &self.session.effective());
        self.session.set_config(patch)?;
        // Weekly quota settings belong to the engine configuration, which the TUI shares.
        self.engine.set_weekly_quota(patch);
        if let Some(enabled) = validated.get("alwaysShow").and_then(Value::as_bool) {
            self.engine.set_always_show(enabled);
        }
        Ok(())
    }
    /// Effective `frameQuality` (`"standard"` or `"hq"`) and whether it is a session
    /// override, e.g. from `--quality`, rather than the saved setting.
    #[must_use]
    pub fn frame_quality(&self) -> (String, bool) {
        let quality = self
            .session
            .effective()
            .get("frameQuality")
            .and_then(Value::as_str)
            .filter(|quality| *quality == "hq")
            .unwrap_or("standard")
            .to_owned();
        (quality, self.session.is_overridden("frameQuality"))
    }
    /// Use the frames below `dir`; the next tick rebuilds the whole snapshot.
    /// Returns `false` when `dir` is already in use.
    pub fn set_frame_cache_dir(&mut self, dir: PathBuf) -> bool {
        let changed = self.engine.set_frame_cache_dir(dir);
        if changed {
            self.previous = None;
        }
        changed
    }
    /// Set the extraction progress shown by the menus; the next tick emits it.
    pub fn set_hq_extract(&mut self, state: HqExtract) {
        if self.hq_extract != state {
            self.hq_extract = state;
            // The engine snapshot cannot tell, so force a full rebuild.
            self.previous = None;
        }
    }
    /// Replaces the list of connected Wayland outputs exposed in snapshots.
    /// Returns `true` when the list changed and the next snapshot will be rebuilt.
    pub fn set_monitors(&mut self, monitors: Vec<MonitorInfo>) -> bool {
        if self.monitors == monitors {
            return false;
        }
        self.monitors = monitors;
        // The engine snapshot cannot tell, so force a full rebuild.
        self.previous = None;
        true
    }
    /// Connected outputs last given to [`Self::set_monitors`].
    #[must_use]
    pub fn monitors(&self) -> &[MonitorInfo] {
        &self.monitors
    }
    /// Current extraction progress.
    #[must_use]
    pub fn hq_extract(&self) -> HqExtract {
        self.hq_extract
    }
    /// Show the localized `overlay.<key>` message in a status bubble.
    ///
    /// # Errors
    /// Returns an error if a placeholder value cannot be converted to text.
    pub fn show_status(
        &mut self,
        key: &str,
        values: &Value,
        now: f64,
        duration_ms: f64,
    ) -> Result<(), Box<dyn Error>> {
        let language = self
            .metadata
            .as_ref()
            .map_or("ko", |(language, _)| language);
        let text = l10n::t(language, &format!("overlay.{key}"), values)?;
        self.engine.show_status_bubble(text, now, duration_ms);
        Ok(())
    }
    /// Fall back to standard frames after a failed extraction. A `--quality hq`
    /// session override is only overridden again, leaving the file untouched; a
    /// saved `"hq"` is saved as `"standard"` so that the next launch does not retry.
    ///
    /// # Errors
    /// Returns an I/O error if saving the configuration fails.
    pub fn revert_frame_quality(&mut self) -> Result<(), Box<dyn Error>> {
        self.overlay_config = None;
        let patch = json!({"frameQuality":"standard"});
        if self.session.is_overridden("frameQuality") {
            self.session.set_override(&patch);
        } else {
            self.session.set_config(&patch)?;
        }
        Ok(())
    }
    /// Flush pending configuration and dispose sources; repeated calls have no effect.
    pub fn shutdown(&mut self) {
        if !self.stopped {
            self.stopped = true;
            self.grabbing = false;
            self.engine.flush_persist();
            self.engine.dispose();
        }
    }
}
