//! What came of checking a candidate, as its machine tells it to the person whose machine it is.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use thiserror::Error;
use time::OffsetDateTime;

use super::lists::{FirstOf, Picked, ShortLine};
use super::tail::OutputTail;
use super::trial::{ReportedTrial, ReportedVerdict};
use crate::commit::{CommitSha, read_full, read_full_if_any};
use crate::item::{ExternalRef, ItemKey};
use crate::proposal::CandidateDigest;
use crate::run::bounded::at_most;
use crate::run::foreign_line::ForeignLine;

/// What came of checking a candidate. Every change that it names by a place is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "ReportedCandidate")]
pub struct CandidateReport(ReportedCandidate);

/// Why something is no report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ReportError {
    /// A place has no change.
    #[error("it names a change by a place that it does not have")]
    NoSuchChange,
}

impl CandidateReport {
    /// The report that says what `told` does.
    ///
    /// # Errors
    /// [`ReportError::NoSuchChange`] when it names a change by a place that has none.
    pub fn new(told: ReportedCandidate) -> Result<Self, ReportError> {
        let is_there = |place: u16| usize::from(place) < told.changes.len();
        if told.places().into_iter().all(is_there) {
            Ok(Self(told))
        } else {
            Err(ReportError::NoSuchChange)
        }
    }

    /// All that it says.
    pub const fn told(&self) -> &ReportedCandidate {
        &self.0
    }
}

impl TryFrom<ReportedCandidate> for CandidateReport {
    type Error = ReportError;

    fn try_from(told: ReportedCandidate) -> Result<Self, ReportError> {
        Self::new(told)
    }
}

/// What a report says. The commands of the project are never part of it, only what they are called. A change is
/// named by its place in [`Self::changes`], from 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportedCandidate {
    /// The candidate.
    pub candidate: CandidateDigest,
    /// The scenario it was made by.
    pub name: ForeignLine,
    /// Who gets it.
    pub recipient: ForeignLine,
    /// What its changes are joined to.
    pub base: ReportedBase,
    /// The commit that all its changes make together, once they were joined.
    #[serde(default, deserialize_with = "read_full_if_any")]
    pub commit: Option<CommitSha>,
    /// Its changes, in the order in which they are joined: [`Self::MAX_CHANGES`] at most.
    #[serde(deserialize_with = "at_most::<{ ReportedCandidate::MAX_CHANGES }, _, _>")]
    pub changes: Vec<ReportedChange>,
    /// Which of them cannot be joined without another.
    pub needs: FirstOf<ReportedNeed, 100>,
    /// How much is known of what their work items wait for.
    pub blockers: BlockersKnown,
    /// Changes that were named and that the base holds already.
    pub in_base: FirstOf<ShortLine, 50>,
    /// Changes that the person left out.
    pub left_out: FirstOf<LeftOutChange, 50>,
    /// What the commands are called that make a tree ready.
    pub prepared_by: FirstOf<ShortLine, 20>,
    /// What the commands are called that judge it.
    pub checked_by: FirstOf<ShortLine, 20>,
    /// How many trials it may take.
    pub most_trials: u32,
    /// How many minutes it may take, rounded up.
    pub minutes: u32,
    /// Where it was checked.
    pub machine: ReportedMachine,
    /// When the first trial began.
    #[serde(with = "time::serde::rfc3339")]
    pub began_at: OffsetDateTime,
    /// When the last one ended.
    #[serde(with = "time::serde::rfc3339::option")]
    pub tried_at: Option<OffsetDateTime>,
    /// The last trials, in their order: [`Self::MAX_TRIALS`] at most.
    #[serde(deserialize_with = "at_most::<{ ReportedCandidate::MAX_TRIALS }, _, _>")]
    pub trials: Vec<ReportedTrial>,
    /// How many there were before those.
    pub earlier_trials: u32,
    /// Whether it holds; `None` until that is known.
    pub verdict: Option<ReportedVerdict>,
    /// What commands that failed printed last: [`Self::MAX_PRINTED`] at most.
    #[serde(deserialize_with = "at_most::<{ ReportedCandidate::MAX_PRINTED }, _, _>")]
    pub printed: Vec<PrintedTail>,
    /// The commands of Git that make the tree in which the failure shows: [`Self::MAX_LINES`] at most, and none
    /// when it takes more.
    #[serde(deserialize_with = "at_most::<{ ReportedCandidate::MAX_LINES }, _, _>")]
    pub reproduce: Vec<ForeignLine>,
    /// Whether trials are left that would tell more.
    pub may_go_on: bool,
    /// Whether what its changes do can be written on a work item.
    pub has_items: bool,
}

impl ReportedCandidate {
    /// The most changes.
    pub const MAX_CHANGES: usize = Picked::<u16>::MAX;

    /// The most trials.
    pub const MAX_TRIALS: usize = 100;

    /// The most commands whose last lines are told.
    pub const MAX_PRINTED: usize = 5;

    /// The most lines of what makes the failure show.
    pub const MAX_LINES: usize = 20;

    /// Every place by which it names a change.
    fn places(&self) -> Vec<u16> {
        let needs = self.needs.first().iter();
        let mut places: Vec<u16> = needs.flat_map(|need| [need.change, need.needs]).collect();
        for change in self.left_out.first() {
            places.extend(change.brought_by.first());
        }
        for trial in &self.trials {
            places.extend(&trial.changes);
            places.extend(trial.outcome.place());
        }
        places.extend(self.verdict.iter().flat_map(ReportedVerdict::places));
        places
    }
}

/// What the changes of a candidate are joined to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportedBase {
    /// What it is called.
    pub name: ForeignLine,
    /// The commit that this name stood for.
    #[serde(deserialize_with = "read_full")]
    pub commit: CommitSha,
}

/// A change of a candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportedChange {
    /// What the project calls it.
    pub name: ShortLine,
    /// The commit that brings it.
    #[serde(deserialize_with = "read_full")]
    pub revision: CommitSha,
    /// What it is about. It may be empty.
    pub title: ShortLine,
    /// The work item it was made for.
    #[serde(default, serialize_with = "write_item", deserialize_with = "read_item")]
    pub item: Option<ItemKey>,
    /// How many commits it adds.
    pub adds: u32,
}

/// Writes how a work item is named.
fn write_item<S: Serializer>(item: &Option<ItemKey>, to: S) -> Result<S::Ok, S::Error> {
    item.as_ref().map(ToString::to_string).serialize(to)
}

/// Reads how a work item is named, with nothing hidden in it.
fn read_item<'de, D: Deserializer<'de>>(from: D) -> Result<Option<ItemKey>, D::Error> {
    let Some(text) = Option::<String>::deserialize(from)? else {
        return Ok(None);
    };
    let key = ItemKey::parse(&text).map_err(D::Error::custom)?;
    if let ItemKey::External(_) = key {
        ExternalRef::parse_seen(&text).map_err(D::Error::custom)?;
    }
    Ok(Some(key))
}

/// A change that cannot be joined without another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportedNeed {
    /// The change.
    pub change: u16,
    /// The one it needs.
    pub needs: u16,
    /// What this is known from.
    pub known_from: ShortLine,
}

/// How much is known of what the work items of changes wait for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlockersKnown {
    /// No change names its item.
    NoItems,
    /// Everything.
    All,
    /// The server told of some of them only.
    Some,
}

/// A change that was left out. Another one can bring some of its commits all the same.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftOutChange {
    /// What the project calls it.
    pub name: ShortLine,
    /// How many commits it would bring.
    pub commits: u32,
    /// How many of these go out all the same.
    pub still_in: u32,
    /// The changes that bring them.
    pub brought_by: FirstOf<u16, 20>,
}

/// What a result may depend on beside the candidate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportedMachine {
    /// What the machine is called.
    pub name: ForeignLine,
    /// Its system and the kind of its processor.
    pub system: ForeignLine,
    /// What its Git says of its version.
    pub git: ForeignLine,
}

/// The end of what a command printed in a trial.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrintedTail {
    /// The number of the trial.
    pub trial: u32,
    /// The command.
    pub step: ShortLine,
    /// How it ended.
    pub how: ShortLine,
    /// The end.
    pub tail: OutputTail,
    /// Whether it printed more before that.
    pub is_cut: bool,
    /// The file on the machine that holds all of it.
    pub file: ForeignLine,
}
