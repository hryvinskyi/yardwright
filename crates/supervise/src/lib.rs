//! Holding a program to its time, and ending it with everything it started. For macOS and Linux: it ends a
//! program by signals and by the system's list of processes, so the crate is empty elsewhere.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]
#![cfg(unix)]

mod processes;

pub use processes::Descendants;

use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use nix::sys::signal::Signal;
use thiserror::Error;

use crate::processes::send;

/// How often a running command is looked at.
const POLL: Duration = Duration::from_millis(50);

/// How often the processes it started are.
const LOOK: Duration = Duration::from_secs(2);
const READ_POLL: Duration = Duration::from_millis(25);
const MAX_OUTPUT: usize = 8 * 1024 * 1024;
const MAX_DIAGNOSTIC: usize = 256 * 1024;

/// A flag nobody raises, for a command a person cannot stop.
pub static NEVER: AtomicBool = AtomicBool::new(false);

/// How a command ended.
#[derive(Debug)]
pub enum Ended {
    /// By itself.
    Exited(ExitStatus),
    /// Its time was up.
    OutOfTime,
    /// A person stopped it.
    Stopped,
}

/// Why what a program printed was not taken.
#[derive(Debug, Error)]
pub enum CaptureError {
    /// It could not be started, or read.
    #[error(transparent)]
    Io(#[from] io::Error),
    /// Its time was up.
    #[error("its time was up")]
    OutOfTime,
    /// A person stopped it.
    #[error("it was stopped")]
    Stopped,
    /// It printed more than is held.
    #[error("it printed more than is held")]
    TooLarge,
}

/// A program whose output was not taken.
#[derive(Debug, Error)]
#[error("{error}")]
pub struct CaptureFailure {
    /// Why.
    pub error: CaptureError,
    /// Whether it was started, so that it may have done something.
    pub started: bool,
}

/// Runs a command with bounded concurrent output capture under a shared deadline.
pub fn capture(
    command: Command,
    input: Option<&[u8]>,
    deadline: Instant,
    stop: &AtomicBool,
) -> Result<Output, CaptureFailure> {
    let mut stdout = Vec::new();
    let take = within(MAX_OUTPUT, &mut stdout);
    let (status, stderr) = capture_into(command, input, deadline, stop, take)?;
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// The same for a command whose output may be longer than is held at once: `take` gets it piece by
/// piece. How the command ended, and its diagnostics.
pub fn capture_into(
    command: Command,
    input: Option<&[u8]>,
    deadline: Instant,
    stop: &AtomicBool,
    take: impl FnMut(&[u8]) -> Result<(), CaptureError> + Send,
) -> Result<(ExitStatus, Vec<u8>), CaptureFailure> {
    let (mut child, stdout, stderr) = spawn_capture(command, input.is_some(), deadline, stop)
        .map_err(|error| CaptureFailure {
            error,
            started: false,
        })?;
    let input = child.stdin.take().zip(input);
    std::thread::scope(|scope| {
        let input = input.map(|(mut stdin, bytes)| scope.spawn(move || stdin.write_all(bytes)));
        let stdout = scope.spawn(move || drain(stdout, deadline, stop, take));
        let stderr = scope.spawn(move || {
            let mut said = Vec::new();
            drain(stderr, deadline, stop, within(MAX_DIAGNOSTIC, &mut said))?;
            Ok::<_, CaptureError>(said)
        });
        let time = deadline.saturating_duration_since(Instant::now());
        let status = match follow(&mut child, time, Duration::ZERO, stop)? {
            Ended::Exited(status) => status,
            Ended::OutOfTime => return Err(CaptureError::OutOfTime),
            Ended::Stopped => return Err(CaptureError::Stopped),
        };
        let stdout = stdout.join();
        let stderr = stderr.join();
        if let Some(input) = input {
            joined(input.join())??;
        }
        time_left(deadline, stop)?;
        joined(stdout)??;
        Ok((status, joined(stderr)??))
    })
    .map_err(|error| CaptureFailure {
        error,
        started: true,
    })
}

fn spawn_capture(
    mut command: Command,
    input: bool,
    deadline: Instant,
    stop: &AtomicBool,
) -> Result<(Child, UnixStream, UnixStream), CaptureError> {
    time_left(deadline, stop)?;
    let (stdout, to_stdout) = stream()?;
    let (stderr, to_stderr) = stream()?;
    command.stdout(to_stdout).stderr(to_stderr).stdin(if input {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    time_left(deadline, stop)?;
    Ok((command.spawn()?, stdout, stderr))
}

fn joined<T>(result: std::thread::Result<T>) -> Result<T, CaptureError> {
    result.map_err(|_| CaptureError::Io(io::Error::other("process capture failed")))
}

fn time_left(deadline: Instant, stop: &AtomicBool) -> Result<Duration, CaptureError> {
    if stop.load(Ordering::Relaxed) {
        return Err(CaptureError::Stopped);
    }
    deadline
        .checked_duration_since(Instant::now())
        .filter(|time| !time.is_zero())
        .ok_or(CaptureError::OutOfTime)
}

/// Configure the reader before spawn. On macOS setting a timeout after the writer
/// exits can fail even when the socket still holds unread output.
pub fn stream() -> io::Result<(UnixStream, Stdio)> {
    let (reader, writer) = UnixStream::pair()?;
    reader.set_read_timeout(Some(READ_POLL))?;
    Ok((reader, Stdio::from(OwnedFd::from(writer))))
}

/// Keeps what is printed in `output`, as long as that is `limit` bytes at most.
fn within(
    limit: usize,
    output: &mut Vec<u8>,
) -> impl FnMut(&[u8]) -> Result<(), CaptureError> + Send {
    move |bytes| {
        if output.len() + bytes.len() > limit {
            return Err(CaptureError::TooLarge);
        }
        output.extend_from_slice(bytes);
        Ok(())
    }
}

fn drain(
    mut reader: UnixStream,
    deadline: Instant,
    stop: &AtomicBool,
    mut take: impl FnMut(&[u8]) -> Result<(), CaptureError>,
) -> Result<(), CaptureError> {
    let mut buffer = [0; 8192];
    loop {
        time_left(deadline, stop)?;
        match reader.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(count) => take(&buffer[..count])?,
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

/// How `child` ended. Unless it ends by itself within `time`, or before `stop` is raised, it is
/// asked to end, killed once `grace` has passed too, and every process it was seen to start is
/// killed with it.
pub fn follow(
    child: &mut Child,
    time: Duration,
    grace: Duration,
    stop: &AtomicBool,
) -> io::Result<Ended> {
    let id = i32::try_from(child.id()).map_err(io::Error::other)?;
    let mut descendants = Descendants::default();
    let started = Instant::now();
    let mut looked = started;
    while started.elapsed() < time && !stop.load(Ordering::Relaxed) {
        if let Some(status) = child.try_wait()? {
            return Ok(Ended::Exited(status));
        }
        if looked.elapsed() >= LOOK {
            descendants.look(id);
            looked = Instant::now();
        }
        std::thread::sleep(POLL);
    }
    descendants.look(id);
    send(id, Signal::SIGTERM);
    let asked = Instant::now();
    while child.try_wait()?.is_none() {
        if asked.elapsed() >= grace {
            descendants.look(id);
            child.kill()?;
            child.wait()?;
            break;
        }
        std::thread::sleep(POLL);
    }
    descendants.kill();
    if stop.load(Ordering::Relaxed) {
        return Ok(Ended::Stopped);
    }
    Ok(Ended::OutOfTime)
}
