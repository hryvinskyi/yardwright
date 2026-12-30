//! Whether a run may begin on this machine beside those that are written down on it.

use yw_domain::ids::ItemId;
use yw_domain::review::PrRef;
use yw_domain::run::RunState;
use yw_run::{Run, RunKey};

use super::super::journal::envelope::NewerRun;
use super::super::journal::record::Record;
use super::super::wording::{spent, without_its_agent};
use crate::failure::Failure;

/// Whether a run of `item` may begin here under `key`, beside the runs that are written down here:
/// the server cannot know of one it has not heard of yet.
///
/// # Errors
/// The refusal that names the run in the way.
pub(in crate::commands::run) fn may_begin(
    runs: &[Run],
    key: &RunKey,
    item: ItemId,
) -> Result<(), Failure> {
    if runs.iter().any(|run| run.key() == key) {
        return Err(Failure::refused(
            "run_already_begun",
            format!("Run {key} was already begun on this machine, so it is not begun again."),
        ));
    }
    match runs
        .iter()
        .find(|run| run.item() == item && run.state().is_open())
    {
        Some(run) => Err(Failure::refused(
            "run_at_work",
            format!(
                "Run {} on this machine is not over yet, so no other was started.",
                run.key()
            ),
        )),
        None => Ok(()),
    }
}

/// Whether a run of `item` may begin here under `key`, beside the runs that a newer yw wrote down
/// here. Nobody can tell whether one of them is over, so each stands in the way of its item.
///
/// # Errors
/// The refusal that names the run in the way and what it needs.
pub(in crate::commands::run) fn may_begin_beside(
    newer: &[NewerRun],
    key: &RunKey,
    item: ItemId,
) -> Result<(), Failure> {
    let in_the_way = newer
        .iter()
        .find(|newer| newer.run == *key || newer.item == item);
    in_the_way.map_or(Ok(()), |newer| Err(newer.refusal()))
}

/// Whether a run may go on in the pull request `pull` beside the runs that a newer yw wrote down here; what
/// to tell of those that name no pull request, which may be there or not.
///
/// # Errors
/// The refusal that names the run in the way and what it needs.
pub(in crate::commands::run) fn may_go_on_beside(
    pull: &PrRef,
    newer: &[NewerRun],
) -> Result<Option<String>, Failure> {
    let in_the_way = newer.iter().find(|newer| newer.pull.as_ref() == Some(pull));
    if let Some(newer) = in_the_way {
        return Err(newer.refusal());
    }
    let untold = newer.iter().filter(|newer| newer.pull.is_none());
    let untold: Vec<_> = untold
        .map(|newer| format!("{} of #{}", newer.run, newer.item))
        .collect();
    Ok((!untold.is_empty()).then(|| {
        format!(
            "Whether a run of a newer yw is in {pull} too cannot be read here: {}. Two runs there would push to one branch. Look with yw run status of that yw.",
            untold.join(", ")
        )
    }))
}

/// Whether a run may go on in the pull request `pull` beside the runs in `records`, whatever their items
/// are: two would push to one branch, and the work of one would not reach the other.
///
/// # Errors
/// The refusal that names the run in the way.
pub(in crate::commands::run) fn may_go_on_in(
    pull: &PrRef,
    records: impl IntoIterator<Item = Record>,
) -> Result<(), Failure> {
    let is_there = |record: &Record| record.works_in() == Some(pull);
    let Some(there) = records.into_iter().find(is_there) else {
        return Ok(());
    };
    let (run, item) = (there.progress.run.key(), there.item());
    Err(if there.known_state() == RunState::WaitingForPerson {
        let instead = there.progress.run.limit_before_agent().map_or_else(
            || ". Have that run go on instead.".to_owned(),
            |limit| {
                format!(
                    ", and that one cannot go on: {}. {}",
                    spent(limit),
                    without_its_agent(&there)
                )
            },
        );
        Failure::refused(
            "run_waits_there",
            format!(
                "Run {run} of #{item} waits for you with {pull}, so no other was started there{instead}"
            ),
        )
    } else {
        Failure::refused(
            "run_at_work",
            format!("Run {run} of #{item} is at work in {pull}, so no other was started there."),
        )
    })
}
