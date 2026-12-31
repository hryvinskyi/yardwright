//! The trials of a candidate: git joins its changes, and the commands of the project run on the result, in
//! one tree for all of them.

use std::io;
use std::os::unix::process::ExitStatusExt as _;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use thiserror::Error;

use yw_candidate::{
    Ahead, Attempt, Candidate, CandidateId, Joined, Outcome, Revision, Step, StepEnd, StepRan,
    Tree, Trial, Trials,
};
use yw_domain::commit::CommitSha;
use yw_domain::settings::format_duration;
use yw_run::output::{OutputEnd, OutputStage};

use crate::checks::WAITS;
use crate::commands::{Commands, NOT_THE_WORK, ShellCommand, Unfinished};
use crate::environment::{Environment, Owner};
use crate::launch::{Agents, Place};
use crate::outputs::StageRecords;
use crate::trees::{Assembled, Assembly, TreeError, Trees};

/// The exit statuses by which a shell says that a program could not be started or was not found.
const NOT_STARTED: [i32; 2] = [126, 127];

/// Hears of the trials while they go on.
pub trait Follows {
    /// A trial begins.
    fn begins(&mut self, attempt: &Attempt<'_>);

    /// A command of it ended.
    fn ran(&mut self, step: &StepRan);

    /// The changes are about to be narrowed down.
    fn narrows(&mut self, ahead: &Ahead);

    /// Keeps a trial that ended.
    ///
    /// # Errors
    /// It cannot be written down.
    fn keep(&mut self, trial: &Trial) -> io::Result<()>;
}

/// Why no more trials are made.
#[derive(Debug, Error)]
pub enum GaveUp {
    /// A person stopped them.
    #[error("the trials were stopped")]
    Stopped,
    /// What a trial showed would be lost.
    #[error("a trial could not be written down: {0}")]
    NotKept(io::Error),
}

/// Why a trial has no more to say.
enum CutShort {
    /// A person stopped it.
    Stopped,
    /// Something was not there that every trial needs.
    NoAnswer(String),
}

impl From<TreeError> for CutShort {
    fn from(error: TreeError) -> Self {
        if matches!(error, TreeError::RemoteStopped) {
            Self::Stopped
        } else {
            Self::NoAnswer(error.to_string())
        }
    }
}

/// What a command said by the way it ended.
enum Said {
    Ended(StepEnd),
    /// Something other than the changes made it fail.
    NotTheChanges,
}

/// Where the trials of a candidate run, and for how long.
pub struct Bounds {
    /// Where their tree is made, outside the checkout.
    pub tree: PathBuf,
    /// The directory for what the commands print.
    pub records: PathBuf,
    /// When all of them have to be over.
    pub deadline: Instant,
    /// Raised when a person stops them.
    pub stop: Arc<AtomicBool>,
}

/// Makes the trials of a candidate.
pub struct TreeTrials<'a> {
    trees: &'a Trees,
    assembly: Assembly<'a>,
    commands: Commands<'a>,
    waits: Vec<Duration>,
    candidate: &'a Candidate,
    id: &'a CandidateId,
    tree: PathBuf,
    is_tree_there: bool,
    records: PathBuf,
    deadline: Instant,
    follower: &'a mut dyn Follows,
}

impl<'a> TreeTrials<'a> {
    /// For the `candidate`, which is known by `id`, among the commits of `trees`. Its commands get
    /// `environment`.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot join commits here.
    pub fn new(
        trees: &'a Trees,
        environment: Environment<'a>,
        candidate: (&'a Candidate, &'a CandidateId),
        bounds: Bounds,
        follower: &'a mut dyn Follows,
    ) -> Result<Self, TreeError> {
        let (candidate, id) = candidate;
        let Bounds {
            tree,
            records,
            deadline,
            stop,
        } = bounds;
        Ok(Self {
            trees,
            assembly: trees.assembly()?,
            commands: Commands::new(environment, Agents::GRACE, stop),
            waits: WAITS.to_vec(),
            candidate,
            id,
            tree,
            is_tree_there: false,
            records,
            deadline,
            follower,
        })
    }

    /// Runs a command that blames something other than the changes again after each of `waits`, in place
    /// of the usual ones.
    #[must_use]
    pub fn trying_again_after(mut self, waits: Vec<Duration>) -> Self {
        self.waits = waits;
        self
    }

    /// Removes the tree with all that is in it.
    ///
    /// # Errors
    /// [`TreeError`] when git cannot.
    pub fn close(mut self) -> Result<(), TreeError> {
        self.remove_tree()
    }

    fn remove_tree(&mut self) -> Result<(), TreeError> {
        if self.is_tree_there {
            self.trees.discard(&self.tree)?;
            self.is_tree_there = false;
        }
        Ok(())
    }

    fn left(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    /// What `changes` make together on the base, or which of them does not join those before it.
    fn joined(&self, changes: &[Joined]) -> Result<Result<CommitSha, Outcome>, CutShort> {
        let mut at = commit_of(self.candidate.base())?;
        for change in changes {
            match self.assembly.join(&at, &commit_of(&change.revision)?)? {
                Assembled::At(commit) => at = commit,
                Assembled::Conflict(files) => {
                    return Ok(Err(Outcome::Conflict {
                        change: change.name.clone(),
                        files,
                    }));
                }
            }
        }
        Ok(Ok(at))
    }

    /// Has the tree hold the commit `at`, and of the trials before it what `tree` says.
    fn stand_at(&mut self, at: &CommitSha, tree: Tree) -> Result<(), TreeError> {
        match tree {
            Tree::Used if self.is_tree_there => return self.trees.turn_to(&self.tree, at),
            Tree::Used | Tree::Clean => self.remove_tree()?,
        }
        // A tree whose making fails half way is there too.
        self.is_tree_there = true;
        self.trees.open(&self.tree, at)
    }

    /// Runs the commands on the commit `at` in the trial of this `number`.
    fn steps(&mut self, at: &CommitSha, number: u32) -> Result<Vec<StepRan>, CutShort> {
        let scenario = self.candidate.scenario();
        let mut ran = Vec::new();
        let records = self.records_of(number, "prepare", OutputStage::Preparing)?;
        let last = scenario.prepare().len();
        for (place, step) in (1..).zip(scenario.prepare()) {
            // Until all of them ran, a submodule may still stand where the trial before had it.
            let step = self.step(step, &records, (place == last).then_some(at))?;
            let has_passed = step.end == StepEnd::Passed;
            ran.push(step);
            if !has_passed {
                return Ok(ran);
            }
        }
        let records = self.records_of(number, "checks", OutputStage::Checking)?;
        for step in scenario.checks() {
            ran.push(self.step(step, &records, Some(at))?);
        }
        Ok(ran)
    }

    fn records_of(
        &self,
        number: u32,
        of: &str,
        stage: OutputStage,
    ) -> Result<StageRecords, CutShort> {
        StageRecords::make(&self.records, format!("{number}-{of}"), stage, number)
            .map_err(|error| CutShort::NoAnswer(format!("nothing can be written down: {error}")))
    }

    /// Runs one command. After it the tree has to hold the commit `at` still, where one is given.
    fn step(
        &mut self,
        step: &Step,
        records: &StageRecords,
        at: Option<&CommitSha>,
    ) -> Result<StepRan, CutShort> {
        let started = Instant::now();
        let mut waits = self.waits.clone().into_iter();
        let (mut end, printed) = loop {
            match self.follow(step, records)? {
                (Said::Ended(end), printed) => break (end, printed),
                (Said::NotTheChanges, printed) => {
                    let Some(wait) = waits.next() else {
                        return Err(CutShort::NoAnswer(format!(
                            "'{}' says each time that something other than the changes made it fail \
                             (exit status {NOT_THE_WORK}). What it printed is in {}",
                            step.name,
                            printed.display()
                        )));
                    };
                    self.commands.pause(wait.min(self.left()));
                }
            }
        };
        if let Some(at) = at
            && !self.trees.still_holds(&self.tree, at)?
        {
            if end == StepEnd::Passed {
                end = StepEnd::Failed {
                    how: "it changed what git tracks, so what it says is not about these changes"
                        .to_owned(),
                };
            }
            // The next command is to judge the changes, and not what this one made of them.
            self.trees.turn_to(&self.tree, at)?;
        }
        let output = printed.strip_prefix(&self.records).unwrap_or(&printed);
        let ran = StepRan {
            step: step.name.clone(),
            end,
            took_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            output: Some(output.to_string_lossy().into_owned()),
        };
        self.follower.ran(&ran);
        Ok(ran)
    }

    /// Runs one command once: what it said, and the file with what it printed.
    fn follow(&self, step: &Step, records: &StageRecords) -> Result<(Said, PathBuf), CutShort> {
        let command = ShellCommand {
            program: &step.name,
            kind: "output",
            command: &step.command,
            variables: &[],
            evidence_head: None,
            time: step.timeout_ms.map(Duration::from_millis),
        };
        let place = Place {
            owner: Owner::candidate(self.id),
            tree: &self.tree,
            records,
        };
        let listed = |status| match said_by(status) {
            Said::Ended(StepEnd::Passed) => OutputEnd::Passed,
            Said::Ended(StepEnd::NotStarted | StepEnd::Failed { .. }) => OutputEnd::Failed,
            Said::NotTheChanges => OutputEnd::Disturbed,
        };
        let ran = self
            .commands
            .run(&command, place, self.left(), listed, || Ok(()));
        match ran {
            Ok(ran) => Ok((said_by(ran.status), ran.printed)),
            Err(Unfinished::OwnTimeUp(printed)) => {
                let time = command.time.and_then(|time| time.try_into().ok());
                let time = time.map(format_duration).unwrap_or_default();
                let how = format!("it did not end within {time}");
                Ok((Said::Ended(StepEnd::Failed { how }), printed))
            }
            Err(Unfinished::Stopped) => Err(CutShort::Stopped),
            Err(Unfinished::OutOfTime) => Err(CutShort::NoAnswer(format!(
                "the time for all trials was up before '{}' ended",
                step.name
            ))),
            Err(Unfinished::NotRun(error)) => Err(CutShort::NoAnswer(format!(
                "'{}' could not be run: {error}",
                step.name
            ))),
            Err(Unfinished::WorkChanged(error)) => Err(error.into()),
        }
    }

    fn try_it(&mut self, attempt: &Attempt<'_>) -> Result<Outcome, CutShort> {
        let at = match self.joined(attempt.changes)? {
            Ok(at) => at,
            Err(conflict) => return Ok(conflict),
        };
        self.stand_at(&at, attempt.tree)?;
        let steps = self.steps(&at, attempt.number)?;
        let commit = revision_of(&at)?;
        Ok(Outcome::Ran { commit, steps })
    }

    fn join_them(&self, changes: &[Joined]) -> Result<Outcome, CutShort> {
        match self.joined(changes)? {
            Ok(at) => Ok(Outcome::Joined {
                commit: revision_of(&at)?,
            }),
            Err(conflict) => Ok(conflict),
        }
    }
}

/// What a trial showed that ended as `ended` says.
fn shown(ended: Result<Outcome, CutShort>) -> Result<Outcome, GaveUp> {
    match ended {
        Ok(outcome) => Ok(outcome),
        Err(CutShort::NoAnswer(why)) => Ok(Outcome::NoAnswer { why }),
        Err(CutShort::Stopped) => Err(GaveUp::Stopped),
    }
}

impl Trials for TreeTrials<'_> {
    type Error = GaveUp;

    fn run(&mut self, attempt: &Attempt<'_>) -> Result<Outcome, GaveUp> {
        self.follower.begins(attempt);
        shown(self.try_it(attempt))
    }

    fn join(&mut self, attempt: &Attempt<'_>) -> Result<Outcome, GaveUp> {
        if self.commands.is_stopped() {
            return Err(GaveUp::Stopped);
        }
        shown(self.join_them(attempt.changes))
    }

    fn keep(&mut self, trial: &Trial) -> Result<(), GaveUp> {
        self.follower.keep(trial).map_err(GaveUp::NotKept)
    }

    fn is_time_up(&self) -> bool {
        self.left().is_zero()
    }

    fn narrows(&mut self, ahead: &Ahead) {
        self.follower.narrows(ahead);
    }
}

/// What a command says that ended with `status`.
fn said_by(status: ExitStatus) -> Said {
    let how = match status.code() {
        Some(0) => return Said::Ended(StepEnd::Passed),
        Some(NOT_THE_WORK) => return Said::NotTheChanges,
        Some(code) if NOT_STARTED.contains(&code) => return Said::Ended(StepEnd::NotStarted),
        Some(code) => format!("exit status {code}"),
        None => status.signal().map_or_else(
            || status.to_string(),
            |signal| format!("it was ended by signal {signal}"),
        ),
    };
    Said::Ended(StepEnd::Failed { how })
}

/// The same commit as the trees name it.
pub(super) fn commit_of(revision: &Revision) -> Result<CommitSha, TreeError> {
    Ok(CommitSha::parse_full(revision.as_str())?)
}

/// The same commit as a candidate names it.
pub(super) fn revision_of(commit: &CommitSha) -> Result<Revision, TreeError> {
    Revision::parse(commit.as_str())
        .map_err(|_| TreeError::Unreadable("which commit the changes make"))
}
