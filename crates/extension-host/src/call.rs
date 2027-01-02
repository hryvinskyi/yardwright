//! One call of a program that is plugged in: one process, which reads one request and prints one answer.

use std::borrow::Cow;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Seek as _, Write as _};
use std::os::unix::process::CommandExt as _;
use std::path::Path;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use nix::errno::Errno;
use nix::sys::signal::{Signal, killpg};
use nix::unistd::Pid;
use thiserror::Error;
use yw_extension::{AnswerError, Asking, LONGEST_ANSWER};
use yw_supervise::{Ended, follow};

use crate::hosted::UNKNOWN_CALL;
use crate::installed::Installed;
use crate::outside::{Barred, beginning};

/// What a call needs beside its request.
///
/// What the program reads and prints goes through files, which are there already. So somebody can follow it
/// while it works, and a process that it leaves behind cannot hold up its answer.
#[derive(Debug, Clone, Copy)]
pub struct Call<'a> {
    /// The whole environment of the program. In its `PATH` only the folders outside the `barred` ones stay.
    pub environment: &'a [(String, OsString)],
    /// The folders where the work is done.
    pub barred: &'a Barred,
    /// The file that the request is written to.
    pub request: &'a Path,
    /// Whether that file is gone as soon as the program has it open. What it holds may be a secret then.
    pub passes: bool,
    /// The file for the answer, which is its standard output.
    pub answer: &'a Path,
    /// The file for what it prints beside that, which is its standard error.
    pub errors: &'a Path,
    /// How long it may work.
    pub time: Duration,
    /// How long it has to end by itself when that is over, or when it is stopped.
    pub grace: Duration,
    /// Raised when a person stops it.
    pub stop: &'a AtomicBool,
}

/// How a call ended. `A` is what the program answers when it does.
#[derive(Debug)]
pub enum Called<A> {
    /// With an answer by the contract.
    Answered(A),
    /// Without one, through a failure of the program.
    Failed(Fault),
    /// Its time was up. It was ended with everything it started.
    OutOfTime,
    /// A person stopped it. It was ended with everything it started.
    Stopped,
}

/// How a program failed. The words tell nothing of what it printed.
#[derive(Debug, Error)]
pub enum Fault {
    /// What it reads or prints could not be kept.
    #[error("the files of the call could not be used: {0}")]
    Files(#[source] io::Error),
    /// It could not be started or followed.
    #[error("it could not be run: {0}")]
    NotRun(#[source] io::Error),
    /// It ended as a program does that failed.
    #[error("it ended with a failure ({0})")]
    Status(ExitStatus),
    /// What runs it is another version by now.
    #[error("what runs it was replaced by another version, which does not know this call")]
    UnknownCall,
    /// Its answer is none.
    #[error(transparent)]
    Answer(#[from] AnswerError),
}

impl Installed {
    /// Has the program do what is in the `request`, which is known by `id`. The operation is one of those that
    /// the program was found for.
    pub fn ask<R: Asking>(&self, id: &str, request: &R, call: Call<'_>) -> Called<R::Answer> {
        if call.stop.load(Ordering::Relaxed) {
            return Called::Stopped;
        }
        if call.time.is_zero() {
            return Called::OutOfTime;
        }
        let line = request.line(id).map_err(io::Error::from);
        let ended = line
            .map_err(Fault::Files)
            .and_then(|line| self.follow(&line, &request.reads(), call));
        match ended {
            Ok(Ended::Exited(status)) if status.success() => {
                read::<R>(call.answer, id).map_or_else(Called::Failed, Called::Answered)
            }
            Ok(Ended::Exited(status)) => Called::Failed(self.fault(status)),
            Ok(Ended::OutOfTime) => Called::OutOfTime,
            Ok(Ended::Stopped) => Called::Stopped,
            Err(fault) => Called::Failed(fault),
        }
    }

    /// What this `status` of a failure says.
    fn fault(&self, status: ExitStatus) -> Fault {
        if self.has_host() && status.code() == Some(i32::from(UNKNOWN_CALL)) {
            Fault::UnknownCall
        } else {
            Fault::Status(status)
        }
    }

    /// Starts it on the request in this `line`, for which it `reads` these folders, and waits until it ended.
    fn follow(&self, line: &str, reads: &[&Path], call: Call<'_>) -> Result<Ended, Fault> {
        let writes = |path: &Path| OpenOptions::new().append(true).open(path);
        let environment = call.environment.iter().map(|(name, value)| {
            if name == "PATH" {
                (name, Cow::Owned(call.barred.left_of(value)))
            } else {
                (name, Cow::Borrowed(value.as_os_str()))
            }
        });
        let asked = written(call.request, line, call.passes).map_err(Fault::Files)?;
        let mut command = self.command(reads, call.time).map_err(Fault::NotRun)?;
        command
            .env_clear()
            .envs(environment)
            .stdin(asked)
            .stdout(writes(call.answer).map_err(Fault::Files)?)
            .stderr(writes(call.errors).map_err(Fault::Files)?)
            .process_group(0);
        let mut child = command.spawn().map_err(Fault::NotRun)?;
        let ended = follow(&mut child, call.time, call.grace, call.stop);
        // The program is a group of its own, which outlives it when it left something behind.
        if let Ok(group) = i32::try_from(child.id())
            && let Err(error) = killpg(Pid::from_raw(group), Signal::SIGKILL)
            && error != Errno::ESRCH
        {
            tracing::debug!(%error, "what a program left behind took no signal");
        }
        ended.map_err(Fault::NotRun)
    }
}

/// The `line` in the file at `path`, to be read from its beginning. The file of one that `passes` has no name
/// any more when the line is written, so whatever breaks off, nobody finds it there.
fn written(path: &Path, line: &str, passes: bool) -> io::Result<File> {
    if !passes {
        fs::write(path, line)?;
        return File::open(path);
    }
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    fs::remove_file(path)?;
    file.write_all(line.as_bytes())?;
    file.rewind()?;
    Ok(file)
}

/// The answer to the request known by `id` in the file at `path`.
fn read<R: Asking>(path: &Path, id: &str) -> Result<R::Answer, Fault> {
    let printed = File::open(path).and_then(|file| beginning(file, LONGEST_ANSWER));
    let printed = printed.map_err(Fault::Files)?;
    Ok(R::read(id, &printed)?)
}

#[cfg(test)]
#[path = "call_tests.rs"]
mod tests;
