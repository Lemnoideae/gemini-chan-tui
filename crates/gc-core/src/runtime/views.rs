//! Read-only typed projections; raw values and unknown properties remain untouched.
use serde_json::{Map, Value};

macro_rules! view {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(Debug, Clone, Copy)]
        pub struct $name<'a> {
            raw: &'a Value,
        }
        impl<'a> $name<'a> {
            /// Wraps a raw JSON value, without normalizing it.
            #[must_use]
            pub fn new(raw: &'a Value) -> Self {
                Self { raw }
            }
            /// Returns the original unmodified JSON value.
            #[must_use]
            pub fn raw(&self) -> &'a Value {
                self.raw
            }
        }
    };
}
macro_rules! getter {
    ($method:ident, $key:literal, str) => { #[doc = concat!("Returns `", $key, "` when it is a string.")] #[must_use] pub fn $method(&self) -> Option<&'a str> { self.raw.get($key)?.as_str() } };
    ($method:ident, $key:literal, num) => { #[doc = concat!("Returns `", $key, "` when it is a number.")] #[must_use] pub fn $method(&self) -> Option<f64> { self.raw.get($key)?.as_f64() } };
    ($method:ident, $key:literal, bool) => { #[doc = concat!("Returns `", $key, "` when it is a boolean.")] #[must_use] pub fn $method(&self) -> Option<bool> { self.raw.get($key)?.as_bool() } };
    ($method:ident, $key:literal, obj) => { #[doc = concat!("Returns `", $key, "` when it is an object; nested content remains raw.")] #[must_use] pub fn $method(&self) -> Option<&'a Map<String,Value>> { self.raw.get($key)?.as_object() } };
    ($method:ident, $key:literal, array) => { #[doc = concat!("Returns `", $key, "` when it is an array of strings.")] #[must_use] pub fn $method(&self) -> Option<&'a [Value]> {let a=self.raw.get($key)?.as_array()?; a.iter().all(Value::is_string).then_some(a)} };
    ($method:ident, $key:literal, nullable_str) => { #[doc = concat!("Returns `", $key, "` when it is null or a string.")] #[must_use] pub fn $method(&self) -> Option<&'a Value> {self.raw.get($key).filter(|v| v.is_null() || v.is_string())} };
    ($method:ident, $key:literal, nullable_num) => { #[doc = concat!("Returns `", $key, "` when it is null or numeric.")] #[must_use] pub fn $method(&self) -> Option<&'a Value> {self.raw.get($key).filter(|v| v.is_null() || v.is_number())} };
    ($method:ident, $key:literal, nullable_pos) => { #[doc = concat!("Returns `", $key, "` if null or a position with numeric margins.")] #[must_use] pub fn $method(&self) -> Option<&'a Value> {self.raw.get($key).filter(|v| v.is_null() || (v.is_object() && v.get("marginX").is_some_and(Value::is_number) && v.get("marginY").is_some_and(Value::is_number)))} };
    ($method:ident, $key:literal, nullable_obj) => { #[doc = concat!("Returns `", $key, "` when it is null or an object; nested content remains raw.")] #[must_use] pub fn $method(&self) -> Option<&'a Value> {self.raw.get($key).filter(|v| v.is_null() || v.is_object())} };
    ($method:ident, $key:literal, enum [$($value:literal),+]) => { #[doc = concat!("Returns `", $key, "` when it matches its string union.")] #[must_use] pub fn $method(&self) -> Option<&'a str> {self.raw.get($key)?.as_str().filter(|s| [$($value),+].contains(s))} };
}
view!(TuiConfigView, "Typed view of TUI configuration.");
impl<'a> TuiConfigView<'a> {
    getter!(skin, "skin", str);
    getter!(config_version, "configVersion", num);
    getter!(renderer,"renderer",enum ["kitty","halfblock"]);
    getter!(scale,"scale",enum ["auto","1x","2x","3x","4x","5x","6x"]);
    getter!(language,"language",enum ["ko","en","ja","zh","zh-TW"]);
    getter!(player_name, "playerName", str);
    getter!(pet_count, "petCount", num);
    getter!(show_bubble, "showBubble", bool);
    getter!(quiet_bubbles, "quietBubbles", bool);
    getter!(auto_mode, "autoMode", bool);
    getter!(pinned, "pinned", nullable_str);
    getter!(quota_selection, "quotaSelection", nullable_str);
    getter!(transition_mode,"transitionMode",enum ["loop-end","immediate"]);
}
view!(OverlayConfigView, "Typed view of overlay configuration.");
impl<'a> OverlayConfigView<'a> {
    getter!(ctx_pos, "ctxPos", nullable_pos);
    getter!(quota_pos, "quotaPos", nullable_pos);
    getter!(ctx_readout,"ctxReadout",enum ["percent","tokens"]);
    getter!(ctx_ring_display,"ctxRingDisplay",enum ["always","click","hidden"]);
    getter!(quota_ring_display,"quotaRingDisplay",enum ["always","click","hidden"]);
    getter!(layer,"layer",enum ["top","overlay"]);
    getter!(anchor,"anchor",enum ["bottom-right","bottom-left","top-right","top-left"]);
    getter!(margin_x, "marginX", num);
    getter!(margin_y, "marginY", num);
    getter!(scale, "scale", num);
    getter!(size, "size", num);
    getter!(show_character, "showCharacter", bool);
    getter!(show_bubble, "showBubble", bool);
    getter!(show_ctx, "showCtx", bool);
    getter!(show_quota, "showQuota", bool);
    getter!(always_show, "alwaysShow", bool);
    getter!(shadow,"shadow",enum ["off","soft","medium","strong"]);
    getter!(frame_quality,"frameQuality",enum ["standard","hq"]);
    getter!(monitor, "monitor", nullable_str);
}
view!(HookHintView, "Typed view of the hook-hint file.");
impl<'a> HookHintView<'a> {
    getter!(version, "version", num);
    getter!(active_conversation_id, "activeConversationId", str);
    getter!(updated_at, "updatedAt", num);
    getter!(conversations, "conversations", obj);
}
view!(TelemetryView, "Typed view of CLI telemetry.");
impl<'a> TelemetryView<'a> {
    getter!(updated_at, "updatedAt", num);
    getter!(conversation_id, "conversation_id", str);
    getter!(session_id, "session_id", str);
    getter!(agent_state, "agent_state", str);
    getter!(terminal_width, "terminal_width", num);
    getter!(model, "model", obj);
    getter!(context_window, "context_window", obj);
    getter!(quota, "quota", obj);
}
view!(HookStateView, "Typed view of upstream hook state.");
impl<'a> HookStateView<'a> {
    getter!(latest_conversation_id, "latestConversationId", str);
    getter!(sessions, "sessions", obj);
}
view!(
    QuotaSnapshotView,
    "Typed view of an upstream quota snapshot."
);
impl<'a> QuotaSnapshotView<'a> {
    getter!(quota, "quota", nullable_obj);
    getter!(quota_updated_at, "quotaUpdatedAt", nullable_num);
    getter!(updated_at, "updatedAt", num);
}
view!(CustomQuotesView, "Typed view of custom quotes.");
impl<'a> CustomQuotesView<'a> {
    getter!(states, "states", obj);
    getter!(ambient, "ambient", array);
    getter!(languages, "languages", obj);
}
view!(
    RoutineGreetingsView,
    "Typed view of surface greeting records."
);
impl<'a> RoutineGreetingsView<'a> {
    getter!(desktop, "desktop", obj);
    getter!(sidecar, "sidecar", obj);
}
