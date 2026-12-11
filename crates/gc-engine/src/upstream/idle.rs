//! Stateful idle-controller components from the pinned upstream plugin.
use super::routine::{self, Routine};

/// Tracks base poses to offer a sleep transition only once per edge.
#[derive(Debug, Default)]
pub struct SleepEdges {
    previous: Option<String>,
}
impl SleepEdges {
    /// Advance the base state and return an eligible transition action ID.
    #[must_use]
    pub fn resolve<'a>(
        &mut self,
        state: &str,
        eligible: bool,
        routine: &Routine,
        has_active_work: bool,
        available_action_ids: &'a [String],
    ) -> Option<&'a str> {
        let result = if eligible {
            self.previous.as_deref().and_then(|previous| {
                routine::sleep_edge(
                    previous,
                    state,
                    routine,
                    has_active_work,
                    available_action_ids,
                )
            })
        } else {
            None
        };
        self.previous = eligible.then(|| state.to_owned());
        result
    }
}
