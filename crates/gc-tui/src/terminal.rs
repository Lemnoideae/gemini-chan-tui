//! Terminal lifecycle: setup, RAII teardown and the panic-time restore hook.
//!
//! The release profile uses `panic = "abort"`, so `Drop` does not run on panic there.
//! [`install_panic_restore_hook`] covers that path.

use std::{
    fs::OpenOptions,
    io::{self, IsTerminal, Write},
    panic,
    sync::{
        Once,
        atomic::{AtomicBool, Ordering},
    },
};

use crossterm::terminal::{disable_raw_mode, enable_raw_mode};

/// Enter the alternate screen, hide the cursor and clear (`src/tui.mjs`).
const SCREEN_SEQUENCES: &[u8] = b"\x1b[?1049h\x1b[?25l\x1b[2J";
/// Button, drag and SGR-coordinate mouse reporting (`MOUSE_ENABLE_SEQ` in `src/tui.mjs`).
const MOUSE_SEQUENCES: &[u8] = b"\x1b[?1000h\x1b[?1002h\x1b[?1006h";

/// Undoes everything [`CrosstermBackend`] enables, except raw mode.
///
/// Shows the cursor, disables mouse tracking (SGR, any-event, drag, button) and, defensively,
/// bracketed paste, resets SGR and leaves the alternate screen.
pub const RESTORE_SEQUENCES: &[u8] = b"\x1b[?25h\
\x1b[?1006l\x1b[?1003l\x1b[?1002l\x1b[?1000l\
\x1b[?2004l\
\x1b[0m\
\x1b[?1049l";

/// Set while a [`CrosstermBackend`] holds the terminal.
static ACTIVE: AtomicBool = AtomicBool::new(false);

/// The terminal operations guarded by [`TerminalGuard`].
pub trait TerminalBackend {
    /// Put the terminal into TUI mode.
    ///
    /// # Errors
    /// Returns an error if the terminal cannot be configured.
    fn enter(&mut self) -> anyhow::Result<()>;
    /// Return the terminal to its previous mode.
    ///
    /// # Errors
    /// Returns an error if the terminal cannot be restored.
    fn leave(&mut self) -> anyhow::Result<()>;
}

/// The bytes [`CrosstermBackend::enter`] writes, matching `src/tui.mjs` startup.
#[must_use]
pub fn startup_sequences(mouse: bool) -> Vec<u8> {
    let mouse_sequences = if mouse { MOUSE_SEQUENCES } else { &[] };
    [SCREEN_SEQUENCES, mouse_sequences].concat()
}

/// The real terminal on standard output.
#[derive(Debug)]
pub struct CrosstermBackend {
    mouse: bool,
}

impl CrosstermBackend {
    /// A backend that captures the mouse when `mouse` is true.
    #[must_use]
    pub const fn new(mouse: bool) -> Self {
        Self { mouse }
    }
}

impl TerminalBackend for CrosstermBackend {
    fn enter(&mut self) -> anyhow::Result<()> {
        // Set first so that a panic during a partial setup still restores.
        ACTIVE.store(true, Ordering::SeqCst);
        enable_raw_mode()?;
        let mut out = io::stdout().lock();
        out.write_all(&startup_sequences(self.mouse))?;
        out.flush()?;
        Ok(())
    }

    fn leave(&mut self) -> anyhow::Result<()> {
        // Attempt both steps even if the first fails.
        let mut out = io::stdout().lock();
        let written = out.write_all(RESTORE_SEQUENCES).and_then(|()| out.flush());
        let cooked = disable_raw_mode();
        ACTIVE.store(false, Ordering::SeqCst);
        written?;
        cooked?;
        Ok(())
    }
}

/// Holds the terminal in TUI mode and restores it at most once.
#[derive(Debug)]
pub struct TerminalGuard<B: TerminalBackend> {
    backend: B,
    active: bool,
}

impl<B: TerminalBackend> TerminalGuard<B> {
    /// Enter TUI mode.
    ///
    /// # Errors
    /// Returns the backend's error; a partial setup is torn down first.
    pub fn new(backend: B) -> anyhow::Result<Self> {
        let mut guard = Self {
            backend,
            active: true,
        };
        // On error the guard drops here, which leaves the terminal.
        guard.backend.enter()?;
        Ok(guard)
    }

    /// Restore the terminal. Later calls, including the one from `Drop`, do nothing.
    ///
    /// # Errors
    /// Returns the backend's error. The restore is not retried.
    pub fn restore(&mut self) -> anyhow::Result<()> {
        if !self.active {
            return Ok(());
        }
        self.active = false;
        self.backend.leave()
    }
}

impl<B: TerminalBackend> Drop for TerminalGuard<B> {
    fn drop(&mut self) {
        let _ = self.restore();
    }
}

/// Write [`RESTORE_SEQUENCES`] if `active` is set, clearing it. Write errors are ignored.
pub fn run_panic_restore_with_writer(writer: &mut impl Write, active: &AtomicBool) {
    if active.swap(false, Ordering::SeqCst) {
        let _ = writer.write_all(RESTORE_SEQUENCES);
        let _ = writer.flush();
    }
}

fn restore_after_panic() {
    if !ACTIVE.load(Ordering::SeqCst) {
        return;
    }
    let _ = disable_raw_mode();
    // `/dev/tty` comes first: it needs no standard stream lock and survives redirection.
    if let Ok(mut tty) = OpenOptions::new().write(true).open("/dev/tty") {
        run_panic_restore_with_writer(&mut tty, &ACTIVE);
    } else if io::stdout().is_terminal() {
        run_panic_restore_with_writer(&mut io::stdout(), &ACTIVE);
    } else {
        run_panic_restore_with_writer(&mut io::stderr(), &ACTIVE);
    }
}

/// Install, once per process, a panic hook that restores the terminal before the
/// previously installed hook reports the panic.
pub fn install_panic_restore_hook() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| {
        let previous = panic::take_hook();
        panic::set_hook(Box::new(move |info| {
            restore_after_panic();
            previous(info);
        }));
    });
}
