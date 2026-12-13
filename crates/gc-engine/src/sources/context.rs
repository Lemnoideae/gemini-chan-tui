//! Host context source helpers.
pub mod counts;
pub mod files;
pub mod ledger;
pub mod metadata;
pub mod model;
pub mod reader;
pub mod selection;
pub mod source;
pub mod summary;
pub mod transcript;
use serde_json::{Value, json};

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
fn safe_integer(value: &Value) -> Option<i64> {
    let number = value.as_f64()?;
    if number.is_finite() && number.fract() == 0.0 && number.abs() <= MAX_SAFE_INTEGER {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "safe integer range checked above"
        )]
        return Some(number as i64);
    }
    None
}
/// Tracks compaction events for a single active conversation.
#[derive(Debug, Default)]
pub struct CompactionTracker {
    previous: Option<Previous>,
}
#[derive(Debug)]
struct Previous {
    id: String,
    count: i64,
    saved: i64,
}
impl CompactionTracker {
    /// Observe a context summary and return an event only when its compaction count increases.
    ///
    /// Conversation IDs are constrained to nonempty strings produced by the host.
    pub fn observe(&mut self, context: Option<&Value>) -> Option<Value> {
        let current = context.and_then(|context| {
            let id = context
                .get("conversationId")?
                .as_str()
                .filter(|id| !id.is_empty())?;
            let available = context.get("available").is_some_and(gc_core::js::truthy);
            let is_empty = context.get("isEmpty").is_some_and(gc_core::js::truthy);
            if !available && !is_empty {
                return None;
            }
            let count = safe_integer(context.get("compactionCount")?)?;
            let saved = context
                .get("compactionSavedTokens")
                .and_then(safe_integer)
                .filter(|value| *value > 0)
                .unwrap_or(0);
            Some(Previous {
                id: id.to_owned(),
                count,
                saved,
            })
        });
        let previous = std::mem::replace(&mut self.previous, current);
        let (Some(previous), Some(current)) = (previous, self.previous.as_ref()) else {
            return None;
        };
        (previous.id==current.id && current.count>previous.count).then(||json!({"id":current.id,"count":current.count,"savedTokens":(current.saved-previous.saved).max(0)}))
    }
}
