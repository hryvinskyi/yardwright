//! Which runs a change of a machine's settings stands in the way of, and when it is made all the same.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::CommandsPart;
use crate::run::RunKey;

/// Why a run would not end as it should once the settings changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyInTheWay {
    /// It compares the commands with those it began with. A run at work that comes to publish while they differ
    /// ends and publishes nothing, also when they are put back later: its work stays on its branch. One
    /// that was interrupted or waits for a person goes on once they are again what they were, and not
    /// before.
    Compares,
    /// A `yw` leads it that does not know a key which the change brings into the file, and reads no file
    /// that has it.
    LedByAnOlderYw,
    /// It works in a tree of its own, and there is to be a pool, whose worktrees every run has to work in.
    /// Like one that compares, it publishes nothing while there is a pool.
    OwnTree,
    /// An agent of it began with a variable that is to be gone, or that is to be empty while the run sends
    /// it in a header. While that is so, the run does not go on once it is interrupted or has waited for a
    /// person. A process at work ends it and publishes as ever.
    HoldsVariable,
    /// An agent of it began with a tool server that it sends a header, and that is to have another address,
    /// other headers or no place in the file. The run stops as one that holds a variable does, until the
    /// server is again what it was.
    HoldsServer,
}

/// The runs in the way of a change, one at least, each with why it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RunsFields", into = "RunsFields")]
pub struct RunsInTheWay(BTreeMap<RunKey, WhyInTheWay>);

/// Why a list is not the runs in the way of a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the runs in the way of a change are one at least, each named once")]
pub struct RunsInTheWayError;

impl RunsInTheWay {
    /// The runs, by their keys.
    pub const fn all(&self) -> &BTreeMap<RunKey, WhyInTheWay> {
        &self.0
    }

    /// The runs `in_the_way` of a change that is made `despite` the ones a person named.
    ///
    /// # Errors
    /// All of them, when one was not named.
    pub(crate) fn unless_named(
        in_the_way: BTreeMap<RunKey, WhyInTheWay>,
        despite: &BTreeSet<RunKey>,
    ) -> Result<BTreeSet<RunKey>, Self> {
        if in_the_way.keys().all(|run| despite.contains(run)) {
            Ok(in_the_way.into_keys().collect())
        } else {
            Err(Self(in_the_way))
        }
    }
}

/// The runs in the way of a change as they travel, in the order of their keys.
#[derive(Serialize, Deserialize)]
struct RunsFields {
    runs: Vec<RunFields>,
}

#[derive(Serialize, Deserialize)]
struct RunFields {
    run: RunKey,
    why: WhyInTheWay,
}

impl TryFrom<RunsFields> for RunsInTheWay {
    type Error = RunsInTheWayError;

    fn try_from(fields: RunsFields) -> Result<Self, Self::Error> {
        let named = fields.runs.len();
        let runs: BTreeMap<_, _> = fields
            .runs
            .into_iter()
            .map(|run| (run.run, run.why))
            .collect();
        if runs.is_empty() || runs.len() != named {
            return Err(RunsInTheWayError);
        }
        Ok(Self(runs))
    }
}

impl From<RunsInTheWay> for RunsFields {
    fn from(runs: RunsInTheWay) -> Self {
        let runs = runs.0.into_iter();
        Self {
            runs: runs.map(|(run, why)| RunFields { run, why }).collect(),
        }
    }
}

/// Whether a run compares the part with the one it began with. It keeps its own of the others.
const fn is_compared(part: CommandsPart) -> bool {
    match part {
        CommandsPart::Prepare
        | CommandsPart::Checks
        | CommandsPart::BeforePush
        | CommandsPart::Commands
        | CommandsPart::Variables => true,
        CommandsPart::CleanUp | CommandsPart::Copy => false,
    }
}

/// The runs of a repository that are not over: at work, waiting for a person, or with an open pull
/// request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnfinishedRuns {
    /// All of them, each with the parts in which the file says something else after the change than the
    /// run began with.
    pub all: BTreeMap<RunKey, BTreeSet<CommandsPart>>,
    /// Those of them that a `yw` leads that knows neither `copy` nor `clean_up`.
    pub led_by_an_older_yw: BTreeSet<RunKey>,
}

/// What a change does to the file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandsChange {
    /// The parts that say something else after it.
    pub parts: BTreeSet<CommandsPart>,
    /// The parts whose key is in the file after it and was not before.
    pub new_keys: BTreeSet<CommandsPart>,
}

impl CommandsChange {
    /// Whether the change is made beside these `runs`, asked for by a person who takes it that the ones
    /// they name in `despite` are in its way: the runs that are and were named.
    ///
    /// # Errors
    /// Every run in the way, when one of them was not named.
    pub fn made_despite(
        &self,
        runs: &UnfinishedRuns,
        despite: &BTreeSet<RunKey>,
    ) -> Result<BTreeSet<RunKey>, RunsInTheWay> {
        RunsInTheWay::unless_named(self.in_the_way(runs), despite)
    }

    /// The runs in its way. One that has again what it began with is not, though the change moves what it
    /// compares. One that an older yw leads does not even read the file, so that is what is said of it.
    fn in_the_way(&self, runs: &UnfinishedRuns) -> BTreeMap<RunKey, WhyInTheWay> {
        let has_compared = |parts: &BTreeSet<_>| parts.iter().any(|part| is_compared(*part));
        let moves_compared = has_compared(&self.parts);
        let is_unread = self
            .new_keys
            .iter()
            .any(|part| !part.is_known_to_every_yw());
        let why = |run: &RunKey, differs: &BTreeSet<CommandsPart>| {
            if is_unread && runs.led_by_an_older_yw.contains(run) {
                Some(WhyInTheWay::LedByAnOlderYw)
            } else {
                (moves_compared && has_compared(differs)).then_some(WhyInTheWay::Compares)
            }
        };
        let runs = runs.all.iter();
        runs.filter_map(|(run, differs)| Some((run.clone(), why(run, differs)?)))
            .collect()
    }
}
