//! Having an agent's work judged by the checks that the settings ask for.

mod by_command;
mod by_extension;
mod by_hand;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use yw_domain::commit::CommitSha;
use yw_run::{Check, Checks, ExecutorName, Expect, StepCommand};

use by_command::ByCommand;
use by_extension::ByExtension;
pub(crate) use by_extension::Work;
pub use by_hand::{CameByHand, CheckByHand, ChecksByHand};

use crate::commands::{Commands, Unfinished};
use crate::environment::Environment;
use crate::executors::Executors;
use crate::launch::Place;
use crate::settings::{CheckCommand, ExtensionCheck};
use crate::trees::TreeError;

/// How much of the end of a check's output is kept: enough for an agent to see what failed.
const KEPT_LINES: usize = 60;
const KEPT_BYTES: usize = 8 * 1024;

/// How long a judge that says nothing of the work now is left alone before it is asked again, each time.
pub(crate) const WAITS: [Duration; 2] = [Duration::from_secs(60), Duration::from_secs(5 * 60)];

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
    /// Git would take what was copied into the tree since a command ran. The work is whole in its
    /// commits; the sentence names the files.
    NotIgnored(String),
}

impl CheckedOutcome {
    /// How the work ends of which `what`, a command by its name, said nothing.
    pub(crate) fn of(unfinished: Unfinished, what: &str) -> Self {
        match unfinished {
            Unfinished::OwnTimeUp(_) | Unfinished::OutOfTime => Self::OutOfTime,
            Unfinished::Stopped => Self::Stopped,
            Unfinished::NotRun(error) => Self::NotRun(format!("{what} could not be run: {error}")),
            Unfinished::NoPlace(why) | Unfinished::Unfit(why) => {
                Self::HeldUp(format!("{what} was not run: {why}"))
            }
            Unfinished::WorkChanged(error) => {
                let why = error.diagnostic().into_owned();
                if matches!(error, TreeError::NotIgnored { .. }) {
                    Self::NotIgnored(why)
                } else {
                    Self::WorkChanged(why)
                }
            }
        }
    }
}

/// A command that judges the work, whoever asks for it.
pub(crate) struct Ordered<'c> {
    /// What a person calls it.
    name: &'c str,
    /// What is run.
    command: &'c str,
    /// The place that it runs in instead of this machine.
    on: Option<&'c ExecutorName>,
}

impl<'c> From<&'c CheckCommand> for Ordered<'c> {
    fn from(check: &'c CheckCommand) -> Self {
        Self {
            name: &check.name,
            command: &check.command,
            on: check.on.as_ref(),
        }
    }
}

impl<'c> From<&'c StepCommand> for Ordered<'c> {
    fn from(own: &'c StepCommand) -> Self {
        Self {
            name: &own.name,
            command: &own.command,
            on: own.on.as_ref(),
        }
    }
}

/// Runs checks, in the environment an agent gets, since they run the code it wrote.
pub struct Checker<'a> {
    commands: Commands<'a>,
    waits: Vec<Duration>,
}

impl<'a> Checker<'a> {
    /// Runs checks with `environment`, giving one whose time is up, or that `stop` stops, `grace`
    /// to end by itself.
    pub fn new(environment: Environment<'a>, grace: Duration, stop: Arc<AtomicBool>) -> Self {
        Self {
            commands: Commands::new(environment, grace, stop),
            waits: WAITS.to_vec(),
        }
    }

    /// Has these `executors` run the commands that are for another place than this machine. Without them
    /// such a command is not run.
    #[must_use]
    pub fn with_executors(mut self, executors: &'a Executors<'a>) -> Self {
        self.commands = self.commands.with_executors(executors);
        self
    }

    /// Asks a judge that says nothing of the work again after each of `waits`, in place of the usual ones.
    #[must_use]
    pub fn trying_again_after(mut self, waits: Vec<Duration>) -> Self {
        self.waits = waits;
        self
    }

    /// What runs its commands.
    pub(crate) const fn commands(&self) -> &Commands<'a> {
        &self.commands
    }

    /// How long a judge that says nothing of the work is left alone before it is asked again, each time.
    pub(crate) fn waits(&self) -> &[Duration] {
        &self.waits
    }

    /// Runs every one of `commands` at `place`, the ones after a failed one too, so that an agent
    /// is told everything that is wrong at once; for `time` at most, all of them together.
    pub fn run(&self, commands: &[CheckCommand], place: Place<'_>, time: Duration) -> Checked {
        let judges = self.judges_of(commands, Expect::Pass, None);
        self.run_stage(&judges, place, time, &|| Ok(()))
    }

    /// These `commands` as judges, each of which has to end as `expect` says for the work to pass. They look
    /// for evidence of the commit `evidence_head` outside the tree, or judge the tree when there is none.
    pub(crate) fn judges_of<'j>(
        &'j self,
        commands: &'j [CheckCommand],
        expect: Expect,
        evidence_head: Option<&'j CommitSha>,
    ) -> Vec<Box<dyn Judge + 'j>> {
        let judge = |check: &'j CheckCommand| self.by_command(check.into(), expect, evidence_head);
        commands.iter().map(judge).collect()
    }

    /// The judge that this command is.
    pub(crate) fn by_command<'j>(
        &'j self,
        Ordered { name, command, on }: Ordered<'j>,
        expect: Expect,
        evidence_head: Option<&'j CommitSha>,
    ) -> Box<dyn Judge + 'j> {
        Box::new(ByCommand {
            commands: &self.commands,
            name,
            command,
            on,
            expect,
            evidence_head,
        })
    }

    /// The judge that the program is which this `check` names, for this `work`.
    pub(crate) fn by_extension<'j>(
        &'j self,
        check: &'j ExtensionCheck,
        work: Work<'j>,
    ) -> Box<dyn Judge + 'j> {
        Box::new(ByExtension {
            commands: &self.commands,
            check,
            work,
        })
    }

    /// Has every one of the `judges` judge the work at `place`, for `time` at most, all of them together.
    /// `verify_tree` says after each whether the tree is still what it was.
    pub(crate) fn run_stage(
        &self,
        judges: &[Box<dyn Judge + '_>],
        place: Place<'_>,
        time: Duration,
        verify_tree: &dyn Fn() -> Result<(), TreeError>,
    ) -> Checked {
        let started = Instant::now();
        let left = || time.saturating_sub(started.elapsed());
        let judged = judges.iter().map(|judge| {
            self.judged(judge.as_ref(), || Sitting {
                place,
                left: left(),
                verify_tree,
            })
        });
        let judged: Result<Vec<Check>, CheckedOutcome> = judged.collect();
        Checked {
            took: started.elapsed(),
            outcome: match judged.map(Checks::new) {
                Ok(Ok(checks)) => CheckedOutcome::Ran(checks),
                Ok(Err(error)) => CheckedOutcome::NotRun(error.to_string()),
                Err(ended) => ended,
            },
        }
    }

    /// What a `judge` says of the work, asked again while it says nothing of it now; how the checks end when
    /// it never does.
    fn judged<'s>(
        &self,
        judge: &dyn Judge,
        sitting: impl Fn() -> Sitting<'s>,
    ) -> Result<Check, CheckedOutcome> {
        let mut waits = self.waits.iter();
        loop {
            let why = match judge.judge(&sitting())? {
                Said::Judged(check) => return Ok(check),
                Said::Nothing(why) => return Err(CheckedOutcome::HeldUp(why)),
                Said::NothingNow(why) => why,
            };
            let Some(wait) = waits.next() else {
                return Err(CheckedOutcome::HeldUp(why));
            };
            self.commands.pause((*wait).min(sitting().left));
        }
    }
}

/// What judges the work in one check.
pub(crate) trait Judge {
    /// Judges the work once; how the checks end when it could not come to its end.
    fn judge(&self, sitting: &Sitting<'_>) -> Result<Said, CheckedOutcome>;
}

/// The work as a judge gets it once.
pub(crate) struct Sitting<'s> {
    /// Where it lies.
    pub(crate) place: Place<'s>,
    /// How long the judge may take.
    pub(crate) left: Duration,
    /// Whether the tree is still what it was.
    pub(crate) verify_tree: &'s dyn Fn() -> Result<(), TreeError>,
}

/// What a judge said.
pub(crate) enum Said {
    /// Whether the work holds.
    Judged(Check),
    /// Nothing about the work this time. The sentence is what a person is told when it says so each time.
    NothingNow(String),
    /// Nothing about the work, and asking again changes nothing. The sentence says why.
    Nothing(String),
}

/// The end of an output, as much of it as an agent is told.
pub(crate) fn last_lines(bytes: &[u8]) -> String {
    let tail = &bytes[bytes.len().saturating_sub(KEPT_BYTES)..];
    let text = String::from_utf8_lossy(tail);
    let lines: Vec<&str> = text.lines().collect();
    lines[lines.len().saturating_sub(KEPT_LINES)..].join("\n")
}
