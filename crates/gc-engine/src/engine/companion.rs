//! Provisional immediate-mode companion engine. This is not the full F2 lifecycle.
use super::{
    config::{InitialConfig, initial_config},
    fast_scheduler::{FastSchedulerConfig, Work},
    files::{EngineFilePaths, EngineFiles},
    work_pipeline::{WorkObservation, WorkPipeline},
};
use crate::{
    Rng,
    clock::LocalClock,
    l10n::{self, player_name::format_player_dialogue},
    upstream::{
        bubbles::{BubbleContext, BubbleOptions, DailyGreeting, EventBubbles, GreetingContext},
        idle_cycle::{IdleAction, IdleContext, IdleCycle},
        quotes::{self, QuotePicker},
        routine,
    },
};
use gc_frames::{
    actions::{ActionDef, load_actions},
    resolve::{ResolvedFrames, resolve_action_frames},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

/// Explicit inputs to the provisional immediate-mode engine.
pub struct EngineOptions {
    /// Plugin directory holding the action catalog.
    pub plugin: PathBuf,
    /// Extracted frame cache.
    pub cache: PathBuf,
    /// Runtime files; supply synthetic paths in deterministic tests.
    pub files: EngineFilePaths,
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
/// Output subset implemented by this provisional engine.
#[derive(Debug)]
pub struct Tick {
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
    /// Pending pose (not used by immediate mode).
    pub pending_pose: Option<String>,
}
/// Immediate-mode lifecycle, incomplete outside ordinary idle and work paths.
pub struct Engine<R: Rng> {
    /// Resolved configuration.
    pub config: InitialConfig,
    actions: Vec<ActionDef>,
    plugin: PathBuf,
    cache: PathBuf,
    work: WorkPipeline,
    idle: IdleCycle,
    clock: LocalClock,
    /// Shared engine random source.
    pub rng: R,
    pose: String,
    frames: ResolvedFrames,
    index: usize,
    advanced_at: f64,
    quote_book: Value,
    picker: QuotePicker,
    time_quotes: HashMap<String, String>,
    pose_bubble: Option<Value>,
    pose_refresh_at: f64,
    event_bubble: Option<(Value, f64)>,
    bubbles: EventBubbles,
    greeting: DailyGreeting,
}
fn resolve(actions: &[ActionDef], pose: &str, plugin: &Path, cache: &Path) -> ResolvedFrames {
    resolve_action_frames(
        actions.iter().find(|a| a.id == pose),
        plugin,
        Some(cache),
        None,
    )
}
impl<R: Rng> Engine<R> {
    /// Initialize catalog, configuration, input readers and first frame.
    ///
    /// # Errors
    /// Returns an error if the catalog is unavailable or requested mode is unsupported.
    pub fn new(input: EngineOptions, rng: R) -> Result<Self, Box<dyn std::error::Error>> {
        let actions = load_actions(&input.plugin)?;
        let ids: Vec<_> = actions.iter().map(|a| a.id.clone()).collect();
        let config = initial_config(&input.saved, &input.options, &input.environment, &ids);
        if config.config["transitionMode"] != "immediate"
            || config.config["autoMode"] != true
            || config.config["language"] != "ko"
            || config.config["skin"] != "default"
        {
            return Err(
                "provisional engine supports only immediate auto mode, Korean, and default skin"
                    .into(),
            );
        }
        let ambient: Vec<_> = actions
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
            .collect();
        let frames = resolve(&actions, "idle", &input.plugin, &input.cache);
        let quote_book = quotes::merge_quotes(&ids, l10n::korean_quotes(), &Value::Null);
        let mut engine = Self {
            config,
            actions,
            plugin: input.plugin,
            cache: input.cache,
            work: WorkPipeline::new(input.files, input.now, FastSchedulerConfig::default()),
            idle: IdleCycle::new(&ambient),
            clock: input.clock,
            rng,
            pose: "idle".into(),
            frames,
            index: 0,
            advanced_at: input.now,
            quote_book,
            picker: QuotePicker::default(),
            time_quotes: HashMap::new(),
            pose_bubble: None,
            pose_refresh_at: 0.0,
            event_bubble: None,
            bubbles: EventBubbles::default(),
            greeting: DailyGreeting::default(),
        };
        engine.refresh_bubble("idle", input.now, false);
        Ok(engine)
    }
    fn quote(&mut self, id: &str, ambient: bool, now: f64) -> String {
        if id == "idle" && self.rng.next_f64() < 0.4 {
            let slot = l10n::idle_time_slot(now, &self.clock);
            let key = format!("idle:{slot}");
            if let Some(pool) = l10n::korean_quotes()
                .get("idleByTime")
                .and_then(|v| v.get(slot))
                .and_then(Value::as_array)
            {
                let all: Vec<_> = pool.iter().filter_map(Value::as_str).collect();
                let available: Vec<_> = all
                    .iter()
                    .copied()
                    .filter(|s| self.time_quotes.get(&key).is_none_or(|v| v != s))
                    .collect();
                let choices = if available.is_empty() {
                    &all
                } else {
                    &available
                };
                if !choices.is_empty() {
                    #[expect(
                        clippy::cast_possible_truncation,
                        clippy::cast_sign_loss,
                        clippy::cast_precision_loss,
                        reason = "random index follows JS"
                    )]
                    let i = (self.rng.next_f64() * choices.len() as f64).floor() as usize;
                    let text = choices[i].to_owned();
                    self.time_quotes.insert(key, text.clone());
                    return format_player_dialogue(
                        &text,
                        self.config.config["playerName"].as_str().unwrap_or(""),
                    );
                }
            }
        }
        let line = self
            .picker
            .pick(id, ambient, &self.quote_book, &mut self.rng)
            .ok()
            .flatten()
            .filter(gc_core::js::truthy)
            .or_else(|| {
                self.picker
                    .pick("idle", true, &self.quote_book, &mut self.rng)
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
    fn bubble(&mut self, id: &str, ambient: bool, now: f64) -> Value {
        let text = self.quote(id, ambient, now);
        let style = self
            .actions
            .iter()
            .find(|a| a.id == id)
            .and_then(|a| a.extra.get("bubbleStyle"))
            .and_then(Value::as_str)
            .unwrap_or("speech");
        json!({"id":id,"text":text,"style":style})
    }
    fn refresh_bubble(&mut self, pose: &str, now: f64, ambient: bool) {
        self.pose_bubble = Some(self.bubble(pose, ambient, now));
        self.pose_refresh_at = now + 12_000.0 + (self.rng.next_f64() * 6001.0).floor();
    }
    /// Refresh files, evaluate background on fresh data, schedule and advance frames.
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
        let observation = self.work.refresh(now, background)?;
        let hook = observation.hook_work.as_ref().and_then(Value::as_str);
        let next = if let Some(phase) = hook {
            self.work
                .schedule(phase, now, Work::Phase(phase), observation.recovering)
                .to_owned()
        } else if let Some(phase) = observation.telemetry_pose {
            self.work
                .schedule(
                    phase,
                    now,
                    if phase == "error" {
                        Work::None
                    } else {
                        Work::Phase(phase)
                    },
                    false,
                )
                .to_owned()
        } else {
            let routine = routine::evaluate(self.clock.at(now));
            let base = self.idle.resolve(
                IdleContext {
                    now,
                    activity_at: self.work.files().last_activity,
                    ambient_chatter: true,
                    low_quota: false,
                    routine: &routine,
                    quota_tier: "normal",
                },
                &mut self.rng,
            );
            self.work.schedule(base, now, Work::None, false).to_owned()
        };
        let next = if self.actions.iter().any(|a| a.id == next) {
            next
        } else {
            "idle".into()
        };
        if next != self.pose {
            self.pose = next;
            self.frames = resolve(&self.actions, &self.pose, &self.plugin, &self.cache);
            self.index = 0;
            self.advanced_at = now;
            if self.event_bubble.as_ref().is_some_and(|(bubble, _)| {
                bubble["id"]
                    .as_str()
                    .is_some_and(|id| id != self.pose && id != "sleep-startle")
            }) {
                self.event_bubble = None;
            }
            let pose = self.pose.clone();
            self.refresh_bubble(&pose, now, false);
        } else if self.frames.paths.len() > 1
            && now - self.advanced_at >= self.frames.frame_ms
            && self.frames.frame_ms > 0.0
        {
            let elapsed = now - self.advanced_at;
            let steps_float = (elapsed / self.frames.frame_ms).floor().max(1.0);
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "nonnegative elapsed frame count"
            )]
            let steps = steps_float as usize;
            self.index = self.index.wrapping_add(steps) % self.frames.paths.len();
            self.advanced_at = if elapsed > 1000.0 {
                now
            } else {
                self.advanced_at + steps_float * self.frames.frame_ms
            };
        }
        let bubble = self.update_bubbles(now, &observation);
        Ok(Tick {
            at: now,
            pose: self.pose.clone(),
            working: observation.working,
            active_work_category: observation.category,
            frame: self.frames.paths.get(self.index).cloned(),
            frame_index: self.index,
            frame_count: self.frames.paths.len(),
            bubble,
            pending_pose: None,
        })
    }
    fn update_bubbles(&mut self, now: f64, observation: &WorkObservation) -> Option<Value> {
        let routine = routine::evaluate(self.clock.at(now));
        let hook = self.work.files().hook.as_ref();
        let event = self.bubbles.resolve(
            BubbleContext {
                greeting: GreetingContext {
                    routine: Some(&routine),
                    state: &self.pose,
                    idle_eligible: matches!(self.pose.as_str(), "idle" | "low_quota"),
                    auto_mode: true,
                    busy_or_recovering: observation.working || observation.recovering,
                },
                event_id: hook.and_then(|v| v.get("eventId")).and_then(Value::as_str),
                turn_id: hook.and_then(|v| v.get("turnId")).and_then(Value::as_str),
                events: &[],
                quota_alert: None,
                quota_low: Some(false),
                quota_label: None,
                quota_tier: None,
                has_quota_half: self.actions.iter().any(|a| a.id == "quota_half"),
                activity_at: Some(self.work.files().last_activity),
            },
            BubbleOptions {
                now,
                quiet: self.config.config["quietBubbles"] == true,
                enabled: self.config.config["showBubble"] == true,
                ready: true,
            },
            &mut self.rng,
            &mut self.greeting,
            &mut |_, _| false,
        );
        if let Some(event) = event
            && let Some(id) = event.get("id").and_then(Value::as_str)
        {
            let bubble = self.bubble(id, event.get("ambient") == Some(&Value::Bool(true)), now);
            self.event_bubble = Some((bubble, now + 6200.0));
        }
        if self
            .event_bubble
            .as_ref()
            .is_some_and(|(_, until)| *until <= now)
        {
            self.event_bubble = None;
        }
        if self.event_bubble.is_none() && now >= self.pose_refresh_at {
            let pose = self.pose.clone();
            self.refresh_bubble(&pose, now, pose == "idle");
        }
        if self.config.config["showBubble"] == true {
            self.event_bubble
                .as_ref()
                .map(|(v, _)| v.clone())
                .or_else(|| self.pose_bubble.clone())
        } else {
            None
        }
    }
}
