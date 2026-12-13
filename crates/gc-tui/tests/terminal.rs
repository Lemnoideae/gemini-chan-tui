//! Terminal guard and panic restore behavior.
use std::{
    cell::RefCell,
    panic,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
};

use gc_tui::terminal::{
    RESTORE_SEQUENCES, TerminalBackend, TerminalGuard, install_panic_restore_hook,
    run_panic_restore_with_writer, startup_sequences,
};

#[derive(Default)]
struct Mock {
    calls: Rc<RefCell<Vec<&'static str>>>,
    fail_enter: bool,
}

impl TerminalBackend for Mock {
    fn enter(&mut self) -> anyhow::Result<()> {
        self.calls.borrow_mut().push("enter");
        anyhow::ensure!(!self.fail_enter, "synthetic enter failure");
        Ok(())
    }

    fn leave(&mut self) -> anyhow::Result<()> {
        self.calls.borrow_mut().push("leave");
        Ok(())
    }
}

#[test]
fn drop_should_leave_once() -> anyhow::Result<()> {
    let mock = Mock::default();
    let calls = Rc::clone(&mock.calls);
    drop(TerminalGuard::new(mock)?);
    assert_eq!(*calls.borrow(), ["enter", "leave"]);
    Ok(())
}

#[test]
fn explicit_restore_should_not_leave_again() -> anyhow::Result<()> {
    let mock = Mock::default();
    let calls = Rc::clone(&mock.calls);
    let mut guard = TerminalGuard::new(mock)?;
    guard.restore()?;
    guard.restore()?;
    drop(guard);
    assert_eq!(*calls.borrow(), ["enter", "leave"]);
    Ok(())
}

#[test]
fn failed_enter_should_still_leave() {
    let mock = Mock {
        fail_enter: true,
        ..Mock::default()
    };
    let calls = Rc::clone(&mock.calls);
    assert!(TerminalGuard::new(mock).is_err());
    assert_eq!(*calls.borrow(), ["enter", "leave"]);
}

#[test]
fn error_return_should_leave() {
    fn run(mock: Mock) -> anyhow::Result<()> {
        let _guard = TerminalGuard::new(mock)?;
        anyhow::bail!("synthetic loop failure")
    }
    let mock = Mock::default();
    let calls = Rc::clone(&mock.calls);
    assert!(run(mock).is_err());
    assert_eq!(*calls.borrow(), ["enter", "leave"]);
}

#[test]
fn panic_restore_should_write_once_when_active() {
    let active = AtomicBool::new(true);
    let mut out = Vec::new();
    run_panic_restore_with_writer(&mut out, &active);
    run_panic_restore_with_writer(&mut out, &active);
    assert_eq!(out, RESTORE_SEQUENCES);
    assert!(!active.load(Ordering::SeqCst));
}

#[test]
fn panic_restore_should_write_nothing_when_inactive() {
    let mut out = Vec::new();
    run_panic_restore_with_writer(&mut out, &AtomicBool::new(false));
    assert_eq!(out, [] as [u8; 0]);
}

#[test]
fn restore_sequences_should_undo_every_mode() {
    for sequence in [
        "?25h", "?1006l", "?1003l", "?1002l", "?1000l", "?2004l", "[0m", "?1049l",
    ] {
        assert!(
            RESTORE_SEQUENCES
                .windows(sequence.len())
                .any(|window| window == sequence.as_bytes()),
            "missing {sequence}"
        );
    }
}

#[test]
fn panic_hook_should_chain_the_previous_hook_once() {
    let calls = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&calls);
    panic::set_hook(Box::new(move |info| {
        // Other tests' failures still need to be reported.
        if thread::current().name() == Some("synthetic-panic") {
            seen.fetch_add(1, Ordering::SeqCst);
        } else {
            eprintln!("{info}");
        }
    }));
    install_panic_restore_hook();
    install_panic_restore_hook();
    let joined = thread::Builder::new()
        .name("synthetic-panic".into())
        .spawn(|| panic!("synthetic"))
        .map(thread::JoinHandle::join);
    assert!(matches!(joined, Ok(Err(_))));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn startup_should_match_the_js_frontend() {
    assert_eq!(startup_sequences(false), b"\x1b[?1049h\x1b[?25l\x1b[2J");
    assert_eq!(
        startup_sequences(true),
        b"\x1b[?1049h\x1b[?25l\x1b[2J\x1b[?1000h\x1b[?1002h\x1b[?1006h"
    );
}
