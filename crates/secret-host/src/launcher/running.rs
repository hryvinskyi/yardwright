//! A program that runs: what it reads and writes, and its end.

use std::io::{self, ErrorKind, Read, Write};
use std::os::fd::AsFd;
use std::os::unix::process::ExitStatusExt;
use std::process::Child;
use std::time::{Duration, Instant};

use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use rustix::process::{WaitId, WaitIdOptions, waitid};
use zeroize::Zeroizing;

use yw_secret::model::{CapturedStream, Ended, Outcome, ProgramOutput, StreamEnd};
use yw_secret::ports::Withdrawal;

use crate::descriptors;
use crate::handover::do_not_wait;

/// How long a program has to end after it was told to.
const TO_END: Duration = Duration::from_secs(5);

/// How long the run stays open for others that hold the program's output after it ended, or that were
/// killed and are not gone yet.
const FOR_OTHERS: Duration = Duration::from_secs(2);

/// How long nothing has to come from a process that holds the program's output for it to count as one that
/// only holds it. A write that waits for room in the pipe goes on as soon as there is some, so after that
/// time no write is half done.
const SILENCE: Duration = Duration::from_millis(500);

/// How often the end of the program and that of the one who asked are looked for, when nothing is
/// written meanwhile. In milliseconds.
const LOOK_EVERY: u8 = 50;

const BUFFER: usize = 64 * 1024;

/// The end of a pipe the program writes to, and what came out of it so far.
pub(super) struct Output {
    /// None once it ended.
    from: Option<io::PipeReader>,
    kept: CapturedStream,
    /// When something came out of it last.
    heard: Instant,
    /// For how long nothing had come when it was last looked at.
    silent_for: Duration,
}

/// What an interpreter has still to be given of its script.
pub(super) struct Script {
    text: Vec<u8>,
    written: usize,
    to: io::PipeWriter,
}

/// A program that was started and whose status nobody has asked for. Until that is asked for, its
/// number stays its own, and that of its process group too.
pub(super) struct Running {
    child: Child,
    /// The group the program leads, or none once its number can be that of another one.
    group: Option<Pid>,
    script: Option<Script>,
    output: [Output; 2],
    /// How much may still be kept, of both streams together.
    room: usize,
}

/// How far the group was told to end.
#[derive(Clone, Copy)]
enum Told {
    Nothing,
    ToEnd(Instant),
    Killed(Instant),
}

impl Output {
    /// A pipe for the program to write to, and the end this process reads, which never waits.
    pub(super) fn pipe() -> io::Result<(Self, io::PipeWriter)> {
        let (reader, writer) = descriptors::pipe()?;
        do_not_wait(&reader)?;
        let output = Self {
            from: Some(reader),
            kept: CapturedStream::default(),
            heard: Instant::now(),
            silent_for: Duration::ZERO,
        };
        Ok((output, writer))
    }

    /// Takes what is there, at most one buffer of it.
    fn take(&mut self, buffer: &mut [u8], room: &mut usize) {
        let Some(from) = &mut self.from else {
            return;
        };
        match from.read(buffer) {
            Ok(0) => self.from = None,
            Ok(count) => {
                self.heard = Instant::now();
                self.silent_for = Duration::ZERO;
                self.keep(&buffer[..count], room);
            }
            Err(error) if is_for_later(&error) => self.silent_for = self.heard.elapsed(),
            Err(_) => self.stop(),
        }
    }

    fn keep(&mut self, bytes: &[u8], room: &mut usize) {
        let fitting = &bytes[..bytes.len().min(*room)];
        *room -= fitting.len();
        if fitting.len() < bytes.len() {
            self.kept.end = StreamEnd::RoomRanOut;
        }
        let kept = &mut self.kept.bytes;
        let needed = kept.len() + fitting.len();
        if needed > kept.capacity() {
            // Grown by hand, so that the smaller buffer is wiped and not just given back.
            let mut larger = Zeroizing::new(Vec::with_capacity(needed.max(2 * kept.capacity())));
            larger.extend_from_slice(kept);
            *kept = larger;
        }
        kept.extend_from_slice(fitting);
    }

    /// Reads no more. Only how long it was silent decides what is said of a stream that had not ended, and
    /// never what is in it.
    fn stop(&mut self) {
        if self.from.take().is_some() && self.kept.end == StreamEnd::Whole {
            self.kept.end = if self.silent_for >= SILENCE {
                StreamEnd::StillHeld
            } else {
                StreamEnd::StillWritten
            };
        }
    }
}

impl Script {
    /// `text` for the pipe that `to` writes to. A write to it must not wait.
    pub(super) fn new(text: Vec<u8>, to: io::PipeWriter) -> Self {
        Self {
            text,
            written: 0,
            to,
        }
    }

    /// Writes what fits, and says whether there is more to write to somebody who reads.
    fn write(&mut self) -> bool {
        match self.to.write(&self.text[self.written..]) {
            Ok(count) => self.written += count,
            Err(error) if is_for_later(&error) => {}
            Err(_) => return false,
        }
        self.written < self.text.len()
    }
}

impl Running {
    pub(super) fn new(child: Child, script: Option<Script>, output: [Output; 2]) -> Self {
        Self {
            group: Some(Pid::from_raw(child.id().cast_signed())),
            child,
            script,
            output,
            room: ProgramOutput::MAX_BYTES,
        }
    }

    /// Waits until the program ended and its output too, and ends the whole group when nobody waits
    /// for it any more.
    pub(super) fn follow(mut self, withdrawal: &Withdrawal) -> Outcome {
        let mut buffer = Zeroizing::new(vec![0; BUFFER]);
        let mut ended = None;
        let mut told = Told::Nothing;
        loop {
            self.exchange(&mut buffer);
            let now = Instant::now();
            if ended.is_none() && self.has_ended() {
                ended = Some(now);
            }
            if withdrawal.is_withdrawn() {
                told = self.tell(told, now);
            }
            let Some(ended) = ended else {
                continue;
            };
            let output_ended = self.output.iter().all(|output| output.from.is_none());
            let long_enough = now.duration_since(ended) >= FOR_OTHERS;
            if (output_ended || long_enough) && self.others_are_done(told, now) {
                break;
            }
        }
        self.finish()
    }

    /// Moves what can be moved, or waits a moment for it.
    fn exchange(&mut self, buffer: &mut [u8]) {
        let readers = self
            .output
            .iter()
            .filter_map(|output| output.from.as_ref())
            .map(|from| PollFd::new(from.as_fd(), PollFlags::POLLIN));
        let writer = self
            .script
            .iter()
            .map(|script| PollFd::new(script.to.as_fd(), PollFlags::POLLOUT));
        let mut ends: Vec<_> = readers.chain(writer).collect();
        // Whatever it says, each end is tried: none of them waits.
        let _ = poll(&mut ends, PollTimeout::from(LOOK_EVERY));
        for output in &mut self.output {
            output.take(buffer, &mut self.room);
        }
        if self.script.as_mut().is_some_and(|script| !script.write()) {
            self.script = None;
        }
    }

    /// Whether the program ended. Its status is not taken, so that its number stays taken.
    fn has_ended(&mut self) -> bool {
        let looked = waitid(
            WaitId::Pid(rustix::process::Pid::from_child(&self.child)),
            WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
        );
        match looked {
            Ok(found) => found.is_some(),
            Err(rustix::io::Errno::INTR) => false,
            // Its status is gone, as it is when this process was started to ignore its children's end.
            Err(_) => {
                self.group = None;
                true
            }
        }
    }

    /// Tells the group what is next to tell it.
    fn tell(&self, told: Told, now: Instant) -> Told {
        match told {
            Told::Nothing => {
                self.signal(Signal::SIGTERM);
                Told::ToEnd(now)
            }
            Told::ToEnd(at) if now.duration_since(at) >= TO_END => {
                self.signal(Signal::SIGKILL);
                Told::Killed(now)
            }
            told @ (Told::ToEnd(_) | Told::Killed(_)) => told,
        }
    }

    /// Sends the group a signal, or only asks whether one could be sent, and says whether there was
    /// anyone to get it.
    fn signal(&self, signal: impl Into<Option<Signal>>) -> bool {
        self.group
            .is_some_and(|group| killpg(group, signal).is_ok())
    }

    /// Whether those the program started are to be waited for no more. Only for a group that was told
    /// to end: what a program leaves behind otherwise is its own affair.
    ///
    /// The program itself ended. Linux counts it as one of the group until its status is taken, so
    /// there the whole time goes by.
    fn others_are_done(&self, told: Told, now: Instant) -> bool {
        let alone = || !self.signal(None);
        match told {
            Told::Nothing => true,
            Told::ToEnd(_) => alone(),
            Told::Killed(at) => now.duration_since(at) >= FOR_OTHERS || alone(),
        }
    }

    /// Takes the status. From now on the number can be that of another process.
    fn finish(mut self) -> Outcome {
        self.output.iter_mut().for_each(Output::stop);
        // A status that is not known is no success.
        let ended = self
            .child
            .wait()
            .map_or(Ended::Status(-1), |status| match status.signal() {
                Some(signal) => Ended::Signal(signal),
                None => Ended::Status(status.code().unwrap_or(-1)),
            });
        let [stdout, stderr] = self.output.map(|output| output.kept);
        Outcome {
            ended,
            output: ProgramOutput { stdout, stderr },
        }
    }
}

fn is_for_later(error: &io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted)
}
