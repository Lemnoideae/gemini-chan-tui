//! Multi-character behavior of the companion engine: model-linked switching, Claude-chan's
//! clips and skins, and duet playback.

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use gc_frames::{
    actions::{ActionDef, base_action_id},
    characters::{CLAUDE_WORK_VARIANTS, CharacterId, claude_media_action, duet_cache_dir},
    manifest::read_manifest,
    resolve::{FrameSource, ResolvedFrames, resolve_cached_clip, resolve_frames_in},
    skins::SkinPack,
};
use serde_json::{Value, json};

use super::{Engine, ManualControl, Tick, snapshot_quotes_in};
use crate::{
    Rng,
    engine::{
        controls,
        files::{self, FingerprintCache},
        work_pipeline::WorkObservation,
    },
    sources::runtime::{ConversationSelection, parallel_duet_pairs, read_active_conversation},
    upstream::{
        character::{
            CharacterMode, ModelObservation, Selection, SelectionReason,
            character_for_conversation, resolve_character,
        },
        idle::SleepEdges,
        pet_pokes::is_petting,
        pose_scheduler::WorkRotation,
        role_duet::{
            DUET_LENGTH_MS, DuetObservation, DuetTracker, Inference, exhausted_families,
            pair_includes, resolve_duet_film,
        },
    },
};

/// The action whose label and quotes a pose uses.
pub(super) fn base_for(character: CharacterId, pose: &str) -> &str {
    let base = character.base_action_id(pose);
    if base == pose {
        base_action_id(pose)
    } else {
        base
    }
}

#[derive(Debug)]
struct Duet {
    scene: &'static str,
    frames: ResolvedFrames,
    paths: Arc<[PathBuf]>,
    started: f64,
    conversation: Option<String>,
    character: CharacterId,
    pair_key: Option<String>,
}

impl Duet {
    fn until(&self) -> f64 {
        self.started + DUET_LENGTH_MS
    }

    /// The frame on screen at `now`; the last one is held until the duet ends.
    fn index(&self, now: f64) -> usize {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a non-negative frame count bounded by the clamp below"
        )]
        let elapsed = ((now - self.started) / self.frames.frame_ms).max(0.0) as usize;
        elapsed.min(self.paths.len().saturating_sub(1))
    }
}

/// Character selection and duet state.
pub(super) struct CharacterState {
    /// The displayed character.
    pub(super) current: CharacterId,
    /// Command-line mode, which takes precedence over the saved one until the user changes it.
    session_mode: Option<CharacterMode>,
    selected: Selection,
    conversation: Option<String>,
    /// Every discovered skin pack; the engine shows the displayed character's.
    pub(super) all_packs: Vec<SkinPack>,
    /// Claude-chan's quote files as read at startup.
    pub(super) claude_quote_bytes: [Option<Box<[u8]>>; 4],
    sessions_fp: FingerprintCache,
    sessions: Value,
    tracker: DuetTracker,
    duet: Option<Duet>,
}

impl CharacterState {
    pub(super) fn new(plugin: &Path, options: &Value, all_packs: Vec<SkinPack>) -> Self {
        Self {
            current: CharacterId::Gemini,
            session_mode: controls::character_mode(options),
            selected: Selection {
                id: CharacterId::Gemini,
                reason: SelectionReason::Fallback,
            },
            conversation: None,
            all_packs,
            claude_quote_bytes: snapshot_quotes_in(&plugin.join("assets/characters/claude")),
            sessions_fp: FingerprintCache::default(),
            sessions: Value::Null,
            tracker: DuetTracker::default(),
            duet: None,
        }
    }

    /// The skin packs of one character.
    pub(super) fn packs_of(&self, character: CharacterId) -> Vec<SkinPack> {
        self.all_packs
            .iter()
            .filter(|pack| pack.character == character)
            .cloned()
            .collect()
    }
}

/// Fill the actions Claude-chan's book has no lines for from the clip that stands in for them.
pub(super) fn fill_claude_states(book: &mut Value, ids: &[String]) {
    for id in ids {
        let empty = book["states"][id].as_array().is_none_or(Vec::is_empty);
        let media = CharacterId::Claude.media_id(id);
        if empty && media != id {
            let lines = book["states"][media].clone();
            book["states"][id] = lines;
        }
    }
}

impl<R: Rng> Engine<R> {
    /// The displayed character.
    #[must_use]
    pub fn character(&self) -> CharacterId {
        self.cast.current
    }

    /// The effective `characterMode`.
    #[must_use]
    pub fn character_mode(&self) -> CharacterMode {
        self.cast
            .session_mode
            .or_else(|| controls::character_mode(&self.config.config))
            .unwrap_or_default()
    }

    /// Catalog actions the displayed character offers in pose menus, in catalog order.
    #[must_use]
    pub fn character_actions(&self) -> Vec<Value> {
        self.actions
            .iter()
            .zip(&self.action_views)
            .filter(|(action, _)| self.cast.current.lists_action(&action.id))
            .map(|(_, view)| view.clone())
            .collect()
    }

    /// Apply and persist a `characterMode`; invalid values change nothing.
    pub fn set_character_mode(&mut self, mode: &str, now: f64) -> Value {
        let Some(mode) = CharacterMode::parse(mode) else {
            return json!({"characterMode":self.character_mode().as_str()});
        };
        self.work.touch(now);
        self.cast.session_mode = None;
        self.config.config["characterMode"] = json!(mode.as_str());
        self.persist_config();
        let default = controls::default_character(&self.config.config);
        // Automatic mode follows the conversation at the next tick.
        if let CharacterMode::Fixed(_) = mode {
            self.cast.selected = resolve_character(mode, default, None);
            if self.cast.selected.id != self.cast.current {
                self.switch_character(self.cast.selected.id, now);
            }
        }
        json!({"characterMode":mode.as_str()})
    }

    /// Cycle `auto` → `gemini` → `claude` and name the new choice in a bubble.
    pub(super) fn cycle_character(&mut self, now: f64) -> Value {
        let next = self.character_mode().next();
        let value = self.set_character_mode(next.as_str(), now);
        let language = self.config.config["language"].as_str().unwrap_or("en");
        let label = match next {
            CharacterMode::Auto => {
                crate::l10n::t(language, "Automatic", &Value::Null).unwrap_or_default()
            }
            CharacterMode::Fixed(id) => id.name().to_owned(),
        };
        let title = crate::l10n::t(language, "Character", &Value::Null).unwrap_or_default();
        self.show_manual_bubble_styled(
            "idle",
            Some(format!("{title}: {label}")),
            Some("speech"),
            now,
            3000.0,
        );
        value
    }

    /// Replace everything that belongs to the displayed character.
    pub(super) fn switch_character(&mut self, next: CharacterId, now: f64) {
        self.cast.current = next;
        self.skin_packs = self.cast.packs_of(next);
        "default".clone_into(&mut self.active_skin);
        self.apply_active_skin(now);
        self.refresh_rotation();
        self.work.cover();
        self.clips.cancel(now, &mut |_, _| {});
        self.clear_token_reward();
        self.clear_toy_burst(now);
        self.manual = ManualControl {
            hold: self.manual.hold.take(),
            sequence: self.manual.sequence,
            shot: None,
            force_transition: true,
        };
        self.manual_poke = None;
        self.pet_pokes.reset();
        self.sleep_edges = SleepEdges::default();
        self.pending_sleep_edge = None;
        self.pending_pose = None;
        self.pending_frames = Arc::from([]);
        self.quote_books.clear();
        self.pickers.clear();
        self.time_quotes.clear();
        self.pose_bubble = None;
        self.event_bubble = None;
        self.manual_bubble = None;
        self.popped_pose = None;
        self.refresh_frames();
    }

    /// Follow the foreground conversation's model.
    pub(super) fn select_character(&mut self, now: f64, context: Option<&Value>) {
        let hook = self.work.files().hook.as_ref();
        let text = |value: Option<&Value>, key: &str| {
            value
                .and_then(|v| v.get(key))
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let conversation =
            match read_active_conversation(&self.file_paths().active_conversation, None, now) {
                ConversationSelection::Id(id) => Some(id),
                ConversationSelection::Empty => None,
                ConversationSelection::Unspecified => {
                    text(hook, "conversationId").or_else(|| text(context, "conversationId"))
                }
            };
        let (context_id, context_model) = (text(context, "conversationId"), text(context, "model"));
        let (hook_id, hook_model) = (text(hook, "conversationId"), text(hook, "modelSlug"));
        let mode = self.character_mode();
        let selected = character_for_conversation(
            mode,
            controls::default_character(&self.config.config),
            ModelObservation {
                conversation_id: context_id.as_deref(),
                model: context_model.as_deref(),
            },
            ModelObservation {
                conversation_id: hook_id.as_deref(),
                model: hook_model.as_deref(),
            },
            conversation.as_deref(),
        );
        // A playing clip of the same conversation finishes before an automatic switch.
        let covered = mode == CharacterMode::Auto
            && self.cast.conversation == conversation
            && self.clips.active().is_some();
        self.cast.selected = selected;
        self.cast.conversation = conversation;
        if selected.id != self.cast.current && !covered {
            self.switch_character(selected.id, now);
        }
    }

    /// Stop or start the duet that covers the sprite.
    pub(super) fn update_duet(&mut self, now: f64, observation: &WorkObservation) {
        let paths = self.file_paths();
        let inferred = read_active_conversation(&paths.active_conversation, None, now)
            == ConversationSelection::Unspecified;
        if files::differs(
            &mut self.cast.sessions_fp,
            Some(&self.work.files().paths().hook),
        ) {
            self.cast.sessions =
                files::read(Some(&self.work.files().paths().hook)).unwrap_or(Value::Null);
        }
        let conversation = self.cast.conversation.clone();
        let character = self.cast.current;
        let eligible = self.presentation().character_visible
            && self.manual.hold.is_none()
            && !matches!(self.pose.as_str(), "error" | "dangling")
            && !is_petting(&self.pose);
        let hook = self.work.files().hook.as_ref();
        let main = hook
            .and_then(|h| h.get("mainConversation"))
            .and_then(Value::as_bool);
        if let Some(duet) = &self.cast.duet {
            let same = duet.conversation == conversation && duet.character == character;
            let inferred_pair = inferred
                && duet
                    .pair_key
                    .as_deref()
                    .zip(conversation.as_deref())
                    .is_some_and(|(key, id)| pair_includes(key, id));
            if !eligible || now >= duet.until() || !(same || inferred_pair) {
                self.cast.duet = None;
            }
        }
        let film =
            |cache: &Path, scene: &str| read_manifest(&duet_cache_dir(cache, scene)).is_some();
        let quota = &self.quota_info;
        let exhausted = (quota["available"] == true && quota["stale"] != true)
            .then(|| quota["pools"].as_array())
            .flatten()
            .map(|pools| exhausted_families(pools, now, &self.clock));
        let next = DuetObservation {
            character,
            mode: self.character_mode(),
            evidence: (character == self.cast.selected.id).then_some(self.cast.selected.reason),
            conversation_id: conversation.clone(),
            child_conversation: main == Some(false),
            parallel: parallel_duet_pairs(&self.cast.sessions, conversation.as_deref(), now),
            inference: Inference {
                conversation: inferred,
                work: inferred && main == Some(true) && observation.hook_work.is_some(),
            },
            exhausted,
            parallel_film: film(&self.cache, "parallel"),
        };
        let playing = self.cast.duet.is_some();
        let Some(event) = self.cast.tracker.observe(next, eligible && !playing, now) else {
            return;
        };
        let (scene, name) = resolve_duet_film(&event, |name| film(&self.cache, name));
        let Some(frames) =
            name.and_then(|name| resolve_cached_clip(&duet_cache_dir(&self.cache, name)))
        else {
            return;
        };
        self.cast.duet = Some(Duet {
            scene: scene.as_str(),
            paths: Arc::from(frames.paths.clone()),
            frames,
            started: now,
            conversation,
            character,
            pair_key: event.pair_key,
        });
    }

    /// Show the duet's frames in place of the pose, which keeps playing underneath.
    pub(super) fn cover_with_duet(&self, now: f64, tick: &mut Tick) {
        let Some(duet) = &self.cast.duet else {
            return;
        };
        let index = duet.index(now);
        let snapshot = &mut tick.snapshot;
        snapshot.pose_layout = json!({"align":"center","clipRightRatio":0.0,
            "srcWidth":duet.frames.width,"srcHeight":duet.frames.height,
            "scale":self.config.config["scale"]});
        snapshot.frame_path = duet.paths.get(index).cloned();
        snapshot.frame_paths = Arc::clone(&duet.paths);
        snapshot.frame_index = index;
        snapshot.frame_count = duet.paths.len();
        tick.frame.clone_from(&snapshot.frame_path);
        tick.frame_index = index;
        tick.frame_count = duet.paths.len();
    }

    /// The next duet frame or its end.
    pub(super) fn offer_duet_deadline(&self, offer: &mut impl FnMut(f64)) {
        if let Some(duet) = &self.cast.duet {
            let index = duet.index(self.last_tick_at);
            if index + 1 < duet.paths.len() {
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "frame duration follows JS number arithmetic"
                )]
                offer(duet.started + (index + 1) as f64 * duet.frames.frame_ms);
            }
            offer(duet.until());
        }
    }

    pub(super) fn character_snapshot(&self) -> Value {
        json!({"id":self.cast.current.id(),"mode":self.character_mode().as_str(),
            "name":self.cast.current.name(),"duet":self.cast.duet.as_ref().map(|d| d.scene)})
    }

    /// Claude-chan's frames for a pose: her variation clip if extracted, else the clip
    /// standing in for the action.
    pub(super) fn claude_frames(&self, pose: &str, skin: Option<&SkinPack>) -> ResolvedFrames {
        let claude = CharacterId::Claude;
        let media = claude.media_id(pose);
        let parent = claude.base_action_id(media);
        let states = claude.asset_dir(&self.plugin).join("states");
        let cache = claude.cache_dir(&self.cache);
        let resolve =
            |action: &ActionDef| resolve_frames_in(Some(action), &states, Some(&cache), skin);
        if media != parent && skin.is_none_or(|pack| pack.action(parent).is_none()) {
            let frames = resolve(&claude_media_action(media));
            if frames.source == FrameSource::WebmCache {
                return frames;
            }
        }
        resolve(&claude_media_action(parent))
    }

    /// Claude-chan's variation pools from the clips the plugin and the active skin can show.
    pub(super) fn claude_rotation(&self) -> WorkRotation {
        let claude = CharacterId::Claude;
        let videos = claude.asset_dir(&self.plugin).join("videos");
        let video = |id: &str| {
            let path = videos.join(format!("{id}.webm"));
            path.exists().then(|| path.to_string_lossy().into_owned())
        };
        let skin = self
            .skin_packs
            .iter()
            .find(|pack| pack.id == self.active_skin);
        let cache = claude.cache_dir(&self.cache);
        let has_cache = |id: &str| read_manifest(&cache.join(id)).is_some();
        let base = self.actions.iter().map(|action| {
            let media = claude.media_id(&action.id);
            (
                action.id.clone(),
                video(media).unwrap_or_else(|| media.to_owned()),
            )
        });
        // An uncached variation would replace the parent's extracted clip with static frames.
        let variants = CLAUDE_WORK_VARIANTS.iter().filter_map(|(id, parent)| {
            (skin.is_none_or(|pack| pack.action(parent).is_none())
                && (has_cache(id) || !has_cache(parent)))
            .then(|| video(id))
            .flatten()
            .map(|media| ((*id).to_owned(), media))
        });
        WorkRotation::for_character(claude, base.chain(variants))
    }

    /// Outside Korean the poke controller's lines are Gemini-chan's; use Claude-chan's book.
    pub(super) fn claude_poke_text(&mut self, result: &mut Value, state: &str, now: f64) {
        let language = self.config.config["language"]
            .as_str()
            .unwrap_or("en")
            .to_owned();
        let id = result["id"].as_str().unwrap_or_default().to_owned();
        if self.cast.current != CharacterId::Claude || language == "ko" || is_petting(&id) {
            return;
        }
        let text = if let Some(reason) = result["reason"].as_str() {
            self.reload_quotes();
            self.ensure_quote_book(&language);
            self.quote_books[&language]["pout"][reason]
                .as_str()
                .map(str::to_owned)
        } else {
            Some(self.quote(state, false, now, false))
        };
        if let Some(text) = text {
            result["text"] = json!(text);
        }
    }
}
