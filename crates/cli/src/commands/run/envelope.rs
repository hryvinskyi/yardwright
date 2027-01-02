//! The form in which a run is written down. The record of a run that began from its base as the settings have
//! it, follows the usual pipeline in its first session and was asked for no review stands alone, as every yw
//! reads it.
//! That of any other run stands in an envelope with the number of the contract it is written by: a yw
//! that knows no envelope finds no record there and leaves the run alone, and one that does not know the
//! contract still reads whose run it is. Each run is written by the lowest contract that has all of it,
//! so that no yw is shut out that could go on with it.

use std::fmt;
use std::io;

use serde::{Deserialize, Serialize};

use yw_agent_host::text::Text;
use yw_domain::ids::ItemId;
use yw_domain::review::PrRef;
use yw_domain::run::pipeline::PipelineName;
use yw_run::{PublicationPhase, RunKey};

use super::record::Record;
use crate::failure::Failure;

/// The contract of a run with a pipeline of its own.
const OWN_PIPELINE: u64 = 1;

/// The contract of a run that went on to a second session or to another agent, or is to, or whose person
/// asked for a review of its open pull request, or had it go back to an earlier turn, whatever its pipeline.
/// A yw that knows no sessions would go on in the conversation before, with the agent before, or without
/// what was asked for; one that knows no such reviews cannot read a run under one, and would take the same
/// words again after it; one that knows no returns would work on from the place that the run left. A run
/// that only wrote down its turns is of a lower one: without them it goes on where it is, and has fewer
/// places to go back to.
const SESSIONS: u64 = 2;

/// The contract of a run that began from other work than its base, as one does in a pull request that was
/// open before it, whatever else it is. A yw that knows no such run would take the work of others for its
/// own, end the run in that pull request with its item not done, and say of a commit that it had checked
/// what it never looked at. So is a run that is to get another base, or whose work is judged as it is: such
/// a yw would do the one against the old base, and send the other to an agent. So is a run whose person agreed
/// to the code of a fork that its base may hold: such a yw would let others begin from that code without a word
/// about it. And so is a run whose person chose the name of its branch, for as long as it has no branch: such a
/// yw would make one by another name.
const FROM_OTHER_WORK: u64 = 3;

/// The contract of a run that makes no change and whose checkout has nowhere to publish one, for as long as it is
/// not over, whatever else it is. A yw that has every run publish would ask where the work of this one goes, and
/// send its person to start another.
const GOES_NOWHERE: u64 = 4;

/// The contract of a run with a check that a program plugged in makes, whatever else it is, also once it is
/// over: the check stays in its settings. A yw that knows checks by a command only finds none in this one, and
/// would say that the journal is damaged.
const JUDGED_BY_EXTENSION: u64 = 5;

/// The contract of a run whose pipeline takes some of its steps only after some of the outcomes of others,
/// whatever else it is, also once it is over: its pipeline stays in it. A yw that has every run take every step
/// cannot read such a pipeline, and would say that the journal is damaged.
const CHOOSES_ITS_WAY: u64 = 6;

/// The contract of a run by settings that name a place beside this machine for commands, whatever else it is,
/// also once it is over: a place may still be lent to it then. A yw that runs every command here would do so
/// with one that is for that place.
const RUNS_ELSEWHERE: u64 = 7;

/// The highest contract this yw knows. It reads the records of all up to it.
pub(in crate::commands::run) const CONTRACT: u64 = RUNS_ELSEWHERE;

/// The stable code of a run that this yw cannot do anything with.
pub(in crate::commands::run) const NEWER_YW_NEEDED: &str = "newer_yw_needed";

/// A run as it is written.
#[derive(Serialize)]
#[serde(untagged)]
pub(super) enum Written<'a> {
    Alone(&'a Record),
    InEnvelope(Envelope<'a>),
}

#[derive(Serialize)]
pub(super) struct Envelope<'a> {
    contract: u64,
    run: &'a RunKey,
    item: ItemId,
    state: &'static str,
    pipeline: &'a PipelineName,
    /// The pull request that it is in or is to begin in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pull: Option<&'a PrRef>,
    record: &'a Record,
}

impl<'a> Written<'a> {
    pub fn of(record: &'a Record) -> Self {
        let run = &record.progress.run;
        let pipeline = run.pipeline();
        let sessions = record.progress.sessions.as_ref();
        let policy = record.policy.as_ref();
        let is_more_than_its_pipeline = run.wish().is_some()
            || run.reviews_requested() > 0
            || run.going_back().is_some()
            || !run.turns().returns().is_empty()
            || sessions.is_some_and(|sessions| sessions.all().len() > 1)
            || policy.is_some_and(|policy| policy.settings.chosen.is_some());
        let is_judged_by_extension = policy.is_some_and(|policy| {
            let mut checks = policy.settings.checks.iter();
            checks.any(|check| check.extension().is_some())
        });
        let goes_nowhere = record.destination.is_none() && !run.may_work();
        let runs_elsewhere = policy.is_some_and(|policy| !policy.settings.executors.is_empty());
        let contract = if runs_elsewhere {
            RUNS_ELSEWHERE
        } else if pipeline.contract() > 1 {
            CHOOSES_ITS_WAY
        } else if is_judged_by_extension {
            JUDGED_BY_EXTENSION
        } else if goes_nowhere && !record.known_state().is_over() {
            GOES_NOWHERE
        } else if began_as_chosen(record) {
            FROM_OTHER_WORK
        } else if is_more_than_its_pipeline {
            SESSIONS
        } else if pipeline.is_feature() {
            return Self::Alone(record);
        } else {
            OWN_PIPELINE
        };
        Self::InEnvelope(Envelope {
            contract,
            run: run.key(),
            item: run.item(),
            state: run.state().name(),
            pipeline: pipeline.name(),
            pull: record.works_in(),
            record,
        })
    }
}

/// Whether anything in `record` says that the run began from work that its base does not hold, or with the
/// consent to the code of a fork in that, is to get another base or have its work judged as it is, or is still
/// to get a branch by the name that its person chose.
fn began_as_chosen(record: &Record) -> bool {
    let run = &record.progress.run;
    let being_made = record.preparing_tree.as_ref();
    let has_a_branch = being_made.is_some() || run.workplace().is_some();
    record.beginning.is_some()
        || record.agreed_fork_code.is_some()
        || (record.branch.is_some() && !has_a_branch)
        || run.began_from_other_work()
        || run.owes_its_item()
        || run.as_it_is().is_some()
        || record.new_base.is_some()
        || [being_made, run.workplace()]
            .into_iter()
            .flatten()
            .any(|place| place.from.is_some())
        || [&record.publication, &record.standing]
            .into_iter()
            .flatten()
            .any(|attempt| matches!(attempt.phase, PublicationPhase::BeganIn { .. }))
}

/// What tells the form of a journal.
#[derive(Deserialize)]
struct Form {
    contract: Option<u64>,
}

/// What an envelope of a known contract holds beside its head, which repeats the record.
#[derive(Deserialize)]
struct Known {
    record: Record,
}

/// The head of an envelope, which is the same in every contract.
#[derive(Deserialize)]
struct Head {
    run: RunKey,
    item: ItemId,
    state: String,
    pipeline: String,
    #[serde(default)]
    pull: Option<PrRef>,
}

/// The record that `text` holds.
///
/// # Errors
/// [`Unread::Newer`] for a contract this yw does not know, and [`Unread::Broken`] for a text that
/// is no run.
pub(super) fn parse(text: &str) -> Result<Record, Unread> {
    let form: Form = serde_json::from_str(text).map_err(no_run)?;
    match form.contract {
        None => serde_json::from_str(text).map_err(no_run),
        Some(OWN_PIPELINE..=CONTRACT) => serde_json::from_str(text)
            .map(|known: Known| known.record)
            .map_err(no_run),
        Some(contract) => {
            let head: Head = serde_json::from_str(text).map_err(no_run)?;
            let shown = |text: String| Text::new(text).one_line();
            Err(Unread::Newer(NewerRun {
                contract,
                run: head.run,
                item: head.item,
                state: shown(head.state),
                pipeline: shown(head.pipeline),
                pull: head.pull,
            }))
        }
    }
}

fn no_run(error: serde_json::Error) -> Unread {
    Unread::Broken(io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Why there is no record of a run to work with.
#[derive(Debug)]
pub(in crate::commands::run) enum Unread {
    /// It cannot be read, or is not a run.
    Broken(io::Error),
    /// A newer yw wrote it down.
    Newer(NewerRun),
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Broken(error) => error.fmt(f),
            Self::Newer(newer) => f.write_str(&newer.need()),
        }
    }
}

/// A run that is written by a contract this yw does not know, as the head of its journal tells it.
/// Nobody here can say whether it is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::commands::run) struct NewerRun {
    /// The number of the contract.
    pub contract: u64,
    /// The run.
    pub run: RunKey,
    /// The item it is an attempt at.
    pub item: ItemId,
    /// The word its yw has for where it stands. No character of it hides or steers the terminal.
    pub state: String,
    /// What its pipeline is called, as safe to show as the state.
    pub pipeline: String,
    /// The pull request that it is in or is to begin in. None also when its yw wrote down none, whether the
    /// run has one or is over.
    pub pull: Option<PrRef>,
}

impl NewerRun {
    /// What the run needs, without its name.
    pub fn need(&self) -> String {
        format!(
            "needs a newer yw: its journal is written by contract {}, \
             and this yw knows contracts up to {CONTRACT}",
            self.contract
        )
    }

    /// Why a command does nothing with the run.
    pub fn refusal(&self) -> Failure {
        Failure::refused(
            NEWER_YW_NEEDED,
            format!(
                "Run {} {}. Update yw on the machine of the run, or use the yw that started it.",
                self.run,
                self.need()
            ),
        )
    }
}
