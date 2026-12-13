//! Context and model arbitration used by a companion tick.
use super::{selection::fallback_context, telemetry::parse_context};
use crate::{
    l10n,
    sources::{
        ContextSource,
        context::{
            reader::DatabaseReader,
            source::{ContextRequest, HostContextSource},
        },
        runtime::ConversationSelection,
    },
};
use serde_json::Value;
/// Tick context and display model, resolved in the original source order.
#[derive(Debug, Clone, PartialEq)]
pub struct ContextView {
    /// Telemetry context if present, otherwise the available fallback context.
    pub context: Option<Value>,
    /// Fallback context, only read when the telemetry parser returns no context.
    pub fallback: Option<Value>,
    /// Model display name, preferring telemetry model fields.
    pub model_name: String,
}
/// Context resolver injected into the companion engine.
pub trait ContextResolver {
    /// Resolve a tick's context without performing work outside the source's configured scope.
    ///
    /// # Errors
    /// Returns a localization error when the model label cannot be formatted.
    fn resolve(
        &mut self,
        hook: Option<&Value>,
        telemetry: Option<&Value>,
        now: f64,
        language: &str,
    ) -> Result<ContextView, gc_core::js::TypeError>;
}
impl<D: DatabaseReader> ContextResolver for HostContextSource<D> {
    fn resolve(
        &mut self,
        hook: Option<&Value>,
        telemetry: Option<&Value>,
        now: f64,
        language: &str,
    ) -> Result<ContextView, gc_core::js::TypeError> {
        resolve_context(self, hook, telemetry, now, language)
    }
}
fn truthy_string(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|s| !s.is_empty())
}
/// Resolve the companion context and model label, avoiding all host context I/O when
/// telemetry has a context-window object, even if its result is unavailable or stale.
///
/// The production source must use `NoDatabase` per decision-3; other readers may be
/// injected for deterministic tests. Non-string producer identifiers are ignored safely.
///
/// # Errors
/// Returns a localization error if the default-model label cannot be formatted.
pub fn resolve_context<D: DatabaseReader>(
    source: &mut HostContextSource<D>,
    hook: Option<&Value>,
    telemetry: Option<&Value>,
    now: f64,
    language: &str,
) -> Result<ContextView, gc_core::js::TypeError> {
    let telemetry_context = telemetry.and_then(parse_context);
    let fallback = if telemetry_context.is_none() {
        let id = truthy_string(hook.and_then(|h| h.get("conversationId")))
            .or_else(|| truthy_string(telemetry.and_then(|t| t.get("conversation_id"))))
            .or_else(|| truthy_string(telemetry.and_then(|t| t.get("session_id"))));
        source.set_request(ContextRequest {
            conversation: id.map_or(ConversationSelection::Unspecified, |s| {
                ConversationSelection::Id(s.to_owned())
            }),
            hook: hook.cloned(),
            app_data: None,
        });
        let summary = source.read(now);
        let selected = source
            .last_target()
            .and_then(|target| match &target.conversation {
                ConversationSelection::Id(id) => Some(Value::String(id.clone())),
                _ => None,
            });
        fallback_context(summary.as_ref(), selected.as_ref())
    } else {
        None
    };
    let model = telemetry.and_then(|t| t.get("model"));
    let label = truthy_string(model.and_then(|m| m.get("display_name")))
        .or_else(|| truthy_string(model.and_then(|m| m.get("id"))))
        .or_else(|| truthy_string(fallback.as_ref().and_then(|c| c.get("modelName"))));
    let model_name = match label {
        Some(value) => value.to_owned(),
        None => l10n::t(language, "Default model", &Value::Null)?,
    };
    Ok(ContextView {
        context: telemetry_context.or_else(|| fallback.clone()),
        fallback,
        model_name,
    })
}
