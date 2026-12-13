//! Failed database reads must retry; successful reads are cached by file fingerprint.
use gc_engine::sources::{
    context::{
        reader::{ContextReader, DatabaseInfo, DatabaseReader},
        selection::ContextTarget,
    },
    runtime::ConversationSelection,
};
use std::{cell::Cell, io, path::Path, rc::Rc};
struct Flaky(Rc<Cell<usize>>);
impl DatabaseReader for Flaky {
    fn read(&mut self, _path: &Path) -> io::Result<DatabaseInfo> {
        let n = self.0.get() + 1;
        self.0.set(n);
        if n == 1 {
            Err(io::Error::other("transient"))
        } else {
            Ok(DatabaseInfo {
                model: Some("gemini-2.5-pro".into()),
                limit: Some(1_000_000),
            })
        }
    }
}
#[test]
fn database_errors_are_retried_and_success_is_cached() {
    let root = std::env::temp_dir().join(format!("gc-context-reader-retry-{}", std::process::id()));
    let app = root.join("app");
    std::fs::create_dir_all(app.join("conversations")).unwrap();
    std::fs::write(app.join("conversations/conv.db"), b"fixture").unwrap();
    let brain = app.join("brain");
    let logs = brain.join("conv/.system_generated/logs");
    std::fs::create_dir_all(&logs).unwrap();
    std::fs::write(
        logs.join("transcript.jsonl"),
        "{\"type\":\"USER_INPUT\",\"content\":\"hello\"}\n",
    )
    .unwrap();
    let target = ContextTarget {
        conversation: ConversationSelection::Id("conv".into()),
        brain: Some(brain),
        app_data_dir: Some(app),
    };
    let calls = Rc::new(Cell::new(0));
    let mut reader = ContextReader::new(root.clone(), 1200.0, Flaky(calls.clone()));
    let first = reader.read(&target, None, 100.0, false);
    assert_eq!(calls.get(), 1);
    assert_eq!(first["contextLimit"], 512_000.0);
    let retry = reader.read(&target, None, 200.0, true);
    assert_eq!(calls.get(), 2);
    assert_eq!(retry["contextLimit"], 1_000_000.0);
    assert_eq!(retry["modelLabel"], "Gemini 2.5 Pro");
    assert_eq!(reader.read(&target, None, 300.0, true), retry);
    assert_eq!(calls.get(), 2);
    std::fs::write(root.join("app/conversations/conv.db"), b"fixture changed").unwrap();
    let _ = reader.read(&target, None, 400.0, true);
    assert_eq!(calls.get(), 3);
    std::fs::remove_dir_all(root).unwrap();
}
