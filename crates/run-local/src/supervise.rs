//! Holding a command to its time, and ending it with everything it started.

use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use nix::sys::signal::Signal;

use crate::processes::{Descendants, send};

/// How often a running command is looked at.
const POLL: Duration = Duration::from_millis(50);

/// How often the processes it started are.
const LOOK: Duration = Duration::from_secs(2);
const READ_POLL: Duration = Duration::from_millis(25);
const MAX_OUTPUT: usize = 8 * 1024 * 1024;
const MAX_DIAGNOSTIC: usize = 256 * 1024;

/// A flag nobody raises, for a command a person cannot stop.
pub(crate) static NEVER: AtomicBool = AtomicBool::new(false);

/// How a command ended.
#[derive(Debug)]
pub(crate) enum Ended {
    /// By itself.
    Exited(ExitStatus),
    /// Its time was up.
    OutOfTime,
    /// A person stopped it.
    Stopped,
}

pub(crate) enum CaptureError {
    Io(io::Error),
    OutOfTime,
    Stopped,
    TooLarge,
}

impl From<io::Error> for CaptureError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub(crate) struct CaptureFailure {
    pub(crate) error: CaptureError,
    pub(crate) started: bool,
}

/// Runs a command with bounded concurrent output capture under a shared deadline.
pub(crate) fn capture(
    command: Command,
    input: Option<&[u8]>,
    deadline: Instant,
    stop: &AtomicBool,
) -> Result<Output, CaptureFailure> {
    let (mut child, stdout, stderr) = spawn_capture(command, input.is_some(), deadline, stop)
        .map_err(|error| CaptureFailure {
            error,
            started: false,
        })?;
    let input = child.stdin.take().zip(input);
    std::thread::scope(|scope| {
        let input = input.map(|(mut stdin, bytes)| scope.spawn(move || stdin.write_all(bytes)));
        let stdout = scope.spawn(move || drain(stdout, deadline, stop, MAX_OUTPUT));
        let stderr = scope.spawn(move || drain(stderr, deadline, stop, MAX_DIAGNOSTIC));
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
        Ok(Output {
            status,
            stdout: joined(stdout)??,
            stderr: joined(stderr)??,
        })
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
pub(crate) fn stream() -> io::Result<(UnixStream, Stdio)> {
    let (reader, writer) = UnixStream::pair()?;
    reader.set_read_timeout(Some(READ_POLL))?;
    Ok((reader, Stdio::from(OwnedFd::from(writer))))
}

fn drain(
    mut reader: UnixStream,
    deadline: Instant,
    stop: &AtomicBool,
    limit: usize,
) -> Result<Vec<u8>, CaptureError> {
    let mut buffer = [0; 8192];
    let mut output = Vec::new();
    loop {
        time_left(deadline, stop)?;
        match reader.read(&mut buffer) {
            Ok(0) => return Ok(output),
            Ok(count) if output.len() + count <= limit => {
                output.extend_from_slice(&buffer[..count])
            }
            Ok(_) => return Err(CaptureError::TooLarge),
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
pub(crate) fn follow(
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
