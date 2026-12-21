//! Running the project's checks on an agent's work.

use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use yw_domain::commit::CommitSha;
use yw_run::{Check, Checks};

use crate::environment::Environment;
use crate::launch::{Place, private_record};
use crate::settings::CheckCommand;
use crate::supervise::{Ended, follow};
use crate::trees::TreeError;

/// How much of the end of a check's output is kept: enough for an agent to see what failed.
const KEPT_LINES: usize = 60;
const KEPT_BYTES: usize = 8 * 1024;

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
    /// A command changed the assigned tree.
    WorkChanged(String),
}

/// Runs checks, in the environment an agent gets, since they run the code it wrote.
pub struct Checker<'a> {
    environment: Environment<'a>,
    grace: Duration,
    stop: Arc<AtomicBool>,
}

impl<'a> Checker<'a> {
    /// Runs checks with `environment`, giving one whose time is up, or that `stop` stops, `grace`
    /// to end by itself.
    pub fn new(environment: Environment<'a>, grace: Duration, stop: Arc<AtomicBool>) -> Self {
        Self {
            environment,
            grace,
            stop,
        }
    }

    /// Runs every one of `commands` at `place`, the ones after a failed one too, so that an agent
    /// is told everything that is wrong at once; for `time` at most, all of them together.
    pub fn run(&self, commands: &[CheckCommand], place: Place<'_>, time: Duration) -> Checked {
        self.run_stage(commands, place, time, None, || Ok(()))
    }

    pub(crate) fn run_stage(
        &self,
        commands: &[CheckCommand],
        place: Place<'_>,
        time: Duration,
        evidence_head: Option<&CommitSha>,
        verify_tree: impl Fn() -> Result<(), TreeError>,
    ) -> Checked {
        let started = Instant::now();
        let mut checks = Vec::new();
        let mut outcome = None;
        for command in commands {
            let left = time.saturating_sub(started.elapsed());
            if self.stop.load(Ordering::Relaxed) {
                outcome = Some(CheckedOutcome::Stopped);
                break;
            }
            if left.is_zero() {
                outcome = Some(CheckedOutcome::OutOfTime);
                break;
            }
            match self.one(command, place, left, evidence_head) {
                Ok(Ok(check)) => checks.push(check),
                Ok(Err(ended)) => outcome = Some(ended),
                Err(error) => {
                    outcome = Some(CheckedOutcome::NotRun(format!(
                        "The check '{}' could not be run: {error}",
                        command.name
                    )));
                }
            }
            if let Err(error) = verify_tree() {
                outcome = Some(CheckedOutcome::WorkChanged(error.diagnostic().to_owned()));
            }
            if outcome.is_some() {
                break;
            }
        }
        Checked {
            took: started.elapsed(),
            outcome: outcome.unwrap_or_else(|| match Checks::new(checks) {
                Ok(checks) => CheckedOutcome::Ran(checks),
                Err(error) => CheckedOutcome::NotRun(error.to_string()),
            }),
        }
    }

    /// Runs one check; how the checks end when it did not end by itself.
    fn one(
        &self,
        check: &CheckCommand,
        place: Place<'_>,
        time: Duration,
        evidence_head: Option<&CommitSha>,
    ) -> io::Result<Result<Check, CheckedOutcome>> {
        let cwd = if evidence_head.is_some() {
            let records = place.records.canonicalize()?;
            if records.starts_with(place.tree.canonicalize()?) {
                return Err(io::Error::other(
                    "evidence commands need a directory outside the tree",
                ));
            }
            records
        } else {
            place.tree.to_path_buf()
        };
        let log = place.records.join("check");
        let output = private_record(&log)?;
        let mut command = Command::new("sh");
        command
            .arg("-c")
            .arg(&check.command)
            .current_dir(cwd)
            .env_clear()
            .envs(self.environment.of_command(place.run, &[]))
            .env_remove("YW_CHECKED_SHA")
            .stdin(Stdio::null())
            .stdout(output.try_clone()?)
            .stderr(output);
        if let Some(head) = evidence_head {
            command.env("YW_CHECKED_SHA", head.as_str());
        }
        let mut child = command.spawn()?;
        let status = match follow(&mut child, time, self.grace, &self.stop)? {
            Ended::Exited(status) => status,
            Ended::OutOfTime => return Ok(Err(CheckedOutcome::OutOfTime)),
            Ended::Stopped => return Ok(Err(CheckedOutcome::Stopped)),
        };
        Ok(Ok(Check {
            name: check.name.clone(),
            passed: status.success(),
            output: end_of(&log)?,
        }))
    }
}

/// The last lines of what a check printed.
fn end_of(log: &Path) -> io::Result<String> {
    Ok(last_lines(&fs::read(log)?))
}

/// The end of an output, as much of it as an agent is told.
pub(crate) fn last_lines(bytes: &[u8]) -> String {
    let tail = &bytes[bytes.len().saturating_sub(KEPT_BYTES)..];
    let text = String::from_utf8_lossy(tail);
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(KEPT_LINES)..].join("\n")
}
