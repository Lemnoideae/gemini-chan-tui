//! Provisional immediate and ordinary loop-end engine. This is not the full F2 lifecycle.
use super::{
    config::{InitialConfig, initial_config},
    context::ContextResolver,
    controls::{self, Persist, ScaleAction},
    docked_idle::{DockedIdleConfig, DockedIdleCycle, FinishKey, quiet_period},
    fast_scheduler::{FastSchedulerConfig, Work},
    files::{self, EngineFilePaths, EngineFiles, FingerprintCache},
    paths::CompanionPaths,
    persist::ConfigPersistence,
    pure::TokenReward,
    quota::{QuotaOptions, resolve_quota},
    selection::should_follow_task,
    work_pipeline::{WorkObservation, WorkPipeline},
};
use crate::{
    Rng,
    clock::LocalClock,
    l10n::{
        self,
        pet_pokes::{LocalizedPetPokes, LocalizedPokeContext},
        player_name::{format_player_dialogue, sanitize_player_name},
    },
    snapshot::Snapshot,
    sources::{
        BackgroundTaskSource, GreetingClaim, PresenceSource,
        api_value::{ApiValueReader, BrainRoots, matches_pool_family, pool_cycle_window},
        context::{model::model_slug, reader::NoDatabase, source::HostContextSource},
        greeting::FileGreetingClaim,
        quota_poller::CurrentQuota,
        runtime::{ConversationSelection, read_active_conversation},
    },
    upstream::{
        bubbles::{BubbleContext, BubbleOptions, DailyGreeting, EventBubbles, GreetingContext},
        character::resolve_character,
        idle::{ClipCandidate, ClipPlayback, HookClip, HookOneShots, SleepEdges},
        idle_cycle::{IdleAction, IdleContext, IdleCycle},
        interactions::{TOY_COOLDOWN_MS, ToyPlay},
        pet_pokes::{PokeReaction, is_petting, is_working},
        pose_scheduler::{MIN_POSE_DWELL_MS, WorkRotation},
        quota::{ENTRIES, LOW_QUOTA_THRESHOLD},
        quota_format::{quota_meter_copy, weekly_quota_meter},
        quotes::{self, QuotePicker},
        routine,
    },
};
use character::base_for;
use gc_frames::{
    actions::{ActionDef, GEMINI_WORK_VARIANTS, load_actions, variant_action},
    characters::CharacterId,
    manifest::read_manifest,
    resolve::{FrameSource, ResolvedFrames, resolve_action_frames},
    skins::{SkinPack, discover_skin_packs},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Explicit inputs to the provisional engine.
pub struct EngineOptions {
    /// Plugin directory holding the action catalog.
    pub plugin: PathBuf,
    /// Extracted frame cache.
    pub cache: PathBuf,
    /// Runtime files; supply synthetic paths in deterministic tests.
    pub files: EngineFilePaths,
    /// Optional injected custom-quote file; no home-directory discovery is performed.
    pub custom_quotes: Option<PathBuf>,
    /// Explicit path for immediate configuration writes. `None` disables writes and their RNG draw.
    pub config_output: Option<PathBuf>,
    /// Persisted configuration.
    pub saved: Value,
    /// Temporary configuration overrides.
    pub options: Value,
    /// Renderer environment for configuration.
    pub environment: Value,
    /// Initial wall time in milliseconds.
    pub now: f64,
    /// Time-zone conversion owned by the engine.
    pub clock: LocalClock,
}
/// Runtime-only presentation state, independent of persisted configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Presentation {
    /// Last injected presence observation; initially false.
    pub antigravity_running: bool,
    /// Visibility mode: `auto`, `shown`, or `hidden`.
    pub visibility_override: &'static str,
    /// Effective visibility.
    pub character_visible: bool,
    /// Whether the help panel is open.
    pub show_help: bool,
}

/// Output subset implemented by this provisional engine.
#[derive(Debug)]
pub struct Tick {
    /// Complete snapshot captured at the end of this tick.
    pub snapshot: Snapshot,
    /// Tick timestamp.
    pub at: f64,
    /// Displayed pose.
    pub pose: String,
    /// Work state.
    pub working: bool,
    /// Work category.
    pub active_work_category: Option<Value>,
    /// Current frame path.
    pub frame: Option<PathBuf>,
    /// Current frame index.
    pub frame_index: usize,
    /// Frame count.
    pub frame_count: usize,
    /// Displayed bubble, when enabled.
    pub bubble: Option<Value>,
    /// Pending pose, if a transition is awaiting a loop boundary.
    pub pending_pose: Option<String>,
    /// Shared frames for the pending pose.
    pub pending_frame_paths: Arc<[PathBuf]>,
    /// Selected toy and current playback/cooldown status.
    pub toy: Value,
    /// Quota presentation resolved for this tick.
    pub quota: Value,
    /// Resolved context window information.
    pub context: Option<Value>,
    /// Resolved model display name.
    pub model_name: String,
}

/// Injected quota poller seam. Implementations must not block the engine thread.
pub trait QuotaSource {
    /// Return poller data for the supplied wall-clock time, already freshness-filtered
    /// like `QuotaPollState::current`; the engine does not filter it again.
    fn current(&mut self, now: f64) -> CurrentQuota;
    /// Request an asynchronous refresh.
    fn refresh(&mut self);
    /// Drain completed fetch notifications on the engine thread.
    fn take_updates(&mut self) -> usize {
        0
    }
    /// Stop background work without waiting for an in-flight request.
    fn dispose(&mut self) {}
}
struct NoQuotaSource;
impl QuotaSource for NoQuotaSource {
    fn current(&mut self, _now: f64) -> CurrentQuota {
        CurrentQuota {
            quota: None,
            quota_updated_at: None,
            stale: false,
        }
    }
    fn refresh(&mut self) {}
}
#[derive(Debug)]
struct LatchedHook {
    key: String,
    pose: String,
    started: bool,
    expires_at: f64,
}

#[derive(Debug)]
struct SleepEdgeLatch {
    pose: String,
    token: String,
    started: bool,
}

#[derive(Debug)]
struct ToyBurst {
    action: &'static str,
    token: String,
    until: f64,
}

#[derive(Debug)]
struct ManualOneShot {
    id: String,
    token: String,
    until: f64,
    once_clip: bool,
}

#[derive(Debug, Default)]
struct ManualControl {
    shot: Option<ManualOneShot>,
    hold: Option<String>,
    sequence: u64,
    force_transition: bool,
}

#[derive(Debug, Default)]
struct RewardState {
    token_reward: TokenReward,
    pending_token_reward: Option<(bool, f64)>,
    immediate_token_pending: bool,
    immediate_token_until: f64,
    previous_pool_percents: HashMap<String, f64>,
    reset_until: f64,
    pending_quota_reset: Option<(bool, f64)>,
}

#[derive(Debug)]
struct PresentationState {
    presence: bool,
    visibility_override: &'static str,
    show_help: bool,
}
impl PresentationState {
    fn new(options: &Value) -> Self {
        Self {
            presence: false,
            visibility_override: if options.get("alwaysShow").is_some_and(gc_core::js::truthy) {
                "shown"
            } else {
                "auto"
            },
            show_help: false,
        }
    }
}

#[derive(PartialEq, Eq)]
enum Lifecycle {
    Running,
    Disposed,
}

/// Companion engine and its owned runtime sources.
pub struct Engine<R: Rng> {
    /// Resolved configuration.
    pub config: InitialConfig,
    actions: Vec<ActionDef>,
    action_views: Vec<Value>,
    action_ids: Vec<String>,
    plugin: PathBuf,
    cache: PathBuf,
    paths: CompanionPaths,
    skin_packs: Vec<SkinPack>,
    active_skin: String,
    work: WorkPipeline,
    idle: EngineIdle,
    docking: Docking,
    hook_one_shots: HookOneShots,
    sleep_edges: SleepEdges,
    pending_sleep_edge: Option<SleepEdgeLatch>,
    sleep_edge_sequence: u64,
    immediate_startle_until: f64,
    pending_startle: Option<(bool, f64)>,
    clips: ClipPlayback<String>,
    clock: LocalClock,
    /// Shared engine random source.
    pub rng: R,
    pose: String,
    frames: ResolvedFrames,
    frame_paths: Arc<[PathBuf]>,
    index: usize,
    advanced_at: f64,
    pose_started_at: f64,
    has_ticked: bool,
    last_tick_at: f64,
    current_source: &'static str,
    current_token: Option<String>,
    latched_error: Option<LatchedHook>,
    latched_hook: Option<LatchedHook>,
    consumed_errors: HashMap<String, f64>,
    consumed_hooks: HashMap<String, f64>,
    background_active: bool,
    manual: ManualControl,
    pet_pokes: LocalizedPetPokes,
    manual_poke: Option<PokeReaction>,
    toy: ToyPlay,
    toy_burst: Option<ToyBurst>,
    toy_cooldown_until: f64,
    persistence: Option<ConfigPersistence>,
    presentation_state: PresentationState,
    pending_pose: Option<String>,
    pending_frames: Arc<[PathBuf]>,
    // Frozen raw plugin assets; custom reload invalidates only derived books and pickers.
    builtin_quote_bytes: [Option<Box<[u8]>>; 4],
    quote_books: HashMap<String, Value>,
    custom_quotes_path: Option<PathBuf>,
    custom_quotes_fp: FingerprintCache,
    custom_quotes: Value,
    pickers: HashMap<String, QuotePicker>,
    time_quotes: HashMap<String, String>,
    pose_bubble: Option<Value>,
    pose_bubble_work_done: bool,
    pose_bubble_sleep_variant: Option<&'static str>,
    pose_refresh_at: f64,
    popped_pose: Option<(String, f64)>,
    grab_kind: &'static str,
    grab_last_bubble_at: f64,
    event_bubble: Option<(Value, f64)>,
    manual_bubble: Option<(Value, f64)>,
    bubbles: EventBubbles,
    greeting: DailyGreeting,
    greeting_claim: Box<dyn GreetingClaim>,
    presence_source: Option<Box<dyn PresenceSource>>,
    background_source: Option<Box<dyn BackgroundTaskSource>>,
    quota_update: Option<Box<dyn FnMut()>>,
    lifecycle: Lifecycle,
    quota_source: Box<dyn QuotaSource>,
    quota_info: Value,
    context_source: Box<dyn ContextResolver>,
    rewards: RewardState,
    api: ApiState,
    cast: character::CharacterState,
}

/// The API estimate's reader, session settings and last result.
struct ApiState {
    reader: ApiValueReader,
    /// Session-only settings, which take precedence over the saved ones.
    session: Value,
    value: Value,
}
impl ApiState {
    fn new(paths: &EngineFilePaths, options: &Value) -> Self {
        // Like the default context source, constrained to the supplied runtime paths.
        let root = paths.hook.parent().unwrap_or(Path::new(""));
        Self {
            reader: ApiValueReader::new(BrainRoots::Fixed(vec![root.join("brain")])),
            session: json!({"apiProvider":controls::api_provider(options),
                "apiPeriod":controls::api_period(options)}),
            value: Value::Null,
        }
    }
}
/// Poll interval shared with the companion's scoped context source.
pub const CONTEXT_POLL_MS: f64 = 1200.0;

/// Public action objects in the catalog's own key order, as JS returns them. `ActionDef`
/// does not keep that order, so the typed values are laid over the parsed source objects.
fn action_views(plugin: &Path, actions: &[ActionDef]) -> Vec<Value> {
    let raw = gc_core::json::read_json(&plugin.join("sidecars/gemini_chan/actions.json"));
    actions
        .iter()
        .enumerate()
        .map(|(index, action)| {
            let mut object = raw
                .as_ref()
                .and_then(|list| list[index].as_object().cloned())
                .unwrap_or_default();
            object.insert("id".into(), json!(action.id));
            if let Some(frames) = &action.frames {
                object.insert("frames".into(), json!(frames));
            }
            if let Some(ms) = action.frame_ms {
                object.insert("frameMs".into(), json!(ms));
            }
            if let Some(rate) = action.playback_rate {
                object.insert("playbackRate".into(), json!(rate));
            }
            Value::Object(object)
        })
        .collect()
}
fn load_skin_packs(plugin: &Path, user: Option<&Path>) -> Vec<SkinPack> {
    let bundled = plugin.join("assets/skins");
    if let Some(user) = user {
        discover_skin_packs(&[&bundled, user])
    } else {
        discover_skin_packs(&[&bundled])
    }
}
fn companion_paths(input: &EngineOptions, user_dir: Option<&Path>) -> CompanionPaths {
    let runtime = input
        .files
        .hook
        .parent()
        .unwrap_or(Path::new(""))
        .to_path_buf();
    let mut paths = CompanionPaths::new(input.plugin.clone(), runtime, input.cache.clone());
    paths.hook_state_path.clone_from(&input.files.hook);
    paths.hook_hint_path.clone_from(&input.files.hint);
    paths.telemetry_path.clone_from(&input.files.telemetry);
    if let Some(quota) = &input.files.quota_snapshot {
        paths.quota_snapshot_path.clone_from(quota);
    }
    if let Some(config) = &input.config_output {
        paths.tui_config_path.clone_from(config);
    }
    if let Some(quotes) = &input.custom_quotes {
        paths.custom_quotes_path.clone_from(quotes);
    }
    if let Some(user) = user_dir {
        paths.skin_packs_dir = user.to_path_buf();
    }
    paths
}
fn default_context_source(paths: &EngineFilePaths) -> HostContextSource<NoDatabase> {
    // The default is constrained to explicitly supplied runtime paths; hosts may inject their own source.
    let root = paths.hook.parent().unwrap_or(Path::new("")).to_path_buf();
    HostContextSource::production(
        paths.active_conversation.clone(),
        Some(root.join("brain")),
        Some(root.clone()),
        root,
        CONTEXT_POLL_MS,
    )
}
fn runtime_file(paths: &EngineFilePaths, name: &str) -> PathBuf {
    paths.hook.parent().unwrap_or(Path::new("")).join(name)
}
fn work_pipeline(paths: EngineFilePaths, now: f64) -> WorkPipeline {
    let config = FastSchedulerConfig {
        min_pose_dwell_ms: MIN_POSE_DWELL_MS,
        ..FastSchedulerConfig::default()
    };
    WorkPipeline::new(paths, now, config)
}
fn default_greeting(paths: &EngineFilePaths) -> FileGreetingClaim {
    FileGreetingClaim::new(runtime_file(paths, "routine-greetings.json"), "desktop")
}
fn quota_file_defaults(mut paths: EngineFilePaths) -> EngineFilePaths {
    if paths.quota_snapshot.is_none() {
        paths.quota_snapshot = Some(runtime_file(&paths, "quota-snapshot.json"));
    }
    paths
}
fn ambient_actions(actions: &[ActionDef]) -> Vec<IdleAction> {
    actions
        .iter()
        .filter(|a| {
            a.extra.get("idleAmbient") == Some(&Value::Bool(true))
                && a.extra.get("group").and_then(Value::as_str) != Some("work")
        })
        .map(|a| IdleAction {
            id: a.id.clone(),
            idle_ambient: true,
            video: a.extra.get("video").is_some_and(gc_core::js::truthy),
            one_shot: a.extra.get("oneShot") == Some(&Value::Bool(true)),
        })
        .collect()
}
struct Docking {
    docked: bool,
}

enum EngineIdle {
    Plain(IdleCycle),
    Docked(DockedIdleCycle),
}
impl EngineIdle {
    fn new(actions: &[IdleAction], options: &Value) -> Self {
        if options["edgePeekMode"] == "docked-only" {
            Self::Docked(DockedIdleCycle::new(actions, DockedIdleConfig::default()))
        } else {
            Self::Plain(IdleCycle::new(actions))
        }
    }
    fn resolve<'a>(
        &'a mut self,
        context: IdleContext<'_>,
        docked: bool,
        rng: &mut impl Rng,
    ) -> &'a str {
        match self {
            Self::Plain(idle) => idle.resolve(context, rng),
            Self::Docked(idle) => idle.resolve(context, docked, rng, &mut quiet_period),
        }
    }
    fn next_deadline(&self, since: f64) -> Option<f64> {
        match self {
            Self::Plain(idle) => idle.next_deadline(since),
            Self::Docked(idle) => idle.next_deadline(since),
        }
    }
    fn clip_key(&self, id: &str) -> Option<u64> {
        match self {
            Self::Plain(idle) => idle.clip_key(id),
            Self::Docked(idle) => idle.clip_key(id),
        }
    }
    fn finish(&mut self, id: &str, now: f64, key: Option<u64>, rng: &mut impl Rng) {
        match self {
            Self::Plain(idle) => idle.finish(id, now, key, rng),
            Self::Docked(idle) => idle.finish(
                id,
                now,
                key.map_or(FinishKey::None, FinishKey::Receipt),
                rng,
                &mut quiet_period,
            ),
        }
    }
    fn cancel_edge_peek(&mut self, now: f64, rng: &mut impl Rng) -> bool {
        match self {
            Self::Plain(_) => false,
            Self::Docked(idle) => idle.cancel_edge_peek(now, rng, &mut quiet_period),
        }
    }
}

#[path = "character.rs"]
mod character;

fn snapshot_builtin_quotes(plugin: &Path) -> [Option<Box<[u8]>>; 4] {
    snapshot_quotes_in(&plugin.join("sidecars/gemini_chan"))
}

fn snapshot_quotes_in(directory: &Path) -> [Option<Box<[u8]>>; 4] {
    [
        "quotes.json",
        "quotes-ja.json",
        "quotes-zh.json",
        "quotes-zh-TW.json",
    ]
    .map(|name| {
        std::fs::read(directory.join(name))
            .ok()
            .map(Vec::into_boxed_slice)
    })
}

fn is_stop_completion_pose(pose: &str, source: &str) -> bool {
    source == "hook-oneshot" && matches!(pose, "proud" | "spin")
}

fn resolve(actions: &[ActionDef], pose: &str, plugin: &Path, cache: &Path) -> ResolvedFrames {
    resolve_action_frames(
        actions.iter().find(|a| a.id == pose),
        plugin,
        Some(cache),
        None,
    )
}
fn active_skin_id<'a>(
    selection: &str,
    routine: &routine::Routine,
    packs: &'a [SkinPack],
) -> &'a str {
    if selection != "auto" {
        return packs
            .iter()
            .find(|pack| pack.id == selection)
            .map_or("default", |pack| pack.id.as_str());
    }
    let mut ordered = packs.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|pack| std::cmp::Reverse(pack.priority));
    let day = routine.local_date_key.get(5..).unwrap_or("");
    let calendar_match = |pack: &&SkinPack| {
        let festivals = pack.auto_trigger.as_ref().and_then(|v| v.get("festivals"));
        if let Some(festival) = routine.festival
            && festivals
                .and_then(Value::as_array)
                .is_some_and(|arr| arr.iter().any(|v| v == festival))
        {
            return true;
        }
        if festivals.is_some() {
            return false;
        }
        let Some(calendar) = &pack.calendar else {
            return false;
        };
        let start = calendar["start"].as_str().unwrap_or("");
        let end = calendar["end"].as_str().unwrap_or("");
        if start <= end {
            start <= day && day <= end
        } else {
            day >= start || day <= end
        }
    };
    ordered
        .iter()
        .find(|pack| calendar_match(pack))
        .or_else(|| {
            ordered.iter().find(|pack| {
                match pack
                    .auto_trigger
                    .as_ref()
                    .and_then(|v| v.get("routineSlots"))
                {
                    Some(slots) => slots
                        .as_array()
                        .is_some_and(|slots| slots.iter().any(|v| v == routine.slot)),
                    None => pack.period.as_deref() == Some(routine.slot),
                }
            })
        })
        .map_or("default", |pack| pack.id.as_str())
}

impl<R: Rng> Engine<R> {
    /// Initialize catalog, configuration, input readers and first frame.
    ///
    /// # Errors
    /// Returns an error if the catalog is unavailable or requested mode is unsupported.
    pub fn new(input: EngineOptions, rng: R) -> Result<Self, Box<dyn std::error::Error>> {
        let user = input
            .files
            .hook
            .parent()
            .unwrap_or(Path::new(""))
            .join("packs/skins");
        Self::new_with_skin_dir(input, rng, Some(&user))
    }

    /// Initialize with an explicitly selected user-pack directory, or no user packs.
    ///
    /// # Errors
    /// Returns an error if the catalog is unavailable.
    pub fn new_with_skin_dir(
        input: EngineOptions,
        rng: R,
        user_dir: Option<&Path>,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        let paths = companion_paths(&input, user_dir);
        let actions = load_actions(&input.plugin)?;
        let ids: Vec<_> = actions.iter().map(|a| a.id.clone()).collect();
        let config = initial_config(&input.saved, &input.options, &input.environment, &ids);
        let ambient = ambient_actions(&actions);
        let frames = resolve(&actions, "idle", &input.plugin, &input.cache);
        let skin_packs = load_skin_packs(&input.plugin, user_dir);
        let builtin_quote_bytes = snapshot_builtin_quotes(&input.plugin);
        let greeting_claim = default_greeting(&input.files);
        let file_paths = quota_file_defaults(input.files);
        let context_source = default_context_source(&file_paths);
        let api = ApiState::new(&file_paths, &input.options);
        let cast = character::CharacterState::new(&input.plugin, &input.options, skin_packs);
        let skin_packs = cast.packs_of(CharacterId::Gemini);
        let mut engine = Self {
            config,
            action_views: action_views(&input.plugin, &actions),
            actions,
            action_ids: ids,
            plugin: input.plugin,
            cache: input.cache,
            paths,
            skin_packs,
            active_skin: "default".to_owned(),
            work: work_pipeline(file_paths, input.now),
            idle: EngineIdle::new(&ambient, &input.options),
            docking: Docking {
                docked: input
                    .options
                    .get("initialEdgeDocked")
                    .is_some_and(gc_core::js::truthy),
            },
            hook_one_shots: HookOneShots::default(),
            sleep_edges: SleepEdges::default(),
            pending_sleep_edge: None,
            sleep_edge_sequence: 0,
            immediate_startle_until: 0.0,
            pending_startle: None,
            toy: ToyPlay::default(),
            toy_burst: None,
            toy_cooldown_until: 0.0,
            clips: ClipPlayback::default(),
            clock: input.clock,
            rng,
            pose: "idle".into(),
            frame_paths: Arc::from(frames.paths.clone()),
            frames,
            index: 0,
            advanced_at: input.now,
            pose_started_at: input.now,
            has_ticked: false,
            last_tick_at: input.now,
            current_source: "idle",
            current_token: None,
            latched_error: None,
            latched_hook: None,
            consumed_errors: HashMap::new(),
            consumed_hooks: HashMap::new(),
            background_active: false,
            manual: ManualControl::default(),
            pet_pokes: LocalizedPetPokes::default(),
            manual_poke: None,
            persistence: input
                .config_output
                .map(|path| ConfigPersistence::new(path, input.saved)),
            presentation_state: PresentationState::new(&input.options),
            pending_pose: None,
            pending_frames: Arc::from([]),
            builtin_quote_bytes,
            quote_books: HashMap::new(),
            custom_quotes_path: input.custom_quotes,
            custom_quotes_fp: FingerprintCache::default(),
            custom_quotes: Value::Null,
            pickers: HashMap::new(),
            time_quotes: HashMap::new(),
            pose_bubble: None,
            popped_pose: None,
            grab_kind: "grabbedIdle",
            grab_last_bubble_at: 0.0,
            pose_bubble_work_done: false,
            pose_bubble_sleep_variant: None,
            pose_refresh_at: 0.0,
            event_bubble: None,
            manual_bubble: None,
            bubbles: EventBubbles::default(),
            greeting: DailyGreeting::default(),
            greeting_claim: Box::new(greeting_claim),
            presence_source: None,
            background_source: None,
            quota_update: None,
            lifecycle: Lifecycle::Running,
            quota_source: Box::new(NoQuotaSource),
            quota_info: Value::Null,
            context_source: Box::new(context_source),
            rewards: RewardState::default(),
            api,
            cast,
        };
        engine.start(input.now);
        Ok(engine)
    }
    /// Apply what needs the assembled engine before the first tick.
    fn start(&mut self, now: f64) {
        self.refresh_rotation();
        // Without an observation yet, a fixed or default character shows from the start.
        let selected = resolve_character(
            self.character_mode(),
            controls::default_character(&self.config.config),
            None,
        );
        if selected.id != self.cast.current {
            self.switch_character(selected.id, now);
        }
        if self.config.persist_initial {
            self.persist_config();
        }
        if self.config.config["language"] == "ko" {
            self.refresh_bubble("idle", now, false, false);
        }
    }
    /// Construct using a fully resolved, explicit JS-compatible paths object.
    /// Runtime-path overrides must be applied before calling this method.
    ///
    /// # Errors
    /// Returns an error when the action catalog is unavailable.
    pub fn new_with_companion_paths(
        mut input: EngineOptions,
        rng: R,
        paths: CompanionPaths,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        input.plugin.clone_from(&paths.plugin_dir);
        input.cache.clone_from(&paths.frame_cache_dir);
        input.files.hook.clone_from(&paths.hook_state_path);
        input.files.hint.clone_from(&paths.hook_hint_path);
        input.files.telemetry.clone_from(&paths.telemetry_path);
        input.files.quota_snapshot = Some(paths.quota_snapshot_path.clone());
        if input.config_output.is_some() {
            input.config_output = Some(paths.tui_config_path.clone());
        }
        if input.custom_quotes.is_some() {
            input.custom_quotes = Some(paths.custom_quotes_path.clone());
        }
        let mut engine = Self::new_with_skin_dir(input, rng, Some(&paths.skin_packs_dir))?;
        engine.greeting_claim = Box::new(FileGreetingClaim::new(
            paths.routine_greetings_path.clone(),
            "desktop",
        ));
        engine.paths = paths;
        Ok(engine)
    }
    /// Install explicitly constructed host sources, replacing any existing source set.
    #[must_use]
    pub fn with_sources(mut self, sources: super::live_sources::EngineSources) -> Self {
        self.presence_source = Some(sources.presence);
        self.background_source = Some(sources.background);
        self.context_source = sources.context;
        self.api.reader = ApiValueReader::new(sources.brains);
        self.greeting_claim = sources.greeting;
        self.quota_source = sources.quota.unwrap_or_else(|| Box::new(NoQuotaSource));
        self
    }

    /// Stop background quota work; idempotent and never joins an in-flight fetch.
    /// Other methods remain callable after disposal; the disposed worker no longer fetches.
    pub fn dispose(&mut self) {
        if self.lifecycle == Lifecycle::Running {
            self.quota_source.dispose();
            self.lifecycle = Lifecycle::Disposed;
        }
    }

    /// Loaded action definitions, in catalog order.
    #[must_use]
    pub fn actions(&self) -> Vec<Value> {
        self.action_views.clone()
    }
    /// Current configuration.
    #[must_use]
    pub fn config(&self) -> &Value {
        &self.config.config
    }
    /// Complete JS-compatible companion path view.
    #[must_use]
    pub fn paths(&self) -> &CompanionPaths {
        &self.paths
    }
    /// Runtime source files, including active-conversation state not in the JS getter.
    #[must_use]
    pub fn file_paths(&self) -> &EngineFilePaths {
        self.work.files().paths()
    }

    /// Replace the scoped context source with a host or test implementation.
    pub fn set_context_source(&mut self, source: impl ContextResolver + 'static) {
        self.context_source = Box::new(source);
    }

    /// Replace the no-op quota source; the host owns any background work.
    pub fn set_quota_source(&mut self, source: impl QuotaSource + 'static) {
        self.quota_source = Box::new(source);
    }

    /// Set the engine-owned presence detector used by [`Self::tick_sources`].
    pub fn set_presence_source(&mut self, source: impl PresenceSource + 'static) {
        self.presence_source = Some(Box::new(source));
    }

    /// Set the engine-owned background monitor used by [`Self::tick_sources`].
    pub fn set_background_source(&mut self, source: impl BackgroundTaskSource + 'static) {
        self.background_source = Some(Box::new(source));
    }

    /// Set the callback for completed quota fetches; invoked by the engine thread on tick.
    pub fn set_quota_update_callback(&mut self, callback: impl FnMut() + 'static) {
        self.quota_update = Some(Box::new(callback));
    }

    fn request_quota_refreshes(&mut self, count: usize) {
        for _ in 0..count {
            self.quota_source.refresh();
        }
    }

    fn read_quota(&mut self, now: f64) -> Result<Value, gc_core::js::TypeError> {
        let current = self.quota_source.current(now);
        let options = QuotaOptions {
            now,
            language: self.config.config["language"].as_str().unwrap_or("en"),
            clock: &self.clock,
            selection: self.config.config["quotaSelection"].as_str(),
            updated_at: None,
        };
        resolve_quota(
            &current,
            self.work.files().quota_snapshot.as_ref(),
            self.work.files().telemetry.as_ref(),
            &options,
        )
        .map_err(|_| gc_core::js::TypeError)
    }

    fn decorate_pool(&self, pool: &mut Value, now: f64) -> Result<(), gc_core::js::TypeError> {
        let Some(id) = pool["id"].as_str() else {
            return Ok(());
        };
        let provider = if id.starts_with("gemini") {
            "gemini"
        } else {
            "claude"
        };
        let meter = weekly_quota_meter(pool, &self.config.config, now, self.clock.zone());
        let language = self.config.config["language"].as_str().unwrap_or("en");
        let (guide, status) = quota_meter_copy(&meter, language)?;
        pool["provider"] = json!(provider);
        pool["meter"] = json!({"segments":meter.segments,"futureActiveDays":meter.future_active_days,
            "expected":meter.expected,"pace":meter.pace,"guide":guide,"status":status});
        Ok(())
    }

    fn decorate_quota(&self, mut quota: Value, now: f64) -> Result<Value, gc_core::js::TypeError> {
        if let Some(pools) = quota["pools"].as_array_mut() {
            for pool in pools {
                self.decorate_pool(pool, now)?;
            }
        }
        if quota["selected"].is_object() {
            self.decorate_pool(&mut quota["selected"], now)?;
        }
        if let Some(fraction) = quota["selected"]["fraction"].as_f64() {
            let tier = if fraction == 0.0 {
                "empty"
            } else if fraction < 0.1 {
                "critical"
            } else if fraction < LOW_QUOTA_THRESHOLD {
                "low"
            } else if fraction <= 0.5 {
                "half"
            } else {
                "normal"
            };
            let id = quota["selected"]["id"].as_str().unwrap_or("");
            let label = ENTRIES
                .iter()
                .find(|entry| entry.id == id)
                .map_or(id, |entry| entry.name)
                .to_owned();
            quota["tier"] = json!(tier);
            quota["poolLabel"] = json!(label);
        }
        Ok(quota)
    }

    /// Apply and persist valid weekly quota settings; the next tick recomputes the meters.
    pub fn set_weekly_quota(&mut self, patch: &Value) {
        if controls::set_weekly_quota(&mut self.config, patch) {
            self.persist_config();
        }
    }

    /// The effective API estimate provider.
    #[must_use]
    pub fn api_provider(&self) -> &'static str {
        controls::api_provider(&self.api.session)
            .or_else(|| controls::api_provider(&self.config.config))
            .unwrap_or(controls::API_PROVIDERS[0])
    }

    /// The effective API estimate period.
    #[must_use]
    pub fn api_period(&self) -> &'static str {
        controls::api_period(&self.api.session)
            .or_else(|| controls::api_period(&self.config.config))
            .unwrap_or(controls::API_PERIODS[0])
    }

    /// Apply and persist valid API estimate settings; the next tick recomputes the estimate.
    pub fn set_api_value(&mut self, patch: &Value) {
        for (key, valid) in [
            ("apiProvider", controls::api_provider(patch).is_some()),
            ("apiPeriod", controls::api_period(patch).is_some()),
        ] {
            if valid {
                self.api.session[key] = Value::Null;
            }
        }
        if controls::set_api_value(&mut self.config, patch) {
            self.persist_config();
        }
    }

    /// Advance the API estimate period or provider for a key press.
    fn cycle_api(&mut self, action: &str) -> Value {
        let (key, next) = if action == "cycle_api_period" {
            let next = controls::next_choice(self.api_period(), &controls::API_PERIODS);
            ("apiPeriod", next)
        } else {
            let next = controls::next_choice(self.api_provider(), &controls::API_PROVIDERS);
            ("apiProvider", next)
        };
        let patch = json!({ key: next });
        self.set_api_value(&patch);
        patch
    }

    fn resolve_api_value(&mut self, now: f64, context: Option<&Value>) {
        let provider = self.api_provider();
        let period = self.api_period();
        let hook = self.work.files().hook.as_ref();
        let telemetry = self.work.files().telemetry.as_ref();
        let text = |value: Option<&Value>| {
            value
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let id = text(hook.and_then(|h| h.get("conversationId")))
            .or_else(|| text(telemetry.and_then(|t| t.get("conversation_id"))))
            .or_else(|| text(telemetry.and_then(|t| t.get("session_id"))))
            .or_else(|| text(context.and_then(|c| c.get("conversationId"))))
            .or_else(|| {
                match read_active_conversation(&self.file_paths().active_conversation, hook, now) {
                    ConversationSelection::Id(id) => Some(id),
                    _ => None,
                }
            });
        let own = |value: &Value, key: &str| {
            (text(value.get("conversationId")) == id)
                .then(|| text(value.get(key)))
                .flatten()
        };
        let context_model = context.and_then(|c| own(c, "model"));
        let hook_model = hook.and_then(|h| own(h, "modelSlug"));
        let telemetry_model = text(telemetry.and_then(|t| t.pointer("/model/id")))
            .or_else(|| text(telemetry.and_then(|t| t.pointer("/model/display_name"))))
            .map(|model| model_slug(&model));
        let activity = hook
            .and_then(|h| {
                h.get("eventId")
                    .filter(|v| !v.is_null())
                    .or_else(|| h.get("updatedAt"))
            })
            .cloned();
        let family = (provider != "auto").then_some(provider);
        let (conversation, recorded_model) = id.as_deref().map_or((None, None), |id| {
            self.api
                .reader
                .conversation(id, activity.as_ref(), family, now)
        });
        // Auto follows the conversation's model, not the pet or its quota ring.
        let family = family.or_else(|| {
            let model = context_model
                .or(recorded_model)
                .or(hook_model)
                .or(telemetry_model)?;
            ["gemini", "claude"]
                .into_iter()
                .find(|family| matches_pool_family(&model, family))
        });
        let cycle = family.and_then(|family| {
            let selection = format!("{family}:{period}");
            let entry = ENTRIES.iter().find(|entry| entry.id == selection)?;
            let pool = self.quota_info["pools"]
                .as_array()?
                .iter()
                .find(|pool| pool["id"] == selection.as_str())?;
            let pool = json!({"name":entry.name,"resetTime":pool["resetTime"]});
            let window = pool_cycle_window(&selection, &pool, now)?;
            Some(self.api.reader.cycle(&window, now))
        });
        self.api.value = json!({"provider":provider,"period":period,
            "conversation":conversation,"cycle":cycle});
    }

    /// Refresh quota files before validating a selected pool.
    ///
    /// # Errors
    /// Returns an error for invalid quota time or localization values.
    pub fn set_quota_selection(
        &mut self,
        selection: Option<&str>,
        now: f64,
    ) -> Result<Value, gc_core::js::TypeError> {
        let requests = self.work.refresh_files(now);
        self.request_quota_refreshes(requests);
        let available =
            if selection.is_some_and(|id| !crate::upstream::quota::is_quota_selection(id)) {
                Self::quota_ids(&self.read_quota(now)?)
            } else {
                Vec::new()
            };
        let result = controls::set_quota_selection(&mut self.config, selection, &available);
        Ok(self.apply_control(result, now))
    }

    /// Cycle available pools in canonical then extra order.
    ///
    /// # Errors
    /// Returns an error for invalid quota time or localization values.
    pub fn cycle_quota_pool(
        &mut self,
        delta: i32,
        now: f64,
    ) -> Result<Value, gc_core::js::TypeError> {
        let requests = self.work.refresh_files(now);
        self.request_quota_refreshes(requests);
        let ids = Self::quota_ids(&self.read_quota(now)?);
        let selection = controls::next_quota_selection(&self.config, &ids, delta == -1);
        self.set_quota_selection(selection.as_deref(), now)
    }

    fn quota_ids(quota: &Value) -> Vec<String> {
        quota["pools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|pool| pool["id"].as_str().map(str::to_owned))
            .collect()
    }

    fn skin_frames(&self, pose: &str) -> ResolvedFrames {
        let skin = self
            .skin_packs
            .iter()
            .find(|pack| pack.id == self.active_skin);
        if self.cast.current == CharacterId::Claude {
            return self.claude_frames(pose, skin);
        }
        // A skin that restyles the parent also covers the variation, which it has no art for.
        let base = base_for(self.cast.current, pose);
        let resolve = |action: Option<&ActionDef>| {
            resolve_action_frames(action, &self.plugin, Some(&self.cache), skin)
        };
        // A variation has only its extracted video; anything else is the parent's job.
        if let Some(variant) = variant_action(&self.actions, pose)
            .filter(|_| skin.is_none_or(|pack| pack.action(base).is_none()))
        {
            let frames = resolve(Some(&variant));
            if frames.source == FrameSource::WebmCache {
                return frames;
            }
        }
        resolve(self.actions.iter().find(|action| action.id == base))
    }

    /// Rebuild the variation pools from the clips the plugin and the active skin can show.
    fn refresh_rotation(&mut self) {
        if self.cast.current == CharacterId::Claude {
            let rotation = self.claude_rotation();
            self.work.set_rotation(rotation);
            return;
        }
        let videos = self.plugin.join("assets/videos");
        let video = |id: &str| {
            let path = videos.join(format!("{id}.webm"));
            path.exists().then(|| path.to_string_lossy().into_owned())
        };
        let skin = self
            .skin_packs
            .iter()
            .find(|pack| pack.id == self.active_skin);
        let base = self.actions.iter().filter_map(|action| {
            let media = video(&action.id).or_else(|| {
                action
                    .frames
                    .as_ref()
                    .filter(|frames| !frames.is_empty())
                    .map(|frames| frames.join("|"))
            })?;
            Some((action.id.clone(), media))
        });
        // An uncached variation would replace the parent's extracted clip with static frames.
        let has_cache = |id: &str| read_manifest(&self.cache.join(id)).is_some();
        let variants = GEMINI_WORK_VARIANTS.iter().filter_map(|(id, parent)| {
            (skin.is_none_or(|pack| pack.action(parent).is_none())
                && (has_cache(id) || !has_cache(parent))
                && self.actions.iter().any(|action| action.id == *parent))
            .then(|| video(id))
            .flatten()
            .map(|media| ((*id).to_owned(), media))
        });
        let rotation = WorkRotation::new(base.chain(variants));
        self.work.set_rotation(rotation);
    }

    /// Whether `pose` is a catalog action or one of its work variations.
    fn is_playable(&self, pose: &str) -> bool {
        self.actions.iter().any(|action| action.id == pose)
            || variant_action(&self.actions, pose).is_some()
            || (self.cast.current == CharacterId::Claude
                && self.cast.current.base_action_id(pose) != pose)
    }

    fn apply_active_skin(&mut self, now: f64) {
        let selection = controls::skin_selection(&self.config.config, self.cast.current);
        let next = active_skin_id(
            selection,
            &routine::evaluate(self.clock.at(now)),
            &self.skin_packs,
        )
        .to_owned();
        if next == self.active_skin {
            return;
        }
        self.active_skin = next;
        self.refresh_rotation();
        self.refresh_frames();
    }

    /// Re-resolve the current and pending pose frames, keeping the frame index in range.
    fn refresh_frames(&mut self) {
        self.frames = self.skin_frames(&self.pose);
        self.frame_paths = Arc::from(self.frames.paths.clone());
        self.index = self.index.min(self.frames.paths.len().saturating_sub(1));
        if let Some(pose) = self.pending_pose.as_deref() {
            self.pending_frames = Arc::from(self.skin_frames(pose).paths);
        }
    }

    /// Switch the extracted frame cache, re-resolving the current and pending pose frames.
    ///
    /// Returns `false` without any change when `dir` is already the cache.
    pub fn set_frame_cache_dir(&mut self, dir: PathBuf) -> bool {
        if self.cache == dir {
            return false;
        }
        self.cache = dir;
        self.refresh_rotation();
        self.refresh_frames();
        true
    }

    /// Current resolved skin, distinct from the configured selection.
    #[must_use]
    pub fn active_skin(&self) -> &str {
        &self.active_skin
    }

    /// Available default and discovered skin descriptors in cycling order.
    #[must_use]
    pub fn available_skins(&self) -> Vec<Value> {
        let mut result = vec![json!({"id":"default","name":"Default"})];
        result.extend(self.skin_packs.iter().map(|pack| {
            let mut value = json!({"id":pack.id,"name":pack.name});
            if let Some(names) = &pack.names {
                value["names"] = names.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
            }
            value
        }));
        result
    }

    /// Return deduplicated active-skin first frame paths in action order.
    #[must_use]
    pub fn get_first_frame_paths(&self) -> Vec<PathBuf> {
        let mut seen = std::collections::HashSet::new();
        self.actions
            .iter()
            .filter_map(|action| self.skin_frames(&action.id).paths.into_iter().next())
            .filter(|path| seen.insert(path.clone()))
            .collect()
    }

    /// Set a skin selection and apply it immediately when valid.
    pub fn set_skin(&mut self, selection: &str, now: f64) -> Value {
        let ids = self
            .skin_packs
            .iter()
            .map(|pack| pack.id.clone())
            .collect::<Vec<_>>();
        let result = controls::set_skin_for(&mut self.config, self.cast.current, selection, &ids);
        if result.apply_skin {
            self.apply_active_skin(now);
        }
        self.apply_control(result, now)
    }

    /// Replace the default file-backed greeting claim with an injected source.
    pub fn set_greeting_claim(&mut self, claim: impl GreetingClaim + 'static) {
        self.greeting_claim = Box::new(claim);
    }

    /// Report whether the overlay is docked, cancelling a live ambient edge peek on undock.
    pub fn set_edge_docked(&mut self, docked: bool, now: f64) -> Value {
        if docked != self.docking.docked {
            self.docking.docked = docked;
            if !docked
                && self.current_source == "idle"
                && self.pose == "edge_peek"
                && self.idle.cancel_edge_peek(now, &mut self.rng)
            {
                self.manual.force_transition = true;
            }
        }
        json!({"edgeDocked":self.docking.docked})
    }

    fn persist_config(&mut self) {
        if let Some(persistence) = self.persistence.as_mut() {
            let _ = persistence.persist(&self.config, &mut self.rng);
        }
    }

    /// Show a status message in an idle-styled bubble for `duration_ms`.
    ///
    /// Like other manual bubbles, nothing is shown while `showBubble` is off.
    pub fn show_status_bubble(&mut self, text: String, now: f64, duration_ms: f64) {
        self.show_manual_bubble("idle", Some(text), now, duration_ms);
    }

    fn show_manual_bubble(&mut self, id: &str, text: Option<String>, now: f64, duration: f64) {
        self.show_manual_bubble_styled(id, text, None, now, duration);
    }

    fn show_manual_bubble_styled(
        &mut self,
        id: &str,
        text: Option<String>,
        style: Option<&str>,
        now: f64,
        duration: f64,
    ) {
        if self.config.config["showBubble"] != true {
            return;
        }
        let mut bubble = if let Some(text) = text.filter(|text| !text.is_empty()) {
            let style = self
                .actions
                .iter()
                .find(|a| a.id == id)
                .and_then(|a| a.extra.get("bubbleStyle"))
                .and_then(Value::as_str)
                .unwrap_or("speech");
            let text = if self.config.config["language"] == "ko" {
                format_player_dialogue(
                    &text,
                    self.config.config["playerName"].as_str().unwrap_or(""),
                )
            } else {
                text
            };
            json!({"id":id,"text":text,"style":style})
        } else {
            self.bubble(id, false, now, false)
        };
        if let Some(style) = style {
            bubble["style"] = json!(style);
        }
        bubble["expiresAt"] = json!(now + duration);
        self.manual_bubble = Some((bubble, now + duration));
    }

    fn pin(&mut self, id: &str, now: f64) {
        self.clear_token_reward();
        self.manual.shot = None;
        self.manual_poke = None;
        self.config.config["autoMode"] = json!(false);
        self.config.config["pinned"] = json!(id);
        self.persist_config();
        self.show_manual_bubble(id, None, now, 3800.0);
    }

    /// Select an action as a pinned loop, or temporarily play an eligible one-shot when `once` is true.
    /// `None`, the empty ID, and `auto` resume automatic behavior.
    pub fn select_pose(&mut self, id: Option<&str>, once: bool, now: f64) -> Value {
        self.work.touch(now);
        let Some(id) = id.filter(|id| !id.is_empty() && *id != "auto") else {
            return self.handle_action("auto", now);
        };
        let Some(action) = self.actions.iter().find(|action| action.id == id) else {
            return json!({});
        };
        let one_shot = action.extra.get("oneShot") == Some(&Value::Bool(true));
        self.put_away_toy();
        if !once || !one_shot {
            self.pin(id, now);
            return json!({"pinned":id,"mode":"loop"});
        }
        let frames = self.skin_frames(id);
        #[expect(
            clippy::cast_precision_loss,
            reason = "frame duration follows JS number arithmetic"
        )]
        let clip_ms = frames.paths.len() as f64 * frames.frame_ms;
        self.manual_poke = None;
        self.manual.sequence += 1;
        self.manual.shot = Some(ManualOneShot {
            id: id.to_owned(),
            token: self.manual.sequence.to_string(),
            until: now + 5500.0_f64.max(clip_ms + 500.0),
            once_clip: true,
        });
        self.show_manual_bubble(id, None, now, 3800.0_f64.max(clip_ms));
        json!({"oneShot":id,"mode":"once"})
    }

    /// Return presentation fields without polling a presence source.
    #[must_use]
    pub fn presentation(&self) -> Presentation {
        Presentation {
            antigravity_running: self.presentation_state.presence,
            visibility_override: self.presentation_state.visibility_override,
            character_visible: self.presentation_state.visibility_override == "shown"
                || (self.presentation_state.visibility_override == "auto"
                    && self.presentation_state.presence),
            show_help: self.presentation_state.show_help,
        }
    }

    /// Set the runtime visibility override; no configuration is persisted.
    pub fn set_always_show(&mut self, enabled: bool) -> Value {
        self.presentation_state.visibility_override = if enabled { "shown" } else { "auto" };
        json!({"alwaysShow":enabled,"characterVisible":self.presentation().character_visible})
    }

    /// Pending debounce deadline on the caller's clock, if persistence is enabled.
    #[must_use]
    pub fn persist_deadline(&self) -> Option<f64> {
        self.persistence
            .as_ref()
            .and_then(ConfigPersistence::deadline)
    }

    /// Earliest known visual or persistence deadline, in the caller's millisecond clock.
    /// `None` means no currently scheduled deadline. External producer changes still need
    /// their own wake mechanism; tick first after any such change. Overdue deadlines return `now`.
    #[must_use]
    pub fn next_wake_at(&self, now: f64) -> Option<f64> {
        let mut deadline: Option<f64> = None;
        let mut offer = |time: f64| {
            if time.is_finite() && time > 0.0 {
                let time = time.max(now);
                deadline = Some(deadline.map_or(time, |previous| previous.min(time)));
            }
        };
        let loop_mode = self.config.config["transitionMode"] == "loop-end";
        self.offer_animation_deadline(loop_mode, &mut offer);
        if let Some(time) = self.persist_deadline() {
            offer(time);
        }
        if let Some((_, time)) = &self.manual_bubble {
            offer(*time);
        }
        if let Some((_, time)) = &self.event_bubble {
            offer(*time);
        }
        if self.pose_bubble.is_some()
            && self.manual_bubble.is_none()
            && self.event_bubble.is_none()
            && self.config.config["showBubble"] == true
            && self.manual.hold.is_none()
        {
            offer(self.pose_refresh_at);
        }
        if let Some((_, time)) = &self.popped_pose {
            offer(*time);
        }
        self.offer_manual_deadlines(loop_mode, &mut offer);
        if let Some(clip) = self.clips.active() {
            offer(clip.deadline);
        }
        if let Some(latch) = &self.latched_hook
            && !latch.started
        {
            offer(latch.expires_at);
        }
        if let Some(latch) = &self.latched_error
            && !latch.started
        {
            offer(latch.expires_at);
        }
        if self.immediate_startle_until > self.last_tick_at {
            offer(self.immediate_startle_until);
        }
        if self.rewards.immediate_token_until > self.last_tick_at {
            offer(self.rewards.immediate_token_until);
        }
        if self.rewards.reset_until > self.last_tick_at {
            offer(self.rewards.reset_until);
        }
        for (started, time) in [
            self.pending_startle,
            self.rewards.pending_token_reward,
            self.rewards.pending_quota_reset,
        ]
        .into_iter()
        .flatten()
        {
            if !started && time > self.last_tick_at {
                offer(time);
            }
        }
        self.offer_work_deadlines(&mut offer);
        self.offer_duet_deadline(&mut offer);
        if let Some(time) = self.clock.next_routine_boundary(self.last_tick_at) {
            offer(time);
        }
        if self.config.config["autoMode"] == true
            && self.manual.hold.is_none()
            && self.manual.shot.is_none()
        {
            let sleep_at = self.work.files().last_activity + 300_000.0;
            if sleep_at > self.last_tick_at {
                offer(sleep_at);
            }
            if self.current_source == "idle"
                && self.toy.kind().is_none()
                && let Some(time) = self.idle.next_deadline(self.last_tick_at)
            {
                offer(time);
            }
        }
        deadline
    }

    /// Next visible frame, or the loop boundary that a single-frame clip must reach.
    fn offer_animation_deadline(&self, loop_mode: bool, offer: &mut impl FnMut(f64)) {
        if self.frames.paths.len() > 1 && self.frames.frame_ms > 0.0 {
            offer(self.advanced_at + self.frames.frame_ms);
        } else if loop_mode
            && self.has_ticked
            && ((self.is_loop_special() && self.current_source != "manual-hold")
                || (self.current_source == "idle" && self.idle.clip_key(&self.pose).is_some())
                || self.pending_pose.is_some())
        {
            offer(if self.frames.paths.is_empty() {
                self.last_tick_at
            } else {
                self.pose_started_at + self.frames.frame_ms.max(450.0)
            });
        }
    }

    /// Manual, poke and toy expiry; the loop boundary owns whichever is playing.
    fn offer_manual_deadlines(&self, loop_mode: bool, offer: &mut impl FnMut(f64)) {
        if let Some(shot) = &self.manual.shot
            && !(loop_mode && self.current_source == "manual-oneshot")
        {
            offer(shot.until);
        }
        if let Some(poke) = &self.manual_poke
            && !(loop_mode && self.current_source == "poke")
        {
            offer(poke.until);
        }
        if let Some(toy) = &self.toy_burst
            && !(loop_mode && self.current_source == "toy")
        {
            offer(toy.until);
        }
        if self.toy_burst.is_none() && self.toy_cooldown_until > self.last_tick_at {
            offer(self.toy_cooldown_until);
        }
    }

    fn offer_work_deadlines(&self, offer: &mut impl FnMut(f64)) {
        if matches!(self.current_source, "hook-work" | "telemetry")
            && let Some(time) = self.work.next_rotation()
        {
            offer(time);
        }
        let files = self.work.files();
        if let Some(hook) = files.hook.as_ref() {
            for key in ["errorUntil", "recoveryUntil", "until"] {
                if let Some(time) = hook[key].as_f64().filter(|time| *time > self.last_tick_at) {
                    offer(time);
                }
            }
            if let Ok(Some(phase)) =
                crate::upstream::pose_scheduler::leased_work(hook, self.last_tick_at)
                && let Some(updated) = hook["updatedAt"].as_f64()
            {
                offer(
                    updated
                        + if phase == "wrench" {
                            180_000.0
                        } else {
                            crate::upstream::pose_scheduler::WORK_LEASE_MS
                        },
                );
            }
        }
        if let Some(telemetry) = files.telemetry.as_ref()
            && super::selection::active_telemetry_state(Some(telemetry), self.last_tick_at)
                .is_some()
            && let Some(updated) = telemetry["updatedAt"].as_f64()
        {
            offer(updated + 15_000.0);
        }
    }

    /// Service a due save using the same millisecond clock passed to `handle_action`.
    /// The host must arrange a wake at `persist_deadline`; ticks do not service it.
    /// Errors are suppressed like the TUI.
    pub fn service_persist(&mut self, now: f64) {
        if let Some(persistence) = self.persistence.as_mut() {
            let _ = persistence.run_due(now, &self.config, &mut self.rng);
        }
    }

    /// Flush only a pending save. Errors are suppressed like the TUI.
    pub fn flush_persist(&mut self) {
        if let Some(persistence) = self.persistence.as_mut() {
            let _ = persistence.flush(&self.config, &mut self.rng);
        }
    }

    /// Change language, persist immediately, and relocalize retained bubbles.
    pub fn set_language(&mut self, language: &str, now: f64) -> Value {
        let result = controls::set_language(&mut self.config, language);
        if !result.relocalize_bubbles {
            return result.value;
        }
        self.persist_config();
        self.popped_pose = None;
        if language == "ko" {
            let pose = self.pose.clone();
            self.refresh_bubble(&pose, now, false, false);
        } else {
            self.pose_bubble = None;
        }
        if let Some((mut bubble, until)) = self.manual_bubble.take() {
            let id = bubble["id"].as_str().unwrap_or("").to_owned();
            let mut text = self.quote(&id, false, now, false);
            if self.manual.hold.is_some() {
                text = self.drag_quote(self.grab_kind());
            }
            bubble["text"] = json!(text);
            self.manual_bubble = Some((bubble, until));
        }
        if let Some((mut bubble, until)) = self.event_bubble.take() {
            let id = bubble["id"].as_str().unwrap_or("").to_owned();
            bubble["text"] = json!(self.quote(&id, false, now, false));
            self.event_bubble = Some((bubble, until));
        }
        result.value
    }

    fn grab_kind(&self) -> &'static str {
        self.grab_kind
    }

    fn drag_quote(&mut self, kind: &str) -> String {
        let fallback = match kind {
            "grabbedSleeping" => "grabbedIdle",
            "droppedSleeping" => "dropped",
            other => other,
        };
        let language = self.config.config["language"].as_str().unwrap_or("en");
        if language != "ko" {
            return l10n::t(language, &format!("tui.drag.{fallback}"), &Value::Null)
                .unwrap_or_default();
        }
        let drag = &l10n::korean_quotes_for(self.cast.current)["drag"];
        let pool = match kind {
            "grabbedIdle" => &drag["grabbed"]["idle"],
            "grabbedWork" => &drag["grabbed"]["work"],
            "grabbedSleeping" => drag["grabbed"]["sleeping"]
                .as_array()
                .filter(|v| !v.is_empty())
                .map_or(&drag["grabbed"]["idle"], |_| &drag["grabbed"]["sleeping"]),
            "droppedSleeping" => drag["droppedSleeping"]
                .as_array()
                .filter(|v| !v.is_empty())
                .map_or(&drag["dropped"], |_| &drag["droppedSleeping"]),
            _ => &drag["dropped"],
        };
        pool.as_array()
            .and_then(|pool| self.time_quote(&format!("drag:{kind}"), pool))
            .unwrap_or_else(|| {
                l10n::t("ko", &format!("tui.drag.{fallback}"), &Value::Null).unwrap_or_default()
            })
    }

    /// Begin a manual grab, capturing the current work state after refreshing runtime files.
    ///
    /// # Errors
    /// Returns malformed hook conversion errors.
    pub fn begin_grab(&mut self, now: f64) -> Result<Value, gc_core::js::TypeError> {
        if self.manual.hold.is_some() {
            return Ok(json!({"grabbing":true}));
        }
        let background = self.background_active;
        let observation = self.work.refresh(now, &mut |_, _| background)?;
        self.request_quota_refreshes(observation.quota_refreshes);
        self.grab_kind = if self.pose == "sleeping" {
            "grabbedSleeping"
        } else if observation.working || is_working(base_for(self.cast.current, &self.pose)) {
            "grabbedWork"
        } else {
            "grabbedIdle"
        };
        self.work.touch(now);
        self.clear_token_reward();
        self.clear_toy_burst(now);
        self.manual_poke = None;
        self.manual.shot = None;
        self.manual.sequence += 1;
        self.manual.hold = Some(self.manual.sequence.to_string());
        self.manual.force_transition = true;
        let text = self.drag_quote(self.grab_kind());
        self.show_manual_bubble_styled("dangling", Some(text), Some("burst"), now, 60_000.0);
        self.grab_last_bubble_at = now;
        Ok(json!({"grabbing":true}))
    }

    /// Refresh the held-character bubble when its three-second throttle permits.
    pub fn refresh_grab_bubble(&mut self, now: f64) -> bool {
        if self.manual.hold.is_none() || now - self.grab_last_bubble_at < 3000.0 {
            return false;
        }
        self.grab_last_bubble_at = now;
        let text = self.drag_quote(self.grab_kind());
        self.show_manual_bubble_styled("dangling", Some(text), Some("burst"), now, 60_000.0);
        true
    }

    /// End a grab and start the skin-aware drop reaction.
    pub fn end_grab(&mut self, now: f64) -> Value {
        if self.manual.hold.take().is_none() {
            return json!({"dropped":false});
        }
        self.work.touch(now);
        let frames = self.skin_frames("pout_turn");
        #[expect(
            clippy::cast_precision_loss,
            reason = "frame duration follows JS number arithmetic"
        )]
        let clip_ms = frames.paths.len() as f64 * frames.frame_ms;
        let loop_mode = self.config.config["transitionMode"] == "loop-end";
        self.manual.sequence += 1;
        self.manual.shot = Some(ManualOneShot {
            id: "pout_turn".into(),
            token: self.manual.sequence.to_string(),
            until: now
                + if loop_mode {
                    5500.0_f64.max(clip_ms + 500.0)
                } else {
                    5500.0
                },
            once_clip: loop_mode,
        });
        self.manual.force_transition = true;
        let text = self.drag_quote(if self.grab_kind == "grabbedSleeping" {
            "droppedSleeping"
        } else {
            "dropped"
        });
        let style = self
            .actions
            .iter()
            .find(|action| action.id == "pout_turn")
            .and_then(|action| action.extra.get("bubbleStyle"))
            .and_then(Value::as_str)
            .filter(|style| !style.is_empty())
            .unwrap_or("burst")
            .to_owned();
        self.show_manual_bubble_styled("pout_turn", Some(text), Some(&style), now, 6200.0);
        self.grab_kind = "grabbedIdle";
        json!({"dropped":true})
    }

    /// Pop all bubble layers and temporarily suppress the default pose bubble.
    pub fn pop_bubble(&mut self, now: f64) -> Value {
        let eligible_pose = self.pose_bubble.is_some()
            && self
                .popped_pose
                .as_ref()
                .is_none_or(|(pose, until)| pose != &self.pose || now >= *until);
        let popped = self.manual_bubble.is_some() || self.event_bubble.is_some() || eligible_pose;
        self.manual_bubble = None;
        self.event_bubble = None;
        self.pose_bubble = None;
        if popped {
            let delay = 12_000.0 + (self.rng.next_f64() * 6001.0).floor();
            self.popped_pose = Some((self.pose.clone(), now + delay));
        }
        json!({"popped":popped})
    }

    /// Sanitize and persist a player name, including Korean confirmation and pose refresh.
    pub fn set_player_name(&mut self, name: &str, now: f64) -> Value {
        self.work.touch(now);
        let name = sanitize_player_name(name, true);
        self.config.config["playerName"] = json!(name);
        self.persist_config();
        if self.config.config["language"] == "ko" {
            let key = if name.is_empty() {
                "nameCleared"
            } else {
                "nameSet"
            };
            if let Some(pool) = l10n::korean_quotes_for(self.cast.current)
                .get("system")
                .and_then(|v| v.get(key))
                .and_then(Value::as_array)
                && let Some(text) = self.time_quote(&format!("system:{key}"), pool)
                && !text.is_empty()
            {
                self.show_manual_bubble_styled("wave", Some(text), Some("love"), now, 4500.0);
            }
            let pose = self.pose.clone();
            self.refresh_bubble(&pose, now, false, false);
        }
        json!({"playerName": name})
    }

    /// Show a notice; omitted duration is 3000ms and invalid explicit duration is 6200ms.
    pub fn show_notice(
        &mut self,
        text: &str,
        style: Option<&str>,
        now: f64,
        duration: Option<f64>,
    ) {
        let duration = duration.map_or(
            3000.0,
            |v| if v.is_finite() && v > 0.0 { v } else { 6200.0 },
        );
        let pose = self.pose.clone();
        self.show_manual_bubble_styled(
            &pose,
            Some(text.to_owned()),
            style.or(Some("speech")).filter(|s| !s.is_empty()),
            now,
            duration,
        );
    }

    fn apply_control(&mut self, result: controls::ControlResult, now: f64) -> Value {
        match result.persist {
            Persist::None => {}
            Persist::Schedule => {
                if let Some(persistence) = self.persistence.as_mut() {
                    persistence.schedule(now);
                }
            }
            Persist::Immediate => self.persist_config(),
        }
        result.value
    }

    fn cycle_skin(&mut self, now: f64) -> Value {
        let ids = self
            .skin_packs
            .iter()
            .map(|pack| pack.id.clone())
            .collect::<Vec<_>>();
        let result = controls::cycle_skin_for(&mut self.config, self.cast.current, &ids);
        let selection = result.value["skin"].as_str().unwrap_or("auto").to_owned();
        let value = self.set_skin(&selection, now);
        let selected = self
            .available_skins()
            .into_iter()
            .find(|skin| skin["id"] == selection)
            .unwrap_or_else(|| json!({"id":selection,"name":selection}));
        let language = self.config.config["language"].as_str().unwrap_or("en");
        let label = l10n::skin_label(language, &selected).unwrap_or_default();
        self.show_manual_bubble_styled("idle", Some(label), Some("speech"), now, 3000.0);
        value
    }

    fn toggle_bubbles(&mut self, now: f64) -> Value {
        let result = controls::toggle_bubbles(&mut self.config, self.manual.hold.is_some());
        if result.refresh_grab_bubble {
            let text = self.drag_quote(self.grab_kind());
            self.show_manual_bubble_styled("dangling", Some(text), Some("burst"), now, 60_000.0);
            self.grab_last_bubble_at = now;
        }
        self.apply_control(result, now)
    }

    fn toy_quote(&mut self, key: &str) -> String {
        let language = self.config.config["language"]
            .as_str()
            .unwrap_or("en")
            .to_owned();
        if language == "ko" {
            let pool = l10n::korean_quotes_for(self.cast.current)["toy"][key].as_array();
            if let Some(text) = pool
                .and_then(|pool| self.time_quote(&format!("toy:{key}"), pool))
                .filter(|s| !s.is_empty())
            {
                return text;
            }
        }
        l10n::t(&language, &format!("tui.toy.{key}"), &Value::Null).unwrap_or_default()
    }

    fn clear_toy_burst(&mut self, now: f64) {
        self.toy_burst = None;
        self.toy.resolve("busy", now);
    }

    fn finish_toy(&mut self, now: f64) {
        if let Some(burst) = self.toy_burst.take() {
            self.toy.finish(Some(&burst.token), now);
            self.toy_cooldown_until = self.toy_cooldown_until.max(now + TOY_COOLDOWN_MS);
        }
    }

    fn finish_loop_toy(&mut self, now: f64) {
        if let Some(token) = self.current_token.as_deref() {
            self.toy.finish(Some(token), now);
            self.toy_cooldown_until = self.toy_cooldown_until.max(now + TOY_COOLDOWN_MS);
            if self
                .toy_burst
                .as_ref()
                .is_some_and(|burst| burst.token == token)
            {
                self.toy_burst = None;
            }
        }
    }

    fn put_away_toy(&mut self) {
        self.toy.select(None);
        self.toy_burst = None;
        self.toy_cooldown_until = 0.0;
        if self.current_source == "toy" {
            self.manual.force_transition = true;
        }
    }

    /// Select a toy or put it away; unknown selections are ignored.
    pub fn set_toy(&mut self, kind: Option<&str>, now: f64) -> Value {
        if kind.is_some_and(|kind| !matches!(kind, "feather" | "yarn")) {
            return json!({"toy":self.toy.kind()});
        }
        self.toy_burst = None;
        self.toy_cooldown_until = 0.0;
        let (key, style, duration) = if let Some(kind) = kind {
            if self.pose == "sleeping" {
                self.work.touch(now);
            }
            if self.config.config["autoMode"] != true {
                self.config.config["autoMode"] = json!(true);
                self.config.config["pinned"] = Value::Null;
                self.persist_config();
            }
            self.toy.select(Some(kind));
            self.manual.force_transition = true;
            (
                if kind == "feather" {
                    "selectFeather"
                } else {
                    "selectYarn"
                },
                "love",
                3500.0,
            )
        } else {
            self.put_away_toy();
            ("putAway", "speech", 3000.0)
        };
        let text = self.toy_quote(key);
        let pose = self.pose.clone();
        self.show_manual_bubble_styled(&pose, Some(text), Some(style), now, duration);
        json!({"toy":self.toy.kind()})
    }

    /// Project selected toy and playback state at the supplied engine clock.
    #[must_use]
    pub fn toy_status(&self, now: f64) -> Value {
        json!({"kind":self.toy.kind(),"playing":self.toy_burst.is_some() && self.current_source == "toy", "cooldownRemainingMs":if self.toy_burst.is_some() { 0.0 } else { (self.toy_cooldown_until-now).max(0.0) }})
    }

    /// Explicitly approach the selected toy, refreshing injected runtime files first.
    ///
    /// # Errors
    /// Returns malformed hook conversion errors.
    pub fn play_toy(
        &mut self,
        now: f64,
        background: &mut impl FnMut(&EngineFiles, f64) -> bool,
    ) -> Result<Value, gc_core::js::TypeError> {
        self.work.touch(now);
        let observation = self.work.refresh(now, background)?;
        self.request_quota_refreshes(observation.quota_refreshes);
        let hook_error = self
            .work
            .files()
            .hook
            .as_ref()
            .and_then(|h| h.get("errorUntil"))
            .and_then(Value::as_f64)
            .is_some_and(|until| until > now);
        if observation.hook_work.is_some() || observation.telemetry_pose.is_some() || hook_error {
            let text = self.toy_quote("busy");
            let pose = self.pose.clone();
            self.show_manual_bubble_styled(&pose, Some(text), Some("speech"), now, 3000.0);
            return Ok(json!({"toy":self.toy.kind(),"toyBusy":true}));
        }
        if self.toy.kind().is_none() {
            self.toy.select(Some("feather"));
        }
        if self.config.config["autoMode"] != true {
            self.config.config["autoMode"] = json!(true);
            self.config.config["pinned"] = Value::Null;
            self.persist_config();
        }
        let language = self.config.config["language"]
            .as_str()
            .unwrap_or("en")
            .to_owned();
        let Some(reply) = self
            .toy
            .approach("idle", now, true, &language, &mut self.rng)
        else {
            return Ok(json!({"toy":self.toy.kind()}));
        };
        let action = reply.action;
        let fallback = reply.text;
        self.clear_token_reward();
        let kind = self.toy.kind().unwrap_or("feather");
        self.manual.shot = None;
        self.manual_poke = None;
        let frames = self.skin_frames(action);
        #[expect(
            clippy::cast_precision_loss,
            reason = "frame duration follows JS number arithmetic"
        )]
        let clip_ms = frames.paths.len() as f64 * frames.frame_ms;
        self.toy_burst = Some(ToyBurst {
            action,
            token: self.toy.playback_token().unwrap_or_default(),
            until: now + 5500.0_f64.max(clip_ms + 500.0),
        });
        self.toy_cooldown_until = self.toy_cooldown_until.max(
            now + if kind == "feather" {
                TOY_COOLDOWN_MS
            } else {
                6800.0
            },
        );
        let text = if language == "ko" {
            let text = self.toy_quote(kind);
            if text.is_empty() {
                self.quote(action, false, now, false)
            } else {
                text
            }
        } else if fallback.is_empty() {
            self.quote(action, false, now, false)
        } else {
            fallback.to_owned()
        };
        self.show_manual_bubble_styled(
            action,
            Some(text),
            Some("love"),
            now,
            6200.0_f64.max(clip_ms),
        );
        Ok(json!({"toy":self.toy.kind(),"toyAction":action}))
    }

    fn early_action(&mut self, name: &str, now: f64) -> Option<Value> {
        if name == "cycle_skin" {
            return Some(self.cycle_skin(now));
        }
        self.work.touch(now);
        match name {
            "refresh_quota" => {
                self.quota_source.refresh();
                Some(json!({"quotaRefreshed":true}))
            }
            "cycle_quota_pool" => Some(
                self.cycle_quota_pool(1, now)
                    .unwrap_or_else(|_| json!({"quotaError":true})),
            ),
            "cycle_api_period" | "cycle_api_provider" => Some(self.cycle_api(name)),
            "cycle_character" => Some(self.cycle_character(now)),
            _ => None,
        }
    }

    /// Pin the next or previous looping pose the displayed character offers.
    fn cycle_pin(&mut self, forward: bool, now: f64) -> Value {
        self.put_away_toy();
        let choices: Vec<_> = self
            .actions
            .iter()
            .filter(|action| {
                action.extra.get("oneShot") != Some(&Value::Bool(true))
                    && self.cast.current.lists_action(&action.id)
            })
            .map(|action| action.id.clone())
            .collect();
        if choices.is_empty() {
            return json!({});
        }
        let current = self.config.config["pinned"]
            .as_str()
            .unwrap_or_else(|| base_for(self.cast.current, &self.pose));
        let index = choices.iter().position(|id| id == current).unwrap_or(0);
        let next = if forward {
            (index + 1) % choices.len()
        } else {
            (index + choices.len() - 1) % choices.len()
        };
        let id = &choices[next];
        self.pin(id, now);
        json!({"pinned":id})
    }

    /// Handle the supported presentation, pin-cycle and auto commands; unknown actions are ignored.
    /// Quota cycle failures return `quotaError`; callers needing the error should use `cycle_quota_pool`.
    pub fn handle_action(&mut self, name: &str, now: f64) -> Value {
        if let Some(result) = self.early_action(name, now) {
            return result;
        }
        match name {
            "scale_up" | "scale_down" | "cycle_scale" | "set_scale_auto" | "set_scale_1x"
            | "set_scale_2x" | "set_scale_3x" | "set_scale_4x" | "set_scale_5x"
            | "set_scale_6x" => {
                let action = match name {
                    "scale_up" => ScaleAction::Up,
                    "scale_down" => ScaleAction::Down,
                    "cycle_scale" => ScaleAction::Cycle,
                    "set_scale_1x" => ScaleAction::Set("1x"),
                    "set_scale_2x" => ScaleAction::Set("2x"),
                    "set_scale_3x" => ScaleAction::Set("3x"),
                    "set_scale_4x" => ScaleAction::Set("4x"),
                    "set_scale_5x" => ScaleAction::Set("5x"),
                    "set_scale_6x" => ScaleAction::Set("6x"),
                    _ => ScaleAction::Set("auto"),
                };
                let result = controls::scale(&mut self.config, action);
                self.apply_control(result, now)
            }
            "cycle_language" => {
                let result = controls::cycle_language(&mut self.config);
                let language = result.value["language"].as_str().unwrap_or("ko").to_owned();
                self.set_language(&language, now)
            }
            "toggle_renderer" => {
                let result = controls::toggle_renderer(&mut self.config);
                self.apply_control(result, now)
            }
            "toggle_bubbles" => self.toggle_bubbles(now),
            "toggle_help" => {
                self.presentation_state.show_help = !self.presentation_state.show_help;
                json!({"showHelp":self.presentation_state.show_help})
            }
            "toggle_visibility" => {
                self.presentation_state.visibility_override =
                    if self.presentation().character_visible {
                        "hidden"
                    } else {
                        "shown"
                    };
                json!({"visibilityOverride":self.presentation_state.visibility_override,"characterVisible":self.presentation().character_visible})
            }
            "pin_next" | "pin_prev" => self.cycle_pin(name == "pin_next", now),
            "auto" => {
                self.put_away_toy();
                self.manual.shot = None;
                self.manual_poke = None;
                self.manual.force_transition = true;
                self.config.config["autoMode"] = json!(true);
                self.config.config["pinned"] = Value::Null;
                self.persist_config();
                if self.config.config["language"] != "ko" {
                    let language = self.config.config["language"].as_str().unwrap_or("en");
                    let text =
                        l10n::t(language, "Auto · Follow Agent", &Value::Null).unwrap_or_default();
                    self.show_manual_bubble_styled("idle", Some(text), Some("speech"), now, 3000.0);
                    return json!({"auto":true});
                }
                let pool = l10n::korean_quotes_for(self.cast.current)
                    .get("system")
                    .and_then(|v| v.get("autoResume"))
                    .and_then(Value::as_array);
                let text = pool
                    .and_then(|pool| self.time_quote("system:autoResume", pool))
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| self.quote("idle", false, now, false));
                self.show_manual_bubble("idle", Some(text), now, 3500.0);
                json!({"auto":true})
            }
            "cycle_toy" | "play_toy" | "pet" | "poke" | "feed" => {
                self.handle_interaction(name, now)
            }
            _ => json!({}),
        }
    }

    fn handle_interaction(&mut self, name: &str, now: f64) -> Value {
        match name {
            "cycle_toy" => {
                let next = match self.toy.kind() {
                    None => Some("feather"),
                    Some("feather") => Some("yarn"),
                    _ => None,
                };
                self.set_toy(next, now)
            }
            "play_toy" => {
                let background = self.background_active;
                self.play_toy(now, &mut |_, _| background)
                    .unwrap_or_else(|_| json!({}))
            }
            "pet" if self.pose == "sleeping" => {
                self.clear_toy_burst(now);
                self.wake_by_pet(now)
            }
            "pet" | "poke" => {
                self.clear_toy_burst(now);
                self.handle_poke(name, now)
            }
            "feed" => {
                self.clear_token_reward();
                self.clear_toy_burst(now);
                self.handle_feed(now)
            }
            _ => json!({}),
        }
    }

    fn sleep_quote(&mut self, kind: &str) -> String {
        let sleep = &l10n::korean_quotes_for(self.cast.current)["sleep"];
        let pool = match kind {
            "wakeDoze" => &sleep["wake"]["doze"],
            "wakeNap" => &sleep["wake"]["nap"],
            _ => &sleep[kind],
        };
        pool.as_array()
            .and_then(|pool| self.time_quote(kind, pool))
            .unwrap_or_default()
    }

    fn wake_by_pet(&mut self, now: f64) -> Value {
        let frames = self.skin_frames("wave");
        #[expect(
            clippy::cast_precision_loss,
            reason = "frame duration follows JS number arithmetic"
        )]
        let clip_ms = frames.paths.len() as f64 * frames.frame_ms;
        let loop_mode = self.config.config["transitionMode"] == "loop-end";
        self.manual.sequence += 1;
        self.manual.shot = Some(ManualOneShot {
            id: "wave".into(),
            token: self.manual.sequence.to_string(),
            until: now
                + if loop_mode {
                    5500.0_f64.max(clip_ms + 500.0)
                } else {
                    5500.0
                },
            once_clip: loop_mode,
        });
        self.manual.force_transition = true;
        let text = (self.config.config["language"] == "ko").then(|| {
            let kind = if l10n::sleep_variant(now, &self.clock) == "doze" {
                "wakeDoze"
            } else {
                "wakeNap"
            };
            self.sleep_quote(kind)
        });
        self.show_manual_bubble_styled("wave", text, Some("love"), now, 6200.0);
        json!({"petted":true})
    }

    fn handle_poke(&mut self, name: &str, now: f64) -> Value {
        let state = if name == "poke" && !is_working(base_for(self.cast.current, &self.pose)) {
            "coding"
        } else {
            base_for(self.cast.current, &self.pose)
        }
        .to_owned();
        let player = self.config.config["playerName"]
            .as_str()
            .unwrap_or("")
            .to_owned();
        let result = self.pet_pokes.react(
            LocalizedPokeContext {
                state: &state,
                now,
                language: self.config.config["language"].as_str().unwrap_or("en"),
                has_pet_nuzzle: name == "pet"
                    && self.actions.iter().any(|action| action.id == "pet_nuzzle"),
                ko_quotes: l10n::korean_quotes_for(self.cast.current),
            },
            &mut self.rng,
            &|text| format_player_dialogue(text, &player),
        );
        if let Some(mut result) = result {
            self.claude_poke_text(&mut result, &state, now);
            let id = result["id"].as_str().unwrap_or("");
            if name == "pet" && is_petting(id) {
                let count = self.config.config["petCount"].as_f64().unwrap_or(0.0);
                self.config.config["petCount"] = json!(count + 1.0);
                self.persist_config();
            }
            if self.config.config["transitionMode"] == "loop-end" {
                let reaction = self.pet_pokes.resolve(&state, now).cloned();
                if let Some(reaction) = reaction
                    .as_ref()
                    .filter(|r| Some(&r.token) != self.current_token.as_ref())
                {
                    let frames = self.skin_frames(reaction.id);
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "frame duration follows JS number arithmetic"
                    )]
                    let until = now + frames.paths.len() as f64 * frames.frame_ms + 500.0;
                    self.pet_pokes.extend_until(until);
                }
                self.manual_poke = self.pet_pokes.resolve(&state, now).cloned();
                self.manual.shot = None;
            }
            self.show_manual_bubble(id, result["text"].as_str().map(str::to_owned), now, 6200.0);
        }
        if name == "pet" {
            json!({"petted":true})
        } else {
            json!({"poked":true})
        }
    }

    fn handle_feed(&mut self, now: f64) -> Value {
        self.manual_poke = None;
        let frames = self.skin_frames("eat_tokens");
        #[expect(
            clippy::cast_precision_loss,
            reason = "frame duration follows JS number arithmetic"
        )]
        let clip_ms = frames.paths.len() as f64 * frames.frame_ms;
        let loop_mode = self.config.config["transitionMode"] == "loop-end";
        self.manual.sequence += 1;
        self.manual.shot = Some(ManualOneShot {
            id: "eat_tokens".into(),
            token: self.manual.sequence.to_string(),
            until: now
                + if loop_mode {
                    5500.0_f64.max(clip_ms + 500.0)
                } else {
                    5500.0
                },
            once_clip: loop_mode,
        });
        self.show_manual_bubble_styled("eat_tokens", None, Some("love"), now, 6200.0);
        json!({"fed":true})
    }

    fn manual_target(
        &self,
        observation: &WorkObservation,
    ) -> Option<(String, &'static str, Option<String>)> {
        if let Some(token) = self.manual.hold.as_ref() {
            return Some(("dangling".into(), "manual-hold", Some(token.clone())));
        }
        if let Some(shot) = self.manual.shot.as_ref() {
            return Some((shot.id.clone(), "manual-oneshot", Some(shot.token.clone())));
        }
        if self.config.config["transitionMode"] == "loop-end"
            && let Some(poke) = self.manual_poke.as_ref()
        {
            return Some((poke.id.into(), "poke", Some(poke.token.clone())));
        }
        if self.config.config["transitionMode"] == "loop-end"
            && let Some(burst) = self.toy_burst.as_ref()
        {
            return Some((burst.action.into(), "toy", Some(burst.token.clone())));
        }
        let pinned = self.config.config["pinned"].as_str();
        if !should_follow_task(
            self.config.config["autoMode"] == true,
            pinned,
            observation.hook_work.as_ref(),
            observation.telemetry_pose,
        ) && let Some(id) =
            pinned.filter(|id| self.actions.iter().any(|action| action.id == *id))
        {
            return Some((id.to_owned(), "pinned", None));
        }
        None
    }

    fn reload_quotes(&mut self) {
        if files::differs(
            &mut self.custom_quotes_fp,
            self.custom_quotes_path.as_deref(),
        ) {
            self.custom_quotes =
                files::read(self.custom_quotes_path.as_deref()).unwrap_or(Value::Null);
            self.quote_books.clear();
            self.pickers.clear();
        }
    }
    fn time_quote(&mut self, key: &str, pool: &[Value]) -> Option<String> {
        let all: Vec<_> = pool.iter().filter_map(Value::as_str).collect();
        if all.is_empty() {
            return None;
        }
        let available: Vec<_> = all
            .iter()
            .copied()
            .filter(|s| {
                self.time_quotes
                    .get(key)
                    .is_none_or(|previous| previous != s)
            })
            .collect();
        let choices = if available.is_empty() {
            &all
        } else {
            &available
        };
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss,
            reason = "random index follows JS"
        )]
        let index = (self.rng.next_f64() * choices.len() as f64).floor() as usize;
        let text = choices[index].to_owned();
        self.time_quotes.insert(key.to_owned(), text.clone());
        Some(format_player_dialogue(
            &text,
            self.config.config["playerName"].as_str().unwrap_or(""),
        ))
    }
    fn ensure_quote_book(&mut self, language: &str) {
        if !self.quote_books.contains_key(language) {
            let ids: Vec<_> = self.actions.iter().map(|a| a.id.clone()).collect();
            let builtin = if language == "ko" {
                l10n::korean_quotes_for(self.cast.current).clone()
            } else {
                let index = match language {
                    "en" => Some(0),
                    "ja" => Some(1),
                    "zh" => Some(2),
                    "zh-TW" => Some(3),
                    _ => None,
                };
                let bytes = match self.cast.current {
                    CharacterId::Gemini => &self.builtin_quote_bytes,
                    CharacterId::Claude => &self.cast.claude_quote_bytes,
                };
                index
                    .and_then(|i| bytes[i].as_deref())
                    .and_then(|bytes| gc_core::json::parse_js_json(&String::from_utf8_lossy(bytes)))
                    .unwrap_or(Value::Null)
            };
            let custom = if language == "en" {
                &self.custom_quotes
            } else {
                self.custom_quotes
                    .get("languages")
                    .and_then(|v| v.get(language))
                    .unwrap_or(&Value::Null)
            };
            let mut book = quotes::merge_quotes(&ids, &builtin, custom);
            if self.cast.current == CharacterId::Claude {
                character::fill_claude_states(&mut book, &ids);
            }
            self.quote_books.insert(language.to_owned(), book);
        }
    }
    fn quote(&mut self, id: &str, ambient: bool, now: f64, work_done: bool) -> String {
        let id = base_for(self.cast.current, id);
        self.reload_quotes();
        let language = self.config.config["language"]
            .as_str()
            .unwrap_or("en")
            .to_owned();
        self.ensure_quote_book(&language);
        if language != "ko" {
            let book = &self.quote_books[&language];
            let line = self
                .pickers
                .entry(language)
                .or_default()
                .pick(id, ambient, book, &mut self.rng)
                .ok()
                .flatten();
            return line
                .filter(gc_core::js::truthy)
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_else(|| {
                    self.actions
                        .iter()
                        .find(|a| a.id == id)
                        .and_then(|a| a.extra.get("label"))
                        .and_then(Value::as_str)
                        .unwrap_or(id)
                        .to_owned()
                });
        }
        let custom = self
            .custom_quotes
            .get("languages")
            .and_then(|v| v.get("ko"))
            .and_then(|v| v.get("states"))
            .and_then(|v| v.get(id))
            .and_then(Value::as_array)
            .filter(|pool| !pool.is_empty())
            .cloned();
        if let Some(pool) = custom
            && let Some(text) = self.time_quote(&format!("custom:{id}"), &pool)
        {
            return text;
        }
        if work_done {
            let pool = l10n::korean_quotes_for(self.cast.current)
                .get("workDone")
                .and_then(|v| v.get(id))
                .and_then(Value::as_array);
            if let Some(pool) = pool
                && let Some(text) = self.time_quote(&format!("workDone:{id}"), pool)
                && !text.is_empty()
            {
                return text;
            }
        }
        if id == "sleeping"
            && l10n::sleep_variant(now, &self.clock) == "doze"
            && let Some(pool) = l10n::korean_quotes_for(self.cast.current)
                .get("sleep")
                .and_then(|v| v.get("doze"))
                .and_then(Value::as_array)
            && let Some(text) = self.time_quote("doze", pool)
            && !text.is_empty()
        {
            return text;
        }
        if id == "idle" && self.rng.next_f64() < 0.4 {
            let slot = l10n::idle_time_slot(now, &self.clock);
            if let Some(pool) = l10n::korean_quotes_for(self.cast.current)
                .get("idleByTime")
                .and_then(|v| v.get(slot))
                .and_then(Value::as_array)
                && let Some(text) = self.time_quote(&format!("idle:{slot}"), pool)
                && !text.is_empty()
            {
                return text;
            }
        }
        let picker = self.pickers.entry(language.clone()).or_default();
        let book = &self.quote_books[&language];
        let line = picker
            .pick(id, ambient, book, &mut self.rng)
            .ok()
            .flatten()
            .filter(gc_core::js::truthy)
            .or_else(|| {
                picker
                    .pick("idle", true, book, &mut self.rng)
                    .ok()
                    .flatten()
            })
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        format_player_dialogue(
            &line,
            self.config.config["playerName"].as_str().unwrap_or(""),
        )
    }
    fn bubble(&mut self, id: &str, ambient: bool, now: f64, work_done: bool) -> Value {
        let text = self.quote(id, ambient, now, work_done);
        let style = self
            .actions
            .iter()
            .find(|a| a.id == base_for(self.cast.current, id))
            .and_then(|a| a.extra.get("bubbleStyle"))
            .and_then(Value::as_str)
            .unwrap_or("speech");
        json!({"id":id,"text":text,"style":style})
    }
    fn refresh_bubble(&mut self, pose: &str, now: f64, ambient: bool, work_done: bool) {
        let drawn = self.bubble(pose, ambient, now, work_done);
        self.pose_bubble_sleep_variant =
            (pose == "sleeping").then(|| l10n::sleep_variant(now, &self.clock));
        self.pose_bubble_work_done = work_done;
        self.pose_refresh_at = now + 12_000.0 + (self.rng.next_f64() * 6001.0).floor();
        // Key order follows the JS object literal.
        let mut bubble = json!({"id":pose,"workDone":work_done,"text":drawn["text"]});
        if let Some(variant) = self.pose_bubble_sleep_variant {
            bubble["sleepVariant"] = json!(variant);
        }
        bubble["style"] = drawn["style"].clone();
        bubble["updatedAt"] = json!(now);
        bubble["nextRefreshAt"] = json!(self.pose_refresh_at);
        self.pose_bubble = Some(bubble);
    }
    /// Tick with an explicitly injected presence observation; no host probing is performed.
    ///
    /// # Errors
    /// Returns malformed hook conversion errors.
    pub fn tick_with_presence(
        &mut self,
        now: f64,
        present: bool,
        background: &mut impl FnMut(&EngineFiles, f64) -> bool,
    ) -> Result<Tick, gc_core::js::TypeError> {
        if present
            && !self.presentation_state.presence
            && self.presentation_state.visibility_override == "hidden"
        {
            self.presentation_state.visibility_override = "auto";
        }
        self.presentation_state.presence = present;
        self.tick(now, background)
    }

    /// Tick with the engine-owned detectors, after refreshing hook, telemetry and hints.
    ///
    /// # Errors
    /// Returns malformed hook conversion errors.
    pub fn tick_sources(&mut self, now: f64) -> Result<Tick, gc_core::js::TypeError> {
        let mut presence = self.presence_source.take();
        let mut background = self.background_source.take();
        let result = self.tick_internal(now, &mut |files, at, presentation| {
            let present = presence.as_mut().is_some_and(|source| {
                source.is_present(at, files.hook.as_ref(), files.telemetry.as_ref())
            });
            if present && !presentation.presence && presentation.visibility_override == "hidden" {
                presentation.visibility_override = "auto";
            }
            presentation.presence = present;
            background
                .as_mut()
                .is_some_and(|source| source.is_active(files.active_hint.as_ref(), present, at))
        });
        self.presence_source = presence;
        self.background_source = background;
        result
    }

    /// Refresh files, evaluate background on fresh data, schedule and advance frames.
    /// Call `service_persist` independently at `persist_deadline`; ticking does not run timers.
    ///
    /// Higher-priority interactions and full bubble handling are not implemented.
    ///
    /// # Errors
    /// Returns malformed hook conversion errors.
    pub fn tick(
        &mut self,
        now: f64,
        background: &mut impl FnMut(&EngineFiles, f64) -> bool,
    ) -> Result<Tick, gc_core::js::TypeError> {
        self.tick_internal(now, &mut |files, at, _| background(files, at))
    }

    fn tick_internal(
        &mut self,
        now: f64,
        background: &mut impl FnMut(&EngineFiles, f64, &mut PresentationState) -> bool,
    ) -> Result<Tick, gc_core::js::TypeError> {
        let updates = self.quota_source.take_updates();
        if let Some(callback) = &mut self.quota_update {
            for _ in 0..updates {
                callback();
            }
        }
        let loop_mode = self.config.config["transitionMode"] == "loop-end";
        if !loop_mode {
            self.apply_active_skin(now);
        }
        let observation = self.work.refresh(now, &mut |files, at| {
            background(files, at, &mut self.presentation_state)
        })?;
        self.request_quota_refreshes(observation.quota_refreshes);
        let quota = self.read_quota(now)?;
        self.quota_info = self.decorate_quota(quota, now)?;
        self.observe_quota_reset(now);
        let context = self.context_source.resolve(
            self.work.files().hook.as_ref(),
            self.work.files().telemetry.as_ref(),
            now,
            self.config.config["language"].as_str().unwrap_or("en"),
        )?;
        self.select_character(now, context.context.as_ref());
        self.observe_token_reward(now, context.context.as_ref(), observation.background_active);
        self.resolve_api_value(now, context.context.as_ref());
        let force_background = observation.background_active && !self.background_active;
        self.background_active = observation.background_active;
        let force_cancel = self.current_source == "hook-work"
            && observation.hook_work.is_none()
            && super::pure::is_telemetry_cancelling_hook_work(
                self.work.files().hook.as_ref().unwrap_or(&Value::Null),
                self.work.files().telemetry.as_ref().unwrap_or(&Value::Null),
            );
        if force_background {
            self.clear_token_reward();
            self.latched_hook = None;
            self.clips.cancel(now, &mut |_, _| {});
            if self.event_bubble.as_ref().is_some_and(|(bubble, _)| {
                matches!(bubble["id"].as_str(), Some("done" | "proud" | "spin"))
            }) {
                self.event_bubble = None;
            }
        }
        if loop_mode {
            self.clips.expire(now, &mut |_, _| {});
            self.advance_loop(
                now,
                &observation,
                force_background || force_cancel || self.manual.force_transition,
            );
            self.manual.force_transition = false;
        } else {
            self.advance_immediate(now, &observation);
        }
        let bubble = self.update_bubbles(now, &observation)?;
        // JS clamps the stored cursor after loop-end skin changes and before projection.
        self.index = self.index.min(self.frames.paths.len().saturating_sub(1));
        self.last_tick_at = now;
        self.update_duet(now, &observation);
        let snapshot = self.make_snapshot(
            now,
            &observation,
            bubble.clone(),
            context.context.clone(),
            context.model_name.clone(),
        );
        let bubble = self.legacy_bubble(bubble);
        let mut tick = Tick {
            snapshot,
            at: now,
            pose: self.pose.clone(),
            working: observation.working,
            active_work_category: observation.category,
            frame: self.frames.paths.get(self.index).cloned(),
            frame_index: self.index,
            frame_count: self.frames.paths.len(),
            bubble,
            pending_pose: self.pending_pose.clone(),
            pending_frame_paths: Arc::clone(&self.pending_frames),
            toy: self.toy_status(now),
            quota: self.quota_info.clone(),
            context: context.context,
            model_name: context.model_name,
        };
        self.cover_with_duet(now, &mut tick);
        Ok(tick)
    }
    fn legacy_bubble(&self, mut bubble: Option<Value>) -> Option<Value> {
        if let Some(value) = bubble.as_mut().and_then(Value::as_object_mut) {
            for key in ["workDone", "sleepVariant", "updatedAt", "nextRefreshAt"] {
                value.remove(key);
            }
            if self.manual_bubble.is_none()
                && self.event_bubble.as_ref().is_some_and(|(v, _)| {
                    !matches!(v["id"].as_str(), Some("eat_tokens" | "sleep-startle"))
                })
            {
                value.remove("expiresAt");
            }
        }
        bubble
    }
    fn make_snapshot(
        &self,
        now: f64,
        observation: &WorkObservation,
        bubble: Option<Value>,
        context: Option<Value>,
        model_name: String,
    ) -> Snapshot {
        let base = base_for(self.cast.current, &self.pose);
        let found = self.actions.iter().position(|action| action.id == base);
        let action = found.map(|index| &self.actions[index]);
        let label = action
            .and_then(|a| a.extra.get("label"))
            .and_then(Value::as_str);
        let language = self.config.config["language"].as_str().unwrap_or("en");
        let pose_label = if self.current_source == "sleep-startle" && language == "ko" {
            "화들짝 기상!"
        } else {
            l10n::action_label(language, base, label, now, &self.clock)
        };
        let presentation = self.presentation();
        let hook = self.work.files().hook.as_ref();
        let telemetry = self.work.files().telemetry.as_ref();
        let cancelled = observation.hook_work.is_none()
            && super::pure::is_telemetry_cancelling_hook_work(
                hook.unwrap_or(&Value::Null),
                telemetry.unwrap_or(&Value::Null),
            );
        let tool = (!cancelled)
            .then(|| {
                hook.and_then(|h| h.get("tool"))
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            })
            .flatten();
        let edge = self.pose == "edge_peek";
        let clip = if edge {
            if self.frames.crop_kind == gc_frames::resolve::CropKind::Wide {
                0.25
            } else {
                0.20
            }
        } else {
            0.0
        };
        Snapshot {
            active_skin_id: self.active_skin.clone(),
            available_skins: self.available_skins(),
            antigravity_running: presentation.antigravity_running,
            visibility_override: presentation.visibility_override.into(),
            character_visible: presentation.character_visible,
            background_tasks_active: observation.background_active,
            active_work_category: observation
                .category
                .as_ref()
                .and_then(Value::as_str)
                .map(str::to_owned),
            is_agent_working: observation.working,
            pose: self.pose.clone(),
            pending_pose: self.pending_pose.clone(),
            pending_frame_paths: Arc::clone(&self.pending_frames),
            pose_layout: json!({"align":if edge {"right"} else {"center"},"clipRightRatio":clip,"srcWidth":self.frames.width,"srcHeight":self.frames.height,"scale":self.config.config["scale"]}),
            action: found.map(|index| self.action_views[index].clone()),
            pose_label: pose_label.into(),
            frame_path: self
                .frames
                .paths
                .get(self.index)
                .or_else(|| self.frames.paths.first())
                .cloned(),
            frame_paths: Arc::clone(&self.frame_paths),
            frame_index: self.index,
            frame_count: self.frames.paths.len(),
            bubble,
            context,
            quota: self.quota_info.clone(),
            api_value: self.api.value.clone(),
            toy: self.toy_status(now),
            model_name,
            tool,
            character: self.character_snapshot(),
            config: self.config.config.clone(),
            show_help: presentation.show_help,
        }
    }
    fn advance_immediate(&mut self, now: f64, observation: &WorkObservation) {
        self.clips.expire(now, &mut |_, _| {});
        self.maybe_start_immediate_startle(now, observation);
        let (mut next, mut source, mut token) = self.immediate_sleep_target(now, observation);
        if source == "manual-oneshot"
            && self.manual.shot.as_ref().is_some_and(|shot| shot.once_clip)
            && next == self.pose
            && token == self.current_token
            && self.frames.paths.len() > 1
            && self.index.saturating_add(self.steps(now)) >= self.frames.paths.len()
        {
            self.manual.shot = None;
            (next, source, token) = self.immediate_target(now, observation);
        }
        if source == "token-reward"
            && next == self.pose
            && self.frames.paths.len() > 1
            && self.index.saturating_add(self.steps(now)) >= self.frames.paths.len()
        {
            self.rewards.immediate_token_until = 0.0;
            (next, source, token) = self.immediate_target(now, observation);
        }
        if source == "toy"
            && next == self.pose
            && self.frames.paths.len() > 1
            && self.index.saturating_add(self.steps(now)) >= self.frames.paths.len()
        {
            self.finish_toy(now);
            (next, source, token) = self.immediate_target(now, observation);
        }
        let next = if self.is_playable(&next) {
            next
        } else {
            "idle".into()
        };
        let restart = source == "manual-oneshot" && token != self.current_token;
        if next == self.pose && !restart {
            let steps = self.steps(now);
            if source == "hook-oneshot"
                && self.frames.paths.len() > 1
                && self.index.saturating_add(steps) >= self.frames.paths.len()
                && let Some(token) = token.as_deref().filter(|token| !token.is_empty())
            {
                self.hook_one_shots.finish(token);
                self.clips.cancel(now, &mut |_, _| {});
            }
            self.advance_cursor(now, steps, false);
            self.current_source = source;
        } else {
            self.change_pose(next, source, now);
            if source == "token-reward" {
                self.show_token_reward_bubble(now);
            }
        }
        if !matches!(source, "hook-work" | "telemetry" | "idle") {
            self.work.cover();
        }
        self.current_token = if source == "manual-oneshot" {
            token
        } else {
            None
        };
    }
    fn observe_quota_reset(&mut self, now: f64) {
        let mut triggered = false;
        if self.quota_info["available"] == true
            && let Some(pools) = self.quota_info["pools"].as_array()
        {
            for pool in pools {
                if let (Some(id), Some(percent)) = (pool["id"].as_str(), pool["percent"].as_f64())
                    && self
                        .rewards
                        .previous_pool_percents
                        .insert(id.to_owned(), percent)
                        .is_some_and(|previous| {
                            previous < LOW_QUOTA_THRESHOLD * 100.0 && percent >= 90.0
                        })
                {
                    triggered = true;
                }
            }
        }
        if triggered {
            self.quota_info["resetTriggered"] = json!(true);
            self.rewards.reset_until = now + 8000.0;
            self.rewards.pending_quota_reset = Some((false, now + 15000.0));
        }
    }

    fn clear_token_reward(&mut self) {
        self.rewards.pending_token_reward = None;
        self.rewards.immediate_token_pending = false;
        self.rewards.immediate_token_until = 0.0;
    }

    fn observe_token_reward(&mut self, now: f64, context: Option<&Value>, background: bool) {
        let hook = self.work.files().hook.as_ref().unwrap_or(&Value::Null);
        let error = hook
            .get("errorUntil")
            .and_then(Value::as_f64)
            .is_some_and(|until| until > now);
        let completed = if hook
            .get("until")
            .and_then(Value::as_f64)
            .is_some_and(|until| until <= now)
        {
            Value::Null
        } else {
            hook.get("completedTurnId").cloned().unwrap_or(Value::Null)
        };
        let input = json!({
            "turnId": hook.get("turnId"), "completedTurnId": completed,
            "conversationId": hook.get("conversationId"),
            "context": context.map(|ctx| json!({"conversationId":ctx.get("conversationId"), "usedTokens":ctx.get("used")})),
            "state": if error { Some("error") } else { hook.get("state").and_then(Value::as_str) },
        });
        let triggered = self.rewards.token_reward.update(&input);
        if error || hook.get("state").and_then(Value::as_str) == Some("error") {
            self.clear_token_reward();
        } else if triggered && self.config.config["autoMode"] == true && !background {
            self.rewards.pending_token_reward = Some((false, now + 15_000.0));
            self.rewards.immediate_token_pending = true;
        }
    }

    fn follows_sleep_work(&self, observation: &WorkObservation) -> bool {
        should_follow_task(
            self.config.config["autoMode"] == true,
            self.config.config["pinned"].as_str(),
            observation.hook_work.as_ref(),
            observation.telemetry_pose,
        ) && (observation.hook_work.is_some()
            || observation
                .telemetry_pose
                .is_some_and(|state| state != "error"))
    }

    fn show_token_reward_bubble(&mut self, now: f64) {
        if self.config.config["showBubble"] != true
            || self
                .manual_bubble
                .as_ref()
                .is_some_and(|(_, until)| *until > now)
        {
            return;
        }
        let text = self.quote("eat_tokens", false, now, false);
        self.event_bubble = Some((
            json!({"id":"eat_tokens","text":text,"style":"love","expiresAt":now+6200.0}),
            now + 6200.0,
        ));
    }

    fn show_startle_bubble(&mut self, now: f64) {
        self.manual_bubble = None;
        let text = if self.config.config["language"] == "ko" {
            self.sleep_quote("startledWork")
        } else {
            self.quote("error", false, now, false)
        };
        self.event_bubble = Some((
            json!({"id":"sleep-startle","text":text,"style":"burst","expiresAt":now+6200.0}),
            now + 6200.0,
        ));
    }

    fn maybe_start_immediate_startle(&mut self, now: f64, observation: &WorkObservation) {
        let hook_error = self
            .work
            .files()
            .hook
            .as_ref()
            .and_then(|h| h.get("errorUntil"))
            .and_then(Value::as_f64)
            .is_some_and(|until| until > now);
        if self.pose == "sleeping"
            && self.manual.hold.is_none()
            && self.manual.shot.is_none()
            && self.follows_sleep_work(observation)
            && !hook_error
            && self.immediate_startle_until <= now
        {
            let frames = self.skin_frames("error");
            #[expect(
                clippy::cast_precision_loss,
                reason = "frame duration follows JS number arithmetic"
            )]
            let duration = frames.paths.len() as f64 * frames.frame_ms;
            self.immediate_startle_until = now + 800.0_f64.max(duration);
            self.show_startle_bubble(now);
        }
    }

    fn immediate_sleep_target(
        &mut self,
        now: f64,
        observation: &WorkObservation,
    ) -> (String, &'static str, Option<String>) {
        let target = self.immediate_target(now, observation);
        let interrupt =
            target.1 != "idle" || self.config.config["autoMode"] != true || observation.recovering;
        if interrupt {
            self.pending_sleep_edge = None;
        }
        if self
            .pending_sleep_edge
            .as_ref()
            .is_some_and(|edge| self.current_source == "sleep-edge" && edge.pose == self.pose)
        {
            let count = self.frames.paths.len();
            if (count > 1 && self.index.saturating_add(self.steps(now)) >= count)
                || (count <= 1 && now - self.pose_started_at >= self.frames.frame_ms)
            {
                self.pending_sleep_edge = None;
            }
        }
        self.sleep_edge_target(target, interrupt, now, observation, true)
    }
    fn sleep_edge_target(
        &mut self,
        target: (String, &'static str, Option<String>),
        interrupt: bool,
        now: f64,
        observation: &WorkObservation,
        started: bool,
    ) -> (String, &'static str, Option<String>) {
        let (pose, source, token) = target;
        let routine = routine::evaluate(self.clock.at(now));
        let eligible = !interrupt
            && source == "idle"
            && matches!(pose.as_str(), "idle" | "low_quota" | "sleeping");
        let edge = self.sleep_edges.resolve(
            &pose,
            eligible,
            &routine,
            observation.hook_work.is_some() || observation.telemetry_pose.is_some(),
            &self.action_ids,
        );
        if let Some(edge) = edge
            && self.pending_sleep_edge.is_none()
        {
            self.sleep_edge_sequence += 1;
            self.pending_sleep_edge = Some(SleepEdgeLatch {
                pose: edge.to_owned(),
                token: format!("sleep-edge:{}", self.sleep_edge_sequence),
                started,
            });
        }
        if !interrupt && let Some(edge) = self.pending_sleep_edge.as_ref() {
            return (edge.pose.clone(), "sleep-edge", Some(edge.token.clone()));
        }
        (pose, source, token)
    }
    fn immediate_target(
        &mut self,
        now: f64,
        observation: &WorkObservation,
    ) -> (String, &'static str, Option<String>) {
        if self
            .manual
            .shot
            .as_ref()
            .is_some_and(|shot| shot.until <= now)
        {
            self.manual.shot = None;
        }
        if let Some(manual) = self.manual_target(observation) {
            return manual;
        }
        let reaction_state = observation
            .hook_work
            .as_ref()
            .and_then(Value::as_str)
            .unwrap_or_else(|| base_for(self.cast.current, &self.pose));
        if let Some(reaction) = self.pet_pokes.resolve(reaction_state, now) {
            return (reaction.id.into(), "poke", None);
        }
        if self
            .work
            .files()
            .hook
            .as_ref()
            .and_then(|h| h.get("errorUntil"))
            .and_then(Value::as_f64)
            .is_some_and(|until| until > now)
        {
            self.clear_token_reward();
            self.clear_toy_burst(now);
            self.clips.cancel(now, &mut |_, _| {});
            return ("error".into(), "hook-error", None);
        }
        if self.immediate_startle_until > now {
            return ("error".into(), "sleep-startle", None);
        }
        if observation.hook_work.is_some() {
            self.clear_token_reward();
            self.clear_toy_burst(now);
            self.clips.cancel(now, &mut |_, _| {});
            let (pose, source) = self.target(now, observation, true);
            return (pose, source, None);
        }
        if let Some(burst) = self.toy_burst.as_ref() {
            if burst.until > now {
                return (burst.action.into(), "toy", Some(burst.token.clone()));
            }
            self.finish_toy(now);
        }
        let clip = self.work.files().hook.as_ref().and_then(|h| {
            Some(HookClip {
                state: h.get("state")?.as_str()?,
                until: h.get("until")?.as_f64()?,
                event_id: h.get("eventId").and_then(Value::as_str),
                updated_at: h.get("updatedAt").and_then(Value::as_f64),
            })
        });
        if let Some(offer) = self.hook_one_shots.resolve(clip.as_ref(), now)
            && offer.state != "idle"
        {
            let candidate = ClipCandidate {
                key: format!("hook:{}", offer.token.as_deref().unwrap_or("undefined")),
                payload: offer.state,
            };
            if let Some(active) =
                self.clips
                    .resolve(Some(candidate), now, false, true, &mut |_, _| {})
            {
                return (
                    active.candidate.payload.clone(),
                    "hook-oneshot",
                    offer.token,
                );
            }
        }
        if self.rewards.immediate_token_pending {
            self.rewards.immediate_token_pending = false;
            let frames = self.skin_frames("eat_tokens");
            #[expect(clippy::cast_precision_loss, reason = "JS frame arithmetic")]
            let duration = frames.paths.len() as f64 * frames.frame_ms + 500.0;
            self.rewards.immediate_token_until = now + 5500.0_f64.max(duration);
        }
        if self.rewards.immediate_token_until > now {
            return ("eat_tokens".into(), "token-reward", None);
        }
        if observation.telemetry_pose.is_some() {
            self.clear_toy_burst(now);
        } else if self.rewards.reset_until > now {
            let pose = self
                .work
                .schedule("reset_hype", now, Work::None, false)
                .to_owned();
            return (pose, "quota-reset", None);
        }
        let (pose, source) = self.target(now, observation, true);
        (pose, source, None)
    }
    fn target(
        &mut self,
        now: f64,
        observation: &WorkObservation,
        commit: bool,
    ) -> (String, &'static str) {
        let (next, source, recovering) =
            if let Some(phase) = observation.hook_work.as_ref().and_then(Value::as_str) {
                (phase.to_owned(), "hook-work", observation.recovering)
            } else if let Some(phase) = observation.telemetry_pose {
                (phase.to_owned(), "telemetry", false)
            } else {
                let routine = routine::evaluate(self.clock.at(now));
                let base = self
                    .idle
                    .resolve(
                        IdleContext {
                            now,
                            activity_at: self.work.files().last_activity,
                            ambient_chatter: self.toy.kind().is_none(),
                            routine: &routine,
                            quota_tier: self.quota_info["tier"].as_str().unwrap_or("normal"),
                        },
                        self.docking.docked,
                        &mut self.rng,
                    )
                    .to_owned();
                (base, "idle", false)
            };
        let work = if source == "idle" || (source == "telemetry" && next == "error") {
            Work::None
        } else {
            Work::Phase(&next)
        };
        let pose = if commit {
            self.work.schedule(&next, now, work, recovering).to_owned()
        } else {
            self.work.peek(&next, now, work, recovering).into_owned()
        };
        (pose, source)
    }
    fn steps(&self, now: f64) -> usize {
        let elapsed = now - self.advanced_at;
        if self.frames.paths.len() <= 1
            || self.frames.frame_ms <= 0.0
            || elapsed < self.frames.frame_ms
        {
            return 0;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "nonnegative elapsed frame count"
        )]
        {
            (elapsed / self.frames.frame_ms).floor().max(1.0) as usize
        }
    }
    fn advance_cursor(&mut self, now: f64, steps: usize, loop_completed: bool) {
        if steps > 0 && self.frames.paths.len() > 1 {
            let elapsed = now - self.advanced_at;
            self.index = self.index.wrapping_add(steps) % self.frames.paths.len();
            self.advanced_at = if elapsed > 1000.0 {
                now
            } else {
                self.advanced_at
                    + (elapsed / self.frames.frame_ms).floor().max(1.0) * self.frames.frame_ms
            };
        } else if loop_completed && self.frames.paths.len() <= 1 {
            self.pose_started_at = now;
        }
    }
    fn change_pose(&mut self, next: String, source: &'static str, now: f64) {
        let previous = self.pose.clone();
        self.pose = next;
        self.current_source = source;
        self.frames = self.skin_frames(&self.pose);
        self.frame_paths = Arc::from(self.frames.paths.clone());
        self.index = 0;
        self.advanced_at = now;
        self.pose_started_at = now;
        if self.config.config["language"] == "ko"
            && source != "manual-hold"
            && source != "token-reward"
            && previous != self.pose
            && self.event_bubble.as_ref().is_some_and(|(bubble, _)| {
                bubble["id"]
                    .as_str()
                    .is_some_and(|id| id != self.pose && id != "sleep-startle")
            })
        {
            self.event_bubble = None;
        }
        if self.config.config["language"] == "ko"
            && source != "manual-hold"
            && source != "token-reward"
        {
            let pose = self.pose.clone();
            self.refresh_bubble(&pose, now, false, false);
        }
    }
    fn observe_loop_hooks(&mut self, now: f64, observation: &WorkObservation) {
        self.consumed_errors.retain(|_, expiry| *expiry > now);
        self.consumed_hooks.retain(|_, expiry| *expiry > now);
        let hook = self.work.files().hook.as_ref();
        let error_until = hook
            .and_then(|h| h.get("errorUntil"))
            .and_then(Value::as_f64);
        if self
            .latched_error
            .as_ref()
            .is_some_and(|l| !l.started && l.expires_at <= now)
            && let Some(latch) = self.latched_error.take()
        {
            self.consumed_errors
                .insert(latch.key, (now + 60_000.0).max(error_until.unwrap_or(0.0)));
        }
        if self
            .latched_hook
            .as_ref()
            .is_some_and(|l| !l.started && l.expires_at <= now)
            && let Some(latch) = self.latched_hook.take()
        {
            self.hook_one_shots.finish(&latch.key);
            self.consumed_hooks.insert(latch.key, now + 60_000.0);
        }
        if let Some(until) = error_until.filter(|until| *until > now) {
            let key = hook
                .and_then(|h| h.get("eventId"))
                .and_then(Value::as_str)
                .filter(|id| !id.is_empty())
                .map_or_else(
                    || format!("err:{}", gc_core::js::number_to_string(until)),
                    str::to_owned,
                );
            if !self.consumed_errors.contains_key(&key)
                && self
                    .latched_error
                    .as_ref()
                    .is_none_or(|l| !l.started && l.key != key)
            {
                self.latched_error = Some(LatchedHook {
                    key,
                    pose: "error".into(),
                    started: false,
                    expires_at: now + 15_000.0,
                });
            }
        }
        if observation.hook_work.is_some() {
            if self.latched_hook.as_ref().is_some_and(|l| !l.started)
                && let Some(latch) = self.latched_hook.take()
            {
                self.hook_one_shots.finish(&latch.key);
                self.consumed_hooks.insert(latch.key, now + 60_000.0);
            }
        } else {
            let clip = hook.and_then(|h| {
                Some(HookClip {
                    state: h.get("state")?.as_str()?,
                    until: h.get("until")?.as_f64()?,
                    event_id: h.get("eventId").and_then(Value::as_str),
                    updated_at: h.get("updatedAt").and_then(Value::as_f64),
                })
            });
            if let Some(offer) = self.hook_one_shots.resolve(clip.as_ref(), now)
                && let Some(token) = offer.token.filter(|token| !token.is_empty())
                && offer.state != "idle"
                && !self.consumed_hooks.contains_key(&token)
                && self
                    .latched_hook
                    .as_ref()
                    .is_none_or(|l| !l.started && l.key != token)
            {
                self.latched_hook = Some(LatchedHook {
                    key: token,
                    pose: offer.state,
                    started: false,
                    expires_at: now + 15_000.0,
                });
            }
        }
    }
    fn finish_loop_source(&mut self, now: f64) {
        if self.current_source == "toy" {
            self.finish_loop_toy(now);
        }
        if self.current_source == "sleep-edge" {
            self.pending_sleep_edge = None;
        }
        if self.current_source == "token-reward"
            && self
                .rewards
                .pending_token_reward
                .is_some_and(|(started, _)| started)
        {
            self.rewards.pending_token_reward = None;
        }
        if self.current_source == "quota-reset"
            && self
                .rewards
                .pending_quota_reset
                .is_some_and(|(started, _)| started)
        {
            self.rewards.pending_quota_reset = None;
        }
        if self.current_source == "sleep-startle" {
            self.pending_startle = None;
        }
        if self.current_source == "poke"
            && let Some(token) = self.current_token.as_deref()
        {
            self.pet_pokes.finish(token);
            if self
                .manual_poke
                .as_ref()
                .is_some_and(|poke| poke.token == token)
            {
                self.manual_poke = None;
            }
        }
        if self.current_source == "hook-oneshot"
            && let Some(token) = self.current_token.as_ref()
        {
            self.hook_one_shots.finish(token);
            self.consumed_hooks.insert(token.clone(), now + 60_000.0);
            self.clips.cancel(now, &mut |_, _| {});
            if self.latched_hook.as_ref().is_some_and(|l| l.key == *token) {
                self.latched_hook = None;
            }
        }
        if self.current_source == "hook-error"
            && self.latched_error.as_ref().is_some_and(|l| l.started)
            && let Some(latch) = self.latched_error.take()
        {
            self.consumed_errors.insert(latch.key, now + 60_000.0);
        }
        if self.current_source == "idle" {
            let key = self.idle.clip_key(&self.pose);
            if key.is_some() {
                self.idle.finish(&self.pose, now, key, &mut self.rng);
            }
        }
    }
    fn preempt_loop_source(&mut self, now: f64) {
        if self.current_source == "quota-reset"
            && self
                .rewards
                .pending_quota_reset
                .is_some_and(|(started, _)| started)
        {
            self.rewards.pending_quota_reset = None;
        }
        if self.current_source == "token-reward"
            && self
                .rewards
                .pending_token_reward
                .is_some_and(|(started, _)| started)
        {
            self.rewards.pending_token_reward = None;
        }
        if self.current_source == "toy" {
            self.finish_loop_toy(now);
        }
        if self.current_source == "sleep-startle" {
            self.pending_startle = None;
        }
        if self.current_source == "poke"
            && let Some(token) = self.current_token.as_deref()
        {
            self.pet_pokes.finish(token);
        }
        if self.current_source == "hook-error"
            && self.latched_error.as_ref().is_some_and(|l| l.started)
            && let Some(latch) = self.latched_error.take()
        {
            self.consumed_errors.insert(latch.key, now + 60_000.0);
        }
        if self.current_source == "hook-oneshot"
            && self.latched_hook.as_ref().is_some_and(|l| l.started)
        {
            if let Some(token) = self.current_token.as_ref() {
                self.hook_one_shots.finish(token);
                self.consumed_hooks.insert(token.clone(), now + 60_000.0);
            }
            self.clips.cancel(now, &mut |_, _| {});
            self.latched_hook = None;
        }
        // Preemption finishes idle even when the boundary already did so.
        if self.current_source == "idle" {
            let key = self.idle.clip_key(&self.pose);
            if key.is_some() {
                self.idle.finish(&self.pose, now, key, &mut self.rng);
            }
        }
    }
    fn complete_loop_and_expire_manual(&mut self, now: f64, completed: bool) {
        if completed {
            if self.current_source == "manual-oneshot"
                && self
                    .manual
                    .shot
                    .as_ref()
                    .is_some_and(|shot| Some(&shot.token) == self.current_token.as_ref())
            {
                self.manual.shot = None;
            }
            self.finish_loop_source(now);
        }
        if self.current_source != "poke"
            && self
                .manual_poke
                .as_ref()
                .is_some_and(|poke| poke.until <= now)
        {
            self.manual_poke = None;
        }
        if self.current_source != "manual-oneshot"
            && self
                .manual
                .shot
                .as_ref()
                .is_some_and(|shot| shot.until <= now)
        {
            self.manual.shot = None;
        }
    }

    fn loop_auto_target(
        &mut self,
        now: f64,
        observation: &WorkObservation,
        commit: bool,
    ) -> (String, &'static str, Option<String>) {
        if let Some(latch) = self.latched_error.as_ref() {
            (latch.pose.clone(), "hook-error", Some(latch.key.clone()))
        } else if self.pending_startle.is_some() {
            ("error".into(), "sleep-startle", None)
        } else if observation.hook_work.is_some() {
            let (pose, source) = self.target(now, observation, commit);
            (pose, source, None)
        } else if let Some(latch) = self.latched_hook.as_ref() {
            (latch.pose.clone(), "hook-oneshot", Some(latch.key.clone()))
        } else if self.rewards.pending_token_reward.is_some() {
            ("eat_tokens".into(), "token-reward", None)
        } else if observation.telemetry_pose.is_none() && self.rewards.pending_quota_reset.is_some()
        {
            ("reset_hype".into(), "quota-reset", None)
        } else {
            let (pose, source) = self.target(now, observation, commit);
            (pose, source, None)
        }
    }

    fn latch_sleep_startle(
        &mut self,
        now: f64,
        observation: &WorkObservation,
        manual: bool,
    ) -> bool {
        if !manual
            && self.latched_error.is_none()
            && self.pending_startle.is_none()
            && self.pose == "sleeping"
            && self.follows_sleep_work(observation)
        {
            self.pending_startle = Some((false, now + 15_000.0));
            return true;
        }
        false
    }

    fn prepare_loop_interactions(&mut self, now: f64, observation: &WorkObservation) {
        self.observe_loop_hooks(now, observation);
        if self
            .rewards
            .pending_quota_reset
            .is_some_and(|(started, expiry)| !started && expiry <= now)
        {
            self.rewards.pending_quota_reset = None;
        }
        if self
            .rewards
            .pending_token_reward
            .is_some_and(|(started, expiry)| {
                !started && (expiry <= now || observation.hook_work.is_some())
            })
        {
            self.rewards.pending_token_reward = None;
        }
        if observation.hook_work.is_some()
            || observation.telemetry_pose.is_some()
            || self.latched_error.is_some()
        {
            self.clear_toy_burst(now);
        }
        if self
            .pending_startle
            .is_some_and(|(started, expiry)| !started && expiry <= now)
        {
            self.pending_startle = None;
        }
    }

    fn expire_waiting_toy(&mut self, now: f64) {
        if self.current_source != "toy"
            && self
                .toy_burst
                .as_ref()
                .is_some_and(|burst| burst.until <= now)
        {
            self.toy_burst = None;
        }
    }

    fn advance_loop(&mut self, now: f64, observation: &WorkObservation, mut force: bool) {
        self.prepare_loop_interactions(now, observation);
        let count = self.frames.paths.len();
        let steps = if self.has_ticked { self.steps(now) } else { 0 };
        let next_index = self.index.saturating_add(steps);
        let completed = self.has_ticked
            && if count > 1 {
                self.index.saturating_add(steps) >= count
            } else {
                count == 0 || now - self.pose_started_at >= self.frames.frame_ms.max(450.0)
            };
        self.complete_loop_and_expire_manual(now, completed);
        self.expire_waiting_toy(now);
        let manual = self.manual_target(observation);
        force |= self.latch_sleep_startle(now, observation, manual.is_some());
        let interrupt_edge = observation.hook_work.is_some()
            || observation.telemetry_pose.is_some()
            || observation.recovering
            || manual.is_some()
            || self.latched_error.is_some()
            || self.latched_hook.is_some()
            || self.pending_startle.is_some()
            || self.rewards.pending_token_reward.is_some()
            || self.rewards.pending_quota_reset.is_some()
            || self.config.config["autoMode"] != true;
        if interrupt_edge
            && self.pending_sleep_edge.take().is_some()
            && self.current_source == "sleep-edge"
        {
            force = true;
        }
        // The sleeping and held-up clips are rest states: leaving them never waits for the loop.
        force |= matches!(self.pose.as_str(), "sleeping" | "dangling");
        let can_commit = !self.has_ticked || completed || force;
        let playing_special = !completed && self.is_loop_special();
        if !playing_special {
            self.apply_active_skin(now);
        }
        let (target, source, token) = if let Some(manual) = manual.as_ref() {
            manual.clone()
        } else {
            self.loop_auto_target(now, observation, can_commit && !playing_special)
        };
        let (target, source, token) = self.sleep_edge_target(
            (target, source, token),
            interrupt_edge,
            now,
            observation,
            false,
        );
        let manual_changed = manual.is_some()
            && (target != self.pose
                || source != self.current_source
                || token
                    .as_ref()
                    .is_some_and(|token| self.current_token.as_ref() != Some(token)));
        let commit = manual_changed || (can_commit && (!playing_special || force));
        self.set_loop_pending(&target, manual.is_none() && !commit);
        let next = if self.is_playable(&target) {
            target
        } else {
            "idle".into()
        };
        let changed = next != self.pose
            || source != self.current_source
            || token
                .as_ref()
                .is_some_and(|token| self.current_token.as_ref() != Some(token));
        if commit && changed {
            if force || manual_changed {
                self.preempt_loop_source(now);
            }
            self.change_pose(next, source, now);
            self.current_token = token;
            if source == "sleep-startle" && self.pending_startle.is_some() {
                self.show_startle_bubble(now);
            }
            if source == "token-reward" {
                self.show_token_reward_bubble(now);
            }
        }
        if commit {
            if self.is_loop_special() {
                self.work.cover();
            }
            self.mark_loop_started(source, now);
        }
        if !(commit && changed) {
            if !self.has_ticked {
                self.advanced_at = now;
                self.pose_started_at = now;
            }
            self.advance_loop_cursor(now, count, next_index, steps, completed);
        }
        self.has_ticked = true;
    }
    fn is_loop_special(&self) -> bool {
        matches!(
            self.current_source,
            "manual-hold"
                | "manual-oneshot"
                | "poke"
                | "toy"
                | "hook-error"
                | "hook-oneshot"
                | "sleep-edge"
                | "sleep-startle"
                | "token-reward"
                | "quota-reset"
        )
    }
    fn set_loop_pending(&mut self, target: &str, enabled: bool) {
        if enabled && target != self.pose {
            if self.pending_pose.as_deref() != Some(target) {
                self.pending_frames = Arc::from(self.skin_frames(target).paths);
                self.pending_pose = Some(target.to_owned());
            }
        } else {
            self.pending_pose = None;
            self.pending_frames = Arc::from([]);
        }
    }
    fn mark_loop_started(&mut self, source: &str, now: f64) {
        if source == "quota-reset"
            && let Some(latch) = self.rewards.pending_quota_reset.as_mut()
        {
            latch.0 = true;
        }
        if source == "token-reward"
            && let Some(latch) = self.rewards.pending_token_reward.as_mut()
        {
            latch.0 = true;
        }
        if source == "sleep-startle"
            && let Some(latch) = self.pending_startle.as_mut()
        {
            latch.0 = true;
        }
        if source == "sleep-edge"
            && let Some(edge) = self.pending_sleep_edge.as_mut()
        {
            edge.started = true;
        }
        if source == "hook-error"
            && let Some(latch) = self.latched_error.as_mut()
        {
            latch.started = true;
        }
        if source == "hook-oneshot"
            && let Some(latch) = self.latched_hook.as_mut()
        {
            latch.started = true;
            let candidate = ClipCandidate {
                key: format!("hook:{}", latch.key),
                payload: latch.pose.clone(),
            };
            self.clips
                .resolve(Some(candidate), now, false, true, &mut |_, _| {});
        }
    }
    fn advance_loop_cursor(
        &mut self,
        now: f64,
        count: usize,
        next_index: usize,
        steps: usize,
        completed: bool,
    ) {
        if steps > 0 && count > 1 {
            self.index = next_index % count;
            #[expect(
                clippy::cast_precision_loss,
                reason = "frame steps follow JS number arithmetic"
            )]
            let elapsed_frames = steps as f64;
            self.advanced_at = if now - self.advanced_at > 1000.0 {
                now
            } else {
                self.advanced_at + elapsed_frames * self.frames.frame_ms
            };
        } else if completed && count <= 1 {
            self.pose_started_at = now;
        }
    }

    fn update_bubbles(
        &mut self,
        now: f64,
        observation: &WorkObservation,
    ) -> Result<Option<Value>, gc_core::js::TypeError> {
        let work_done = is_stop_completion_pose(&self.pose, self.current_source);
        if work_done
            && self
                .pose_bubble
                .as_ref()
                .is_some_and(|bubble| bubble["id"] != self.pose || !self.pose_bubble_work_done)
        {
            self.event_bubble = None;
            self.manual_bubble = None;
        }
        let low = self.quota_info["lowQuota"] == true;
        if !low
            && self
                .event_bubble
                .as_ref()
                .is_some_and(|(bubble, _)| bubble["id"] == "low_quota")
        {
            self.event_bubble = None;
        }
        let language = self.config.config["language"].as_str().unwrap_or("en");
        let alert = if language != "ko" && low {
            self.quota_info["selected"]["id"]
                .as_str()
                .zip(self.quota_info["selected"]["percent"].as_f64())
                .map(|(id, percent)| format!("{id}: {}%", gc_core::js::number_to_string(percent)))
        } else {
            None
        };
        let label = self.quota_info["poolLabel"]
            .as_str()
            .map(|name| l10n::quota_name(language, name))
            .transpose()?;
        let routine = routine::evaluate(self.clock.at(now));
        let hook = self.work.files().hook.as_ref();
        let event = self.bubbles.resolve(
            BubbleContext {
                greeting: GreetingContext {
                    routine: Some(&routine),
                    state: &self.pose,
                    idle_eligible: self.config.config["autoMode"] == true
                        && self.manual.hold.is_none()
                        && self.manual.shot.is_none()
                        && self.manual_poke.is_none()
                        && self.toy_burst.is_none()
                        && matches!(self.pose.as_str(), "idle" | "low_quota"),
                    auto_mode: self.config.config["autoMode"] == true,
                    busy_or_recovering: observation.working || observation.recovering,
                },
                event_id: hook.and_then(|v| v.get("eventId")).and_then(Value::as_str),
                turn_id: hook.and_then(|v| v.get("turnId")).and_then(Value::as_str),
                events: &[],
                quota_alert: alert.as_deref(),
                quota_low: Some(low),
                quota_label: label.as_deref(),
                quota_tier: self.quota_info["tier"].as_str(),
                has_quota_half: self.actions.iter().any(|a| a.id == "quota_half"),
                activity_at: Some(self.work.files().last_activity),
            },
            BubbleOptions {
                now,
                quiet: self.config.config["quietBubbles"] == true,
                enabled: self.config.config["showBubble"] == true,
                ready: self
                    .manual_bubble
                    .as_ref()
                    .is_none_or(|(_, until)| *until <= now),
            },
            &mut self.rng,
            &mut self.greeting,
            &mut |day, scene| self.greeting_claim.claim(day, scene),
        );
        if let Some(event) = event
            && !self.event_bubble.as_ref().is_some_and(|(bubble, until)| {
                *until > now
                    && (bubble["id"] == "sleep-startle"
                        || (bubble["id"] == "eat_tokens" && self.pose == "eat_tokens"))
            })
            && let Some(id) = event.get("id").and_then(Value::as_str)
        {
            let mut bubble = self.resolve_event_bubble(&event, id, now);
            bubble["expiresAt"] = json!(now + 6200.0);
            self.event_bubble = Some((bubble, now + 6200.0));
        }
        Ok(self.finish_bubbles(now, work_done))
    }

    fn resolve_event_bubble(&mut self, event: &Value, id: &str, now: f64) -> Value {
        let mut bubble = if let Some(text) = event
            .get("text")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            let style = self
                .actions
                .iter()
                .find(|a| a.id == id)
                .and_then(|a| a.extra.get("bubbleStyle"))
                .and_then(Value::as_str)
                .unwrap_or("speech");
            let text = if self.config.config["language"] == "ko" {
                format_player_dialogue(
                    text,
                    self.config.config["playerName"].as_str().unwrap_or(""),
                )
            } else {
                text.to_owned()
            };
            json!({"id":id,"text":text,"style":style})
        } else {
            self.bubble(
                id,
                event.get("ambient") == Some(&Value::Bool(true)),
                now,
                is_stop_completion_pose(id, self.current_source),
            )
        };
        if let Some(prefix) = event
            .get("prefix")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            bubble["text"] = json!(format!(
                "[{prefix}] {}",
                bubble["text"].as_str().unwrap_or("")
            ));
        }
        bubble
    }

    fn finish_bubbles(&mut self, now: f64, work_done: bool) -> Option<Value> {
        if self
            .event_bubble
            .as_ref()
            .is_some_and(|(_, until)| *until <= now)
        {
            self.event_bubble = None;
        }
        if self.manual.hold.is_some()
            && self
                .manual_bubble
                .as_ref()
                .is_some_and(|(_, until)| *until <= now)
        {
            self.refresh_grab_bubble(now);
        }
        if self
            .manual_bubble
            .as_ref()
            .is_some_and(|(_, until)| *until <= now)
        {
            self.manual_bubble = None;
        }
        if self.config.config["showBubble"] == true
            && self.config.config["language"] == "ko"
            && self.manual.hold.is_none()
        {
            if self
                .pose_bubble
                .as_ref()
                .is_none_or(|bubble| bubble["id"] != self.pose)
                || self.pose_bubble_work_done != work_done
                || (self.pose == "sleeping"
                    && self.pose_bubble_sleep_variant
                        != Some(l10n::sleep_variant(now, &self.clock)))
            {
                let pose = self.pose.clone();
                self.refresh_bubble(&pose, now, false, work_done);
            } else if self.manual_bubble.is_none()
                && self.event_bubble.is_none()
                && now >= self.pose_refresh_at
            {
                let pose = self.pose.clone();
                self.refresh_bubble(&pose, now, pose == "idle", work_done);
            }
        }
        if self
            .popped_pose
            .as_ref()
            .is_some_and(|(pose, until)| pose != &self.pose || now >= *until)
        {
            self.popped_pose = None;
        }
        if self.config.config["showBubble"] == true {
            self.manual_bubble
                .as_ref()
                .or(self.event_bubble.as_ref())
                .map(|(v, _)| v.clone())
                .or_else(|| {
                    self.popped_pose
                        .is_none()
                        .then(|| self.pose_bubble.clone())
                        .flatten()
                })
        } else {
            None
        }
    }
}

#[cfg(test)]
#[path = "wake_tests.rs"]
mod wake_tests;

#[cfg(test)]
#[path = "variant_tests.rs"]
mod variant_tests;

#[cfg(all(test, feature = "oracle"))]
mod skin_priority_tests {
    use super::{SkinPack, active_skin_id, routine};
    use serde_json::{Value, json};
    use std::collections::BTreeMap;

    fn pack(
        id: &str,
        priority: i64,
        calendar: Option<Value>,
        trigger: Option<Value>,
        period: Option<&str>,
    ) -> SkinPack {
        SkinPack {
            id: id.into(),
            character: super::CharacterId::Gemini,
            name: id.into(),
            names: None,
            actions: Vec::new(),
            auto_trigger: trigger,
            calendar,
            period: period.map(str::to_owned),
            priority,
            files: BTreeMap::new(),
        }
    }

    #[test]
    fn festival_calendar_and_empty_triggers_match_pinned_js() {
        // See priority-probe.mjs: these outputs are generated by the pinned resolver.
        let packs = vec![
            pack(
                "calendar",
                10,
                Some(json!({"start":"01-01","end":"01-02"})),
                None,
                None,
            ),
            pack(
                "fest",
                20,
                None,
                Some(json!({"festivals":["holiday"]})),
                None,
            ),
            pack(
                "blocked",
                99,
                Some(json!({"start":"01-01","end":"01-02"})),
                Some(json!({"festivals":[]})),
                None,
            ),
            pack(
                "empty",
                90,
                None,
                Some(json!({"routineSlots":[]})),
                Some("daytime"),
            ),
            pack("day", 5, None, None, Some("daytime")),
        ];
        let mut r = routine::Routine {
            slot: "daytime",
            is_noon_window: false,
            local_date_key: "2024-01-01".into(),
            festival: Some("holiday"),
            greeting_scene: None,
            greeting_date_key: None,
        };
        assert_eq!(active_skin_id("auto", &r, &packs), "fest");
        r.festival = None;
        assert_eq!(active_skin_id("auto", &r, &packs), "calendar");
        r.local_date_key = "2024-02-01".into();
        assert_eq!(active_skin_id("auto", &r, &packs), "day");
    }

    #[test]
    fn cycle_skin_does_not_touch_activity() -> Result<(), Box<dyn std::error::Error>> {
        use super::{Engine, EngineFilePaths, EngineOptions, LocalClock};
        use crate::random::Mulberry32;
        let root = std::env::temp_dir().join(format!("gc-skin-activity-{}", std::process::id()));
        let plugin = root.join("plugin");
        let catalog = plugin.join("sidecars/gemini_chan/actions.json");
        std::fs::create_dir_all(catalog.parent().ok_or("catalog parent")?)?;
        std::fs::write(&catalog, r#"[{"id":"idle","frames":["idle.png"]}]"#)?;
        let mut engine = Engine::new_with_skin_dir(
            EngineOptions {
                plugin,
                cache: root.join("cache"),
                files: EngineFilePaths {
                    hook: root.join("state.json"),
                    active_conversation: root.join("active.json"),
                    telemetry: root.join("telemetry.json"),
                    quota_snapshot: None,
                    hint: root.join("hint.json"),
                },
                custom_quotes: None,
                config_output: None,
                saved: json!({}),
                options: json!({"skin":"default","language":"en"}),
                environment: json!({}),
                now: 1000.0,
                clock: LocalClock::new(jiff::tz::TimeZone::UTC),
            },
            Mulberry32::new(1),
            None,
        )?;
        let before = engine.work.files().last_activity;
        engine.handle_action("cycle_skin", 2000.0);
        assert_eq!(engine.work.files().last_activity, before);
        engine.handle_action("auto", 3000.0);
        assert_eq!(engine.work.files().last_activity, 3000.0);
        // JS floors an empty frame list to cursor zero, and stores it for the next tick.
        engine.frames.paths.clear();
        engine.index = 10;
        let empty = engine.tick(3000.0, &mut |_, _| false)?;
        assert_eq!(
            (empty.frame_count, empty.frame_index, empty.frame),
            (0, 0, None)
        );
        assert_eq!(engine.index, 0);
        std::fs::remove_dir_all(root)?;
        Ok(())
    }
}

#[cfg(test)]
mod completion_tests {
    use super::is_stop_completion_pose;

    #[test]
    fn work_done_requires_both_completion_pose_and_hook_source() {
        for pose in ["proud", "spin"] {
            assert!(is_stop_completion_pose(pose, "hook-oneshot"));
            for source in ["idle", "hook-work", "telemetry", "manual-oneshot"] {
                assert!(!is_stop_completion_pose(pose, source));
            }
        }
        for pose in ["done", "wave", "idle"] {
            assert!(!is_stop_completion_pose(pose, "hook-oneshot"));
        }
    }
}
