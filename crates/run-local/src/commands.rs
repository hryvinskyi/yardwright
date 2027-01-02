//! Running a command of the person's own on the work of a run: in the environment an agent gets, since
//! it may run the code the agent wrote, held to its time, and with the tree looked at after it.

use std::ffi::OsStr;
use std::io;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use yw_domain::commit::CommitSha;
use yw_run::output::{OutputEnd, OutputNumber, OutputStream};
use yw_supervise::{Ended, follow};

use crate::environment::Environment;
use crate::executors::Executors;
use crate::launch::Place;
use crate::settings::ExecutorName;
use crate::trees::TreeError;

/// The exit status by which a command says that something other than the work made it fail:
/// `EX_TEMPFAIL` of sysexits.h, a failure that may be gone when the command runs again.
pub(crate) const NOT_THE_WORK: i32 = 75;

/// The exit statuses by which a shell says that a command could not be started or was not found.
const NOT_STARTED: [i32; 2] = [126, 127];

/// The exit statuses by which a shell says that a signal ended a command: it adds the signal to 128.
const BY_A_SIGNAL: RangeInclusive<i32> = 129..=192;

/// What the exit status of a command says of it, whatever the command is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Exit {
    /// It did what it was to do.
    Succeeded,
    /// It says that it did not.
    Failed,
    /// It says that something other than the work made it fail.
    NotTheWork,
    /// It could not be started or was not found.
    NotStarted,
    /// A signal ended it.
    Killed,
}

impl Exit {
    pub(crate) fn of(status: ExitStatus) -> Self {
        match status.code() {
            Some(0) => Self::Succeeded,
            Some(NOT_THE_WORK) => Self::NotTheWork,
            Some(code) if NOT_STARTED.contains(&code) => Self::NotStarted,
            Some(code) if !BY_A_SIGNAL.contains(&code) => Self::Failed,
            Some(_) | None => Self::Killed,
        }
    }
}

/// The variable that names the commit whose evidence a command looks for outside the tree.
const CHECKED: &str = "YW_CHECKED_SHA";

/// How often a wait looks whether a person stopped the run.
const POLL: Duration = Duration::from_millis(50);

/// Another place than this machine for a command.
#[derive(Clone, Copy)]
pub(crate) struct On<'c> {
    /// Who has it.
    pub(crate) executor: &'c ExecutorName,
    /// Whether it is made ready for the command where it is not.
    pub(crate) may_be_made: bool,
}

/// A command, and what it is started with.
pub(crate) struct ShellCommand<'c> {
    /// What the list of the run's outputs calls it.
    pub(crate) program: &'c str,
    /// What the name of the file begins with that holds what it printed.
    pub(crate) kind: &'c str,
    /// What `sh` runs.
    pub(crate) command: &'c str,
    /// The place that it runs in instead of this machine, and nowhere else.
    pub(crate) on: Option<On<'c>>,
    /// The variables it gets beside those of every command of a run.
    pub(crate) variables: &'c [(&'c str, &'c OsStr)],
    /// The commit it looks for evidence of, in the directory of its records and outside the tree; none
    /// for one that works in the tree.
    pub(crate) evidence_head: Option<&'c CommitSha>,
    /// How long it may take by itself; none for one that only the time of the run bounds.
    pub(crate) time: Option<Duration>,
}

/// A command that ended by itself and left the tree as it was.
pub(crate) struct Ran {
    /// How it ended.
    pub(crate) status: ExitStatus,
    /// The number of its output.
    pub(crate) number: OutputNumber,
    /// The file with what it printed.
    pub(crate) printed: PathBuf,
}

/// Why nothing is known of what a command had to say.
pub(crate) enum Unfinished {
    /// The time it has by itself was up; it was ended with everything it started. The file with what it
    /// printed.
    OwnTimeUp(PathBuf),
    /// The time of the run was up before it ended, and it was ended the same way, or before it began.
    OutOfTime,
    /// A person stopped the run.
    Stopped,
    /// It could not be started or followed.
    NotRun(io::Error),
    /// It changed the tree.
    WorkChanged(TreeError),
    /// The place that it was to run in is not there, or was gone before it ended. The sentence says which
    /// and why, and goes on from a colon.
    NoPlace(String),
    /// It can never run in the place that it was to run in. The same.
    Unfit(String),
}

/// Runs commands.
pub(crate) struct Commands<'a> {
    environment: Environment<'a>,
    grace: Duration,
    stop: Arc<AtomicBool>,
    executors: Option<&'a Executors<'a>>,
}

impl<'a> Commands<'a> {
    /// Runs commands with `environment`, giving one whose time is up, or that `stop` stops, `grace`
    /// to end by itself.
    pub(crate) const fn new(
        environment: Environment<'a>,
        grace: Duration,
        stop: Arc<AtomicBool>,
    ) -> Self {
        Self {
            environment,
            grace,
            stop,
            executors: None,
        }
    }

    /// Has these `executors` run the commands that are for another place than this machine.
    #[must_use]
    pub(crate) const fn with_executors(mut self, executors: &'a Executors<'a>) -> Self {
        self.executors = Some(executors);
        self
    }

    /// Who runs the commands that are for another place than this machine.
    pub(crate) const fn executors(&self) -> Option<&'a Executors<'a>> {
        self.executors
    }

    /// Whether a person stopped the run.
    pub(crate) fn is_stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// Raised when a person stops the run.
    pub(crate) fn stop(&self) -> &AtomicBool {
        &self.stop
    }

    /// How long one has to end by itself.
    pub(crate) const fn grace(&self) -> Duration {
        self.grace
    }

    /// The environment that they are given.
    pub(crate) const fn environment(&self) -> &Environment<'a> {
        &self.environment
    }

    /// Runs `command` at `place` for as long as is `left` of the time of the run. `end` says for the
    /// list of the outputs what the way it ended means, and `verify_tree` whether the tree is still
    /// what it was.
    pub(crate) fn run(
        &self,
        command: &ShellCommand<'_>,
        place: Place<'_>,
        left: Duration,
        end: impl Fn(ExitStatus) -> OutputEnd,
        verify_tree: impl Fn() -> Result<(), TreeError>,
    ) -> Result<Ran, Unfinished> {
        if self.is_stopped() {
            return Err(Unfinished::Stopped);
        }
        if left.is_zero() {
            return Err(Unfinished::OutOfTime);
        }
        if let Some(on) = command.on {
            let ran = match self.executors {
                Some(executors) => executors.run(self, on, command, place, left, end),
                None => Err(Unfinished::Unfit(format!(
                    "the executor '{}' runs no command of this kind",
                    on.executor
                ))),
            };
            verify_tree().map_err(Unfinished::WorkChanged)?;
            return ran;
        }
        let ended = self.follow(command, place, left, end);
        verify_tree().map_err(Unfinished::WorkChanged)?;
        ended.map_err(Unfinished::NotRun)?
    }

    fn follow(
        &self,
        ordered: &ShellCommand<'_>,
        place: Place<'_>,
        left: Duration,
        end: impl Fn(ExitStatus) -> OutputEnd,
    ) -> io::Result<Result<Ran, Unfinished>> {
        let cwd = if ordered.evidence_head.is_some() {
            let records = place.records.dir().canonicalize()?;
            if records.starts_with(place.tree.canonicalize()?) {
                return Err(io::Error::other(
                    "evidence commands need a directory outside the tree",
                ));
            }
            records
        } else {
            place.tree.to_path_buf()
        };
        let recording = place
            .records
            .begin(ordered.program, OutputStream::All, ordered.kind)?;
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(ordered.command)
            .current_dir(cwd)
            .env_clear()
            .envs(self.environment.of_command(place.owner))
            .env_remove(CHECKED)
            .envs(ordered.variables.iter().copied())
            .stdin(Stdio::null())
            .stdout(recording.file()?)
            .stderr(recording.file()?);
        if let Some(head) = ordered.evidence_head {
            command.env(CHECKED, head.as_str());
        }
        // Where both end at once, the run is over, whatever the command would still have had.
        let own = ordered.time.filter(|own| *own < left);
        let mut child = command.spawn()?;
        let ended = follow(&mut child, own.unwrap_or(left), self.grace, &self.stop)?;
        let (number, printed) = (recording.number(), recording.path().to_owned());
        Ok(match ended {
            Ended::Exited(status) => {
                recording.end(end(status));
                Ok(Ran {
                    status,
                    number,
                    printed,
                })
            }
            Ended::OutOfTime => {
                recording.end(OutputEnd::OutOfTime);
                Err(if own.is_some() {
                    Unfinished::OwnTimeUp(printed)
                } else {
                    Unfinished::OutOfTime
                })
            }
            Ended::Stopped => {
                recording.end(OutputEnd::Stopped);
                Err(Unfinished::Stopped)
            }
        })
    }

    /// Waits for `time`, or until a person stops the run.
    pub(crate) fn pause(&self, time: Duration) {
        let started = Instant::now();
        while !self.is_stopped() {
            let left = time.saturating_sub(started.elapsed());
            if left.is_zero() {
                break;
            }
            std::thread::sleep(left.min(POLL));
        }
    }
}
