//! The composed source must use its injected database reader.
use gc_engine::sources::{
    ContextSource,
    context::{
        reader::{DatabaseInfo, DatabaseReader},
        source::{ContextRequest, HostContextSource},
    },
    runtime::ConversationSelection,
};
use std::{cell::Cell, io, path::Path, rc::Rc};
struct Database(Rc<Cell<usize>>);
impl DatabaseReader for Database {
    fn read(&mut self, _path: &Path) -> io::Result<DatabaseInfo> {
        let n = self.0.get() + 1;
        self.0.set(n);
        if n == 1 {
            return Err(io::Error::other("temporary failure"));
        }
        Ok(DatabaseInfo {
            model: Some("gemini-test".into()),
            limit: Some(123_456),
        })
    }
}
#[test]
fn composed_source_should_retry_and_use_injected_database() {
    let dir = std::env::temp_dir().join(format!("gc-source-backend-{}", std::process::id()));
    let app = dir.join("app");
    let home = dir.join("home");
    std::fs::create_dir_all(app.join("conversations")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(app.join("conversations/id.db"), b"nonempty").unwrap();
    let calls = Rc::new(Cell::new(0));
    let mut source = HostContextSource::new(
        dir.join("active"),
        None,
        None,
        home,
        1200.0,
        Database(calls.clone()),
    );
    source.set_request(ContextRequest {
        conversation: ConversationSelection::Id("id".into()),
        hook: None,
        app_data: Some(app),
    });
    assert_eq!(
        source.read(100.0).unwrap()["limitTokens"].as_f64(),
        Some(512_000.0)
    );
    assert_eq!(calls.get(), 1);
    assert_eq!(
        source.read(200.0).unwrap()["limitTokens"].as_f64(),
        Some(512_000.0)
    );
    assert_eq!(calls.get(), 1);
    let summary = source.read(1400.0).unwrap();
    assert_eq!(summary["limitTokens"].as_f64(), Some(123_456.0));
    assert_eq!(summary["model"], "gemini-test");
    assert_eq!(calls.get(), 2);
    std::fs::remove_dir_all(dir).unwrap();
}
