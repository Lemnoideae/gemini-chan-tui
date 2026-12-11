//! Bounded Unix subprocess execution for quota requests.
//!
//! Socket pairs give reader threads finite deadlines even if descendants retain
//! output descriptors. On timeout or output overflow the direct child is killed;
//! descendants are not killed and must not be assumed to have terminated.
use std::{
    collections::BTreeMap,
    io::{self, Read},
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::Path,
    process::{Command, ExitStatus, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

/// Completed process output.
#[derive(Debug)]
pub struct CommandOutput {
    /// Exit status.
    pub status: ExitStatus,
    /// Captured standard output.
    pub stdout: Vec<u8>,
    /// Captured standard error.
    pub stderr: Vec<u8>,
}
/// Reason a bounded execution failed.
#[derive(Debug)]
pub enum CommandFailure {
    /// Process or stream operation failed.
    Io(io::Error),
    /// Deadline elapsed before exit and EOF on both streams.
    Timeout,
    /// A stream exceeded its byte limit.
    OutputLimit,
}
impl From<io::Error> for CommandFailure {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

enum StreamResult {
    Stdout(Result<Vec<u8>, CommandFailure>),
    Stderr(Result<Vec<u8>, CommandFailure>),
}
fn read_bounded(
    mut stream: UnixStream,
    limit: usize,
    deadline: Instant,
) -> Result<Vec<u8>, CommandFailure> {
    let mut data = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(CommandFailure::Timeout);
        }
        stream.set_read_timeout(Some(remaining.min(Duration::from_millis(100))))?;
        match stream.read(&mut buf) {
            Ok(0) => return Ok(data),
            Ok(n) => {
                if n > limit.saturating_sub(data.len()) {
                    return Err(CommandFailure::OutputLimit);
                }
                data.extend_from_slice(&buf[..n]);
            }
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(error) => return Err(error.into()),
        }
    }
}
/// Run an absolute executable with an isolated environment and bounded output.
///
/// Both streams have the specified independent byte limit. The deadline covers
/// process startup, exit, and EOF from both streams, including inherited handles.
///
/// # Errors
/// Returns an I/O, timeout or output-limit error. Nonzero exit is returned as a status.
pub fn run_command(
    command: &Path,
    args: &[&str],
    env: &BTreeMap<String, String>,
    timeout: Duration,
    limit: usize,
) -> Result<CommandOutput, CommandFailure> {
    if !command.is_absolute() || timeout.is_zero() {
        return Err(CommandFailure::Io(io::Error::new(
            io::ErrorKind::InvalidInput,
            "absolute command and positive timeout required",
        )));
    }
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "timeout out of range"))?;
    let (stdout_reader, stdout_writer) = UnixStream::pair()?;
    let (stderr_reader, stderr_writer) = UnixStream::pair()?;
    let mut child = Command::new(command)
        .args(args)
        .env_clear()
        .envs(env)
        .stdin(Stdio::null())
        .stdout(Stdio::from(OwnedFd::from(stdout_writer)))
        .stderr(Stdio::from(OwnedFd::from(stderr_writer)))
        .spawn()?;
    let (tx, rx) = mpsc::channel();
    let tx_stdout = tx.clone();
    let stdout_thread = thread::Builder::new()
        .name("quota-stdout".into())
        .spawn(move || {
            let _ = tx_stdout.send(StreamResult::Stdout(read_bounded(
                stdout_reader,
                limit,
                deadline,
            )));
        });
    if let Err(error) = stdout_thread {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error.into());
    }
    let stderr_thread = thread::Builder::new()
        .name("quota-stderr".into())
        .spawn(move || {
            let _ = tx.send(StreamResult::Stderr(read_bounded(
                stderr_reader,
                limit,
                deadline,
            )));
        });
    if let Err(error) = stderr_thread {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error.into());
    }
    let mut stdout: Option<Vec<u8>> = None;
    let mut stderr: Option<Vec<u8>> = None;
    let mut status = None;
    let result = loop {
        if status.is_none() {
            match child.try_wait() {
                Ok(value) => status = value,
                Err(error) => break Err(error.into()),
            }
        }
        if let (Some(exit), Some(out), Some(err)) = (status, stdout.as_ref(), stderr.as_ref()) {
            break Ok(CommandOutput {
                status: exit,
                stdout: out.clone(),
                stderr: err.clone(),
            });
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break Err(CommandFailure::Timeout);
        }
        match rx.recv_timeout(remaining.min(Duration::from_millis(10))) {
            Ok(StreamResult::Stdout(Ok(data))) => stdout = Some(data),
            Ok(StreamResult::Stderr(Ok(data))) => stderr = Some(data),
            Ok(StreamResult::Stdout(Err(error)) | StreamResult::Stderr(Err(error))) => {
                break Err(error);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                // Both streams completed; continue polling for process exit until the deadline.
                thread::sleep(remaining.min(Duration::from_millis(10)));
            }
        }
    };
    if result.is_err() && status.is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}
