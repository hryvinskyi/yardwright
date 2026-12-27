//! Running the project's checks on an agent's work.

use std::fs;
use std::io;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use yw_domain::commit::CommitSha;
use yw_run::output::{OutputEnd, OutputStream};
use yw_run::{Check, Checks, Expect};

use crate::environment::Environment;
use crate::launch::Place;
use crate::settings::CheckCommand;
use crate::supervise::{Ended, follow};
use crate::trees::TreeError;

/// How much of the end of a check's output is kept: enough for an agent to see what failed.
const KEPT_LINES: usize = 60;
const KEPT_BYTES: usize = 8 * 1024;

/// What the names of the files begin with that hold what a check printed.
const OUTPUT: &str = "check";

/// The exit status by which a command says that something other than the work made it fail:
/// `EX_TEMPFAIL` of sysexits.h, a failure that may be gone when the command runs again.
const NOT_THE_WORK: i32 = 75;

/// The exit statuses by which a shell says that a command could not be started, was not found, or was
/// ended by a signal, which it adds to 128.
const NOT_RUN: i32 = 126;
const NOT_FOUND: i32 = 127;
const BY_A_SIGNAL: RangeInclusive<i32> = 129..=192;

/// How long such a command is left alone before each further run of it.
const WAITS: [Duration; 2] = [Duration::from_secs(60), Duration::from_secs(5 * 60)];

/// How often a wait looks whether a person stopped the run.
const POLL: Duration = Duration::from_millis(50);

/// What became of the checks.
#[derive(Debug)]
pub struct Checked {
    /// How long they took.
    pub took: Duration,
    /// How they ended.
    pub outcome: CheckedOutcome,
}

/// How running the checks ended.
#[derive(Debug)]
pub enum CheckedOutcome {
    /// Every check ran to its end.
    Ran(Checks),
    /// The time was up before they all had; the one at work was ended with everything it started.
    OutOfTime,
    /// A person stopped them; the one at work was ended with everything it started.
    Stopped,
    /// One could not be run; the sentence says why.
    NotRun(String),
    /// Something other than the work kept one from judging it; the sentence says which and where its
    /// output is.
    HeldUp(String),
    /// A command changed the assigned tree.
    WorkChanged(String),
}

/// Commands that judge the work together.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Judges<'c> {
    /// What runs, in order.
    pub(crate) commands: &'c [CheckCommand],
    /// How each has to end for the work to pass.
    pub(crate) expect: Expect,
    /// The commit they look for evidence of, outside the tree; none for those that judge the tree.
    pub(crate) evidence_head: Option<&'c CommitSha>,
}

/// Runs checks, in the environment an agent gets, since they run the code it wrote.
pub struct Checker<'a> {
    environment: Environment<'a>,
    grace: Duration,
    stop: Arc<AtomicBool>,
    waits: Vec<Duration>,
}

impl<'a> Checker<'a> {
    /// Runs checks with `environment`, giving one whose time is up, or that `stop` stops, `grace`
    /// to end by itself.
    pub fn new(environment: Environment<'a>, grace: Duration, stop: Arc<AtomicBool>) -> Self {
        Self {
            environment,
            grace,
            stop,
            waits: WAITS.to_vec(),
        }
    }

    /// Runs a command that says the work is not at fault again after each of `waits`, in place of
    /// the usual ones.
    #[must_use]
    pub fn trying_again_after(mut self, waits: Vec<Duration>) -> Self {
        self.waits = waits;
        self
    }

    /// Runs every one of `commands` at `place`, the ones after a failed one too, so that an agent
    /// is told everything that is wrong at once; for `time` at most, all of them together.
    pub fn run(&self, commands: &[CheckCommand], place: Place<'_>, time: Duration) -> Checked {
        let judges = Judges {
            commands,
            expect: Expect::Pass,
            evidence_head: None,
        };
        self.run_stage(judges, place, time, || Ok(()))
    }

    pub(crate) fn run_stage(
        &self,
        judges: Judges<'_>,
        place: Place<'_>,
        time: Duration,
        verify_tree: impl Fn() -> Result<(), TreeError>,
    ) -> Checked {
        let started = Instant::now();
        let left = || time.saturating_sub(started.elapsed());
        let judged: Result<Vec<Check>, CheckedOutcome> = judges
            .commands
            .iter()
            .map(|command| self.judged(command, judges, place, left, &verify_tree))
            .collect();
        Checked {
            took: started.elapsed(),
            outcome: match judged.map(Checks::new) {
                Ok(Ok(checks)) => CheckedOutcome::Ran(checks),
                Ok(Err(error)) => CheckedOutcome::NotRun(error.to_string()),
                Err(ended) => ended,
            },
        }
    }

    /// What a command says of the work, run again while it says that the work is not at fault; how
    /// the checks end when it says nothing of the work.
    fn judged(
        &self,
        command: &CheckCommand,
        judges: Judges<'_>,
        place: Place<'_>,
        left: impl Fn() -> Duration,
        verify_tree: impl Fn() -> Result<(), TreeError>,
    ) -> Result<Check, CheckedOutcome> {
        let mut waits = self.waits.iter();
        loop {
            if self.stop.load(Ordering::Relaxed) {
                return Err(CheckedOutcome::Stopped);
            }
            if left().is_zero() {
                return Err(CheckedOutcome::OutOfTime);
            }
            let said = self.one(command, judges, place, left());
            verify_tree()
                .map_err(|error| CheckedOutcome::WorkChanged(error.diagnostic().to_owned()))?;
            let printed = match said {
                Ok(Ok(Said::Judged(check))) => return Ok(check),
                Ok(Ok(Said::NotTheWork(printed))) => printed,
                Ok(Ok(Said::Nothing(status, printed))) => {
                    return Err(CheckedOutcome::HeldUp(format!(
                        "The command '{}' had to fail on the work, but it was not found, could not \
                         be started or was ended by a signal ({status}), which says nothing of the \
                         work. What it printed is in {}",
                        command.name,
                        printed.display()
                    )));
                }
                Ok(Err(ended)) => return Err(ended),
                Err(error) => {
                    return Err(CheckedOutcome::NotRun(format!(
                        "The check '{}' could not be run: {error}",
                        command.name
                    )));
                }
            };
            let Some(wait) = waits.next() else {
                return Err(CheckedOutcome::HeldUp(format!(
                    "The check '{}' says each time that something other than the work made it \
                     fail (exit status {NOT_THE_WORK}). What it printed is in {}",
                    command.name,
                    printed.display()
                )));
            };
            self.pause((*wait).min(left()));
        }
    }

    /// Waits for `time`, or until a person stops the run.
    fn pause(&self, time: Duration) {
        let started = Instant::now();
        while !self.stop.load(Ordering::Relaxed) {
            let left = time.saturating_sub(started.elapsed());
            if left.is_zero() {
                break;
            }
            std::thread::sleep(left.min(POLL));
        }
    }

    /// Runs one check; how the checks end when it did not end by itself.
    fn one(
        &self,
        check: &CheckCommand,
        judges: Judges<'_>,
        place: Place<'_>,
        time: Duration,
    ) -> io::Result<Result<Said, CheckedOutcome>> {
        let cwd = if judges.evidence_head.is_some() {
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
            .begin(&check.name, OutputStream::All, OUTPUT)?;
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(&check.command)
            .current_dir(cwd)
            .env_clear()
            .envs(self.environment.of_command(place.run, &[]))
            .env_remove("YW_CHECKED_SHA")
            .stdin(Stdio::null())
            .stdout(recording.file()?)
            .stderr(recording.file()?);
        if let Some(head) = judges.evidence_head {
            command.env("YW_CHECKED_SHA", head.as_str());
        }
        let mut child = command.spawn()?;
        let ended = follow(&mut child, time, self.grace, &self.stop)?;
        let (number, printed) = (recording.number(), recording.path().to_owned());
        let (status, verdict) = match ended {
            Ended::Exited(status) => (status, verdict(status, judges.expect)),
            Ended::OutOfTime => {
                recording.end(OutputEnd::OutOfTime);
                return Ok(Err(CheckedOutcome::OutOfTime));
            }
            Ended::Stopped => {
                recording.end(OutputEnd::Stopped);
                return Ok(Err(CheckedOutcome::Stopped));
            }
        };
        recording.end(judged_end(verdict, judges.expect));
        let passed = match verdict {
            Verdict::Passed => true,
            Verdict::Failed => false,
            Verdict::NotTheWork => return Ok(Ok(Said::NotTheWork(printed))),
            Verdict::Nothing => return Ok(Ok(Said::Nothing(status, printed))),
        };
        Ok(Ok(Said::Judged(Check {
            name: check.name.clone(),
            expect: judges.expect,
            passed,
            output: end_of_file(&printed)?,
            whole: Some(number),
        })))
    }
}

/// What one run of a command says.
enum Said {
    /// Whether the work holds.
    Judged(Check),
    /// Nothing about the work: something else made the command fail, which printed to this file.
    NotTheWork(PathBuf),
    /// Nothing either: it had to fail and never came to judge the work. How it ended, and the file it
    /// printed to.
    Nothing(ExitStatus, PathBuf),
}

/// What the end of a command says of the work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Verdict {
    /// The command ended as it had to.
    Passed,
    /// It did not.
    Failed,
    /// The command says that something other than the work made it fail.
    NotTheWork,
    /// The command failed as it had to, and not because of the work: it never came to judge it.
    Nothing,
}

/// What `status` says of the work where the command had to end as `expect` says. A command that is not
/// there or crashes fails too, and that confirms no failure that the work was to show.
fn verdict(status: ExitStatus, expect: Expect) -> Verdict {
    match (expect, status.code()) {
        (_, Some(NOT_THE_WORK)) => Verdict::NotTheWork,
        (Expect::Pass, Some(0)) => Verdict::Passed,
        (Expect::Pass, _) | (Expect::Fail, Some(0)) => Verdict::Failed,
        (Expect::Fail, None | Some(NOT_RUN | NOT_FOUND)) => Verdict::Nothing,
        (Expect::Fail, Some(code)) if BY_A_SIGNAL.contains(&code) => Verdict::Nothing,
        (Expect::Fail, Some(_)) => Verdict::Passed,
    }
}

/// How a command ended that had to end as `expect` says, for those who read what it printed.
const fn judged_end(verdict: Verdict, expect: Expect) -> OutputEnd {
    match (verdict, expect) {
        (Verdict::Passed, Expect::Pass) => OutputEnd::Passed,
        (Verdict::Failed, Expect::Pass) => OutputEnd::Failed,
        (Verdict::Passed, Expect::Fail) => OutputEnd::ExpectedFailure,
        (Verdict::Failed, Expect::Fail) => OutputEnd::UnexpectedPass,
        (Verdict::NotTheWork | Verdict::Nothing, _) => OutputEnd::Disturbed,
    }
}

/// The last lines of what a check printed.
fn end_of_file(log: &Path) -> io::Result<String> {
    Ok(last_lines(&fs::read(log)?))
}

/// The end of an output, as much of it as an agent is told.
pub(crate) fn last_lines(bytes: &[u8]) -> String {
    let tail = &bytes[bytes.len().saturating_sub(KEPT_BYTES)..];
    let text = String::from_utf8_lossy(tail);
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(KEPT_LINES)..].join("\n")
}

#[cfg(test)]
#[path = "checks_tests.rs"]
mod tests;
