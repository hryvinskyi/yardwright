//! One conversation with the host process: a hello and its answer, one request and its answer.
//!
//! Until the request is sent nothing has happened, so a conversation that ends before that is started
//! again for a while: the host process closes a connection when many come at once, and a socket's queue
//! can be full. **A request that was sent is never sent again**, since a program may have run. From
//! then on the connection stays open both ways and carries nothing more until the answer is read: to
//! close it, or to send a byte, withdraws the request.

use std::io::{self, ErrorKind, Read, Write};
use std::thread;
use std::time::{Duration, Instant};

use yw_secret::wire::{self, Answer, PROTOCOL, Problem, Request};

/// The way to the host process.
pub(super) trait Door {
    /// A connection.
    type Line: Line;

    /// Opens a connection.
    ///
    /// # Errors
    /// [`Shut`].
    fn open(&self) -> Result<Self::Line, Shut>;
}

/// A connection to the host process. It ends when this is dropped.
pub(super) trait Line: Read + Write {
    /// Has each read wait for at most `limit`, or for any time.
    ///
    /// # Errors
    /// When the system does not take the limit. It takes none for a connection the other end has
    /// closed, whose reads give what is left and do not wait.
    fn wait_for(&self, limit: Option<Duration>) -> io::Result<()>;
}

/// Why there is no connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Shut {
    /// Nothing is there.
    Absent,
    /// Nobody takes connections, or more wait than the system lets wait.
    Full,
    /// The system does not let this process connect.
    Barred,
    /// What is there, under this path, is open to others or not what it has to be.
    Untrusted(String),
}

/// Why there is no answer that says what came of the request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Unanswered {
    /// No connection, or nobody at its other end who speaks the protocol. The request was not sent.
    NoHost(Shut),
    /// The host process did not take the request, which was not sent, for this reason.
    NotTaken(Problem),
    /// The request was sent, and no answer to it came that can be read.
    Unheard,
}

/// How long the client tries to get a request to the host process.
#[derive(Debug, Clone, Copy)]
pub(super) struct Patience {
    /// For how long it tries again when nobody takes the connection, or it ends too soon.
    pub(super) trying: Duration,
    /// How long it waits between two tries.
    pub(super) pause: Duration,
    /// How long the answer to the hello may take.
    pub(super) greeting: Duration,
}

/// What is said to the person while an answer is waited for.
#[derive(Clone, Copy)]
pub(super) struct Notice<'a> {
    /// How long the answer may take before it is said.
    pub(super) after: Duration,
    /// Says it.
    pub(super) say: &'a dyn Fn(),
}

/// Asks the host process behind `door` for `request`, and says `notice` while the answer is waited for.
///
/// # Errors
/// [`Unanswered`].
pub(super) fn ask(
    door: &impl Door,
    patience: Patience,
    request: &Request,
    notice: Option<Notice<'_>>,
) -> Result<Answer, Unanswered> {
    let started = Instant::now();
    loop {
        match greeted(door, patience).and_then(|mut line| {
            // An error means that some of it was not taken, and a piece of a request is none.
            send(&mut line, request).map_err(|_| Unsent::Later)?;
            Ok(line)
        }) {
            Ok(line) => return answer(line, notice).ok_or(Unanswered::Unheard),
            Err(Unsent::Never(why)) => return Err(why),
            Err(Unsent::Later) if started.elapsed() < patience.trying => {
                thread::sleep(patience.pause);
            }
            Err(Unsent::Later) => return Err(Unanswered::NoHost(Shut::Full)),
        }
    }
}

/// Why a request was not sent.
enum Unsent {
    /// Another try may go better.
    Later,
    /// Another try would go the same way.
    Never(Unanswered),
}

/// A connection whose other end said hello in the same version of the protocol.
fn greeted<D: Door>(door: &D, patience: Patience) -> Result<D::Line, Unsent> {
    let no_host = |shut| Unsent::Never(Unanswered::NoHost(shut));
    let mut line = door.open().map_err(|shut| match shut {
        Shut::Full => Unsent::Later,
        shut @ (Shut::Absent | Shut::Barred | Shut::Untrusted(_)) => no_host(shut),
    })?;
    // One too many is told so without being heard, and its hello may find the connection closed. So
    // the answer is read even where the hello was not taken.
    let _ = send(&mut line, &Request::Hello { protocol: PROTOCOL });
    let greeting = receive(Until {
        line: &mut line,
        end: Instant::now() + patience.greeting,
    });
    match greeting {
        Ok(Answer::Hello { protocol: PROTOCOL }) => Ok(line),
        Ok(Answer::Failed(problem)) => Err(Unsent::Never(Unanswered::NotTaken(problem))),
        Err(error) if has_ended(&error) => Err(Unsent::Later),
        _ => Err(no_host(Shut::Absent)),
    }
}

/// The answer to the request that was sent over `line`, if one came that can be read.
fn answer(mut line: impl Line, notice: Option<Notice<'_>>) -> Option<Answer> {
    let mut waiting = Waiting {
        line: &mut line,
        notice,
    };
    match notice {
        Some(notice) if !notice.after.is_zero() => waiting.wait_for(Some(notice.after)),
        _ => waiting.tell(),
    }
    receive(waiting).ok()
}

/// Sends `request`.
fn send(line: &mut impl Write, request: &Request) -> io::Result<()> {
    let message = serde_json::to_vec(request)?;
    let header = wire::header(message.len()).map_err(io::Error::other)?;
    line.write_all(&[header.as_slice(), &message].concat())?;
    line.flush()
}

/// Reads one answer. The length it starts with is only said, so room is made for what comes and not
/// for what was announced.
fn receive(mut line: impl Read) -> io::Result<Answer> {
    let mut header = [0; 4];
    line.read_exact(&mut header)?;
    let length = wire::message_length(header)
        .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
    let mut message = Vec::new();
    line.take(length as u64).read_to_end(&mut message)?;
    if message.len() < length {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    Ok(serde_json::from_slice(&message)?)
}

/// Whether `error` says that the other end closed the connection.
fn has_ended(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset
    )
}

/// Reads of `line` that are over at `end`, however many there are.
struct Until<'a, L> {
    line: &'a mut L,
    end: Instant,
}

impl<L: Line> Read for Until<'_, L> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let left = self.end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(ErrorKind::TimedOut.into());
        }
        // Where the limit is not taken, the other end is gone and the read does not wait.
        let _ = self.line.wait_for(Some(left));
        self.line.read(to)
    }
}

/// Reads of `line` for as long as they take, with a notice when they take longer than it says.
struct Waiting<'a, L> {
    line: &'a mut L,
    notice: Option<Notice<'a>>,
}

impl<L: Line> Waiting<'_, L> {
    /// Says the notice that was not said yet, and waits for any time from then on.
    fn tell(&mut self) {
        if let Some(notice) = self.notice.take() {
            (notice.say)();
        }
        self.wait_for(None);
    }

    fn wait_for(&self, limit: Option<Duration>) {
        // Where the limit is not taken, the other end is gone and the reads do not wait.
        let _ = self.line.wait_for(limit);
    }
}

impl<L: Line> Read for Waiting<'_, L> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        match self.line.read(to) {
            // Which of the two it is depends on the system.
            Err(error)
                if self.notice.is_some()
                    && matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
            {
                self.tell();
                self.line.read(to)
            }
            read => read,
        }
    }
}

#[cfg(test)]
mod tests;
