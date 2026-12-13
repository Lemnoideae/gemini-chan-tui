//! Decision-3: telemetry wins and a missing SQLite backend is safe.
use gc_engine::{
    engine::context::resolve_context,
    sources::context::{
        reader::{DatabaseInfo, DatabaseReader},
        source::HostContextSource,
    },
};
use serde_json::json;
use std::{cell::Cell, io, path::Path, rc::Rc};
struct Counting(Rc<Cell<usize>>);
impl DatabaseReader for Counting {
    fn read(&mut self, _path: &Path) -> io::Result<DatabaseInfo> {
        self.0.set(self.0.get() + 1);
        Ok(DatabaseInfo {
            model: Some("gemini-test".into()),
            limit: Some(512_000),
        })
    }
}
#[test]
fn telemetry_context_should_avoid_database_even_when_stale_or_unavailable() {
    let dir = std::env::temp_dir().join(format!("gc-engine-context-count-{}", std::process::id()));
    let app = dir.join("app");
    let home = dir.join("home");
    std::fs::create_dir_all(app.join("conversations")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(app.join("conversations/id.db"), b"not-real").unwrap();
    let logs = app.join("brain/id/.system_generated/logs");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(
        logs.join("transcript.jsonl"),
        "{\"type\":\"USER_INPUT\",\"content\":\"alpha\"}\n",
    )
    .unwrap();
    let calls = Rc::new(Cell::new(0));
    let mut source = HostContextSource::new(
        dir.join("active"),
        Some(app.join("brain")),
        None,
        home,
        1200.0,
        Counting(calls.clone()),
    );
    let hook = json!({"conversationId":"id"});
    let telemetry =
        json!({"context_window":{},"updatedAt":1,"model":{"display_name":"Shown","id":"model-id"}});
    let view =
        resolve_context(&mut source, Some(&hook), Some(&telemetry), 999_999.0, "en").unwrap();
    assert_eq!(calls.get(), 0);
    assert!(source.last_target().is_none());
    assert_eq!(view.context.unwrap()["available"], false);
    assert!(view.fallback.is_none());
    assert_eq!(view.model_name, "Shown");
    let view = resolve_context(
        &mut source,
        Some(&hook),
        Some(&json!({"model":{"id":"model-id"}})),
        999_999.0,
        "en",
    )
    .unwrap();
    assert_eq!(calls.get(), 1);
    assert_eq!(view.model_name, "model-id");
    assert_eq!(view.fallback.as_ref().unwrap()["modelName"], "Gemini Test");
    let view = resolve_context(
        &mut source,
        Some(&hook),
        Some(&json!({"model":{"display_name":"","id":""}})),
        999_999.0,
        "en",
    )
    .unwrap();
    assert_eq!(view.model_name, "Gemini Test");
    let view = resolve_context(
        &mut source,
        Some(&hook),
        Some(&json!({"context_window":{}})),
        999_999.0,
        "ko",
    )
    .unwrap();
    assert_eq!(view.model_name, "기본 모델");
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn no_database_should_return_documented_fallback_without_panicking() {
    let dir = std::env::temp_dir().join(format!("gc-engine-context-nodb-{}", std::process::id()));
    let app = dir.join("app");
    let home = dir.join("home");
    let logs = app.join("brain/id/.system_generated/logs");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::create_dir_all(app.join("conversations")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(app.join("conversations/id.db"), b"not-real").unwrap();
    std::fs::write(
        logs.join("transcript.jsonl"),
        "{\"type\":\"USER_INPUT\",\"content\":\"alpha\"}\n",
    )
    .unwrap();
    let mut source = HostContextSource::production(
        dir.join("active"),
        Some(app.join("brain")),
        None,
        home,
        1200.0,
    );
    let view = resolve_context(
        &mut source,
        Some(&json!({"conversationId":"id"})),
        Some(&json!({"model":{}})),
        1000.0,
        "en",
    )
    .unwrap();
    let expected = json!({"available":true,"conversationId":"id","used":10008,"limit":0,"percent":2,"usedText":"10.0k","limitText":"?","cacheHitPct":null,"modelName":"Default model"});
    assert_eq!(
        gc_core::json::to_js_string(&view.context.clone().unwrap()),
        gc_core::json::to_js_string(&expected)
    );
    assert_eq!(view.fallback, view.context);
    assert_eq!(view.model_name, "Default model");
    std::fs::remove_dir_all(dir).unwrap();
}
