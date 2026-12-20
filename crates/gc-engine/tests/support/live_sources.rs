//! Engine-owned source integration tests.
use super::{Value, json, put_hook, setup_mode};
use gc_engine::sources::{BackgroundTaskSource, PresenceSource};
use std::{cell::RefCell, rc::Rc};

type Error = Box<dyn std::error::Error>;
struct Presence(Rc<RefCell<bool>>);
impl PresenceSource for Presence {
    fn is_present(&mut self, _: f64, _: Option<&Value>, _: Option<&Value>) -> bool {
        *self.0.borrow()
    }
}
type BackgroundCalls = Rc<RefCell<Vec<(Option<Value>, bool)>>>;
struct Background(BackgroundCalls);
impl BackgroundTaskSource for Background {
    fn is_active(&mut self, hint: Option<&Value>, present: bool, _: f64) -> bool {
        self.0.borrow_mut().push((hint.cloned(), present));
        present && hint.is_some_and(|v| v["backgroundTasksActive"] == true)
    }
}
#[test]
fn owned_sources_receive_fresh_hint_and_presence() -> Result<(), Error> {
    let now = 1_780_315_200_000.0;
    let (root, paths, mut engine) = setup_mode("owned-sources", now, false, "immediate")?;
    let present = Rc::new(RefCell::new(false));
    let calls = Rc::new(RefCell::new(Vec::new()));
    engine.set_presence_source(Presence(Rc::clone(&present)));
    engine.set_background_source(Background(Rc::clone(&calls)));
    put_hook(
        &root,
        &paths.hook,
        &json!({"value":{"event":"PreToolUse","state":"coding"}}),
        now,
    )?;
    std::fs::write(&paths.hint, json!({"activeConversationId":"conv","conversations":{"conv":{"updatedAt":now,"backgroundTasksActive":true}}}).to_string())?;
    engine.tick_sources(now)?;
    assert!(!engine.presentation().antigravity_running);
    engine.handle_action("toggle_visibility", now + 1.0);
    engine.handle_action("toggle_visibility", now + 1.0);
    assert_eq!(engine.presentation().visibility_override, "hidden");
    *present.borrow_mut() = true;
    let tick = engine.tick_sources(now + 2.0)?;
    assert_eq!(engine.presentation().visibility_override, "auto");
    assert_eq!(tick.active_work_category, Some(json!("background-tasks")));
    assert_eq!(
        calls
            .borrow()
            .last()
            .and_then(|(hint, _)| hint.as_ref())
            .map(|hint| &hint["backgroundTasksActive"]),
        Some(&json!(true))
    );
    assert!(calls.borrow().last().is_some_and(|(_, p)| *p));
    std::fs::remove_dir_all(root)?;
    Ok(())
}
