//! Whether a run goes on at its open pull request, as far as the base of that goes.

use yw_domain::commit::CommitSha;
use yw_run_local::{Known, Trees};

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::open_pull::{OpenPull, not_brought_back};
use super::start::{ForkRuns, may_take_its_base, shows_what_is_agreed};
use super::told_apart::goes_elsewhere;
use crate::failure::Failure;

/// Refuses work that is not about the base of the `pull` request while others have given it another one, or
/// while that base holds the code of a fork to which the person of the run in `record` did not agree.
pub(super) fn keeps_its_base(
    record: &Record,
    pull: &OpenPull,
    journal: &Journal,
    trees: &Trees,
) -> Result<(), Failure> {
    if pull.base != pull.target.base {
        return Err(goes_elsewhere(record.progress.run.key(), pull));
    }
    let Err(refused) = may_take_its_base(record, journal) else {
        return Ok(());
    };
    has_only_what_is_agreed(record, pull, None, journal, trees)?;
    Err(refused)
}

/// Refuses work on a `pull` request that may hold the code of a fork to which the person of the run in `record`
/// did not agree. It `goes_to` another base where that is chosen, whose commits come along anyway.
pub(super) fn has_only_what_is_agreed(
    record: &Record,
    pull: &OpenPull,
    goes_to: Option<&str>,
    journal: &Journal,
    trees: &Trees,
) -> Result<(), Failure> {
    shown_without_consent(record, &pull.head, goes_to, journal, trees)?.map_or(Ok(()), Err)
}

/// The refusal of a run whose pull request may hold the code of a fork that nobody agreed to, at the commit it
/// has `shown`: its base got such code, and the pull request got more since than commits that somebody put on
/// the work of the run. None where it is not so. The commits of the branch that it `goes_to`, where it gets
/// another base, are known.
///
/// # Errors
/// A [`Failure`] when git does not say what came in there.
pub(super) fn shown_without_consent(
    record: &Record,
    shown: &CommitSha,
    goes_to: Option<&str>,
    journal: &Journal,
    trees: &Trees,
) -> Result<Option<Failure>, Failure> {
    let fork_runs = ForkRuns::of(&journal.beside());
    let Err(refused) = shows_what_is_agreed(record, &fork_runs) else {
        return Ok(None);
    };
    let known = record.its_last_work().zip(record.progress.run.workplace());
    let (Some((target, _)), Some((work, place)), Some(policy)) =
        (record.in_a_pull(), known, &record.policy)
    else {
        return Ok(Some(refused));
    };
    let known = Known {
        work,
        base: &place.base,
        goes_to,
        with_fork_code: &fork_runs.commits(),
    };
    let has_more = trees.has_got_more(&policy.settings.base, target, shown, known);
    Ok(has_more.map_err(not_brought_back)?.then_some(refused))
}

/// The refusal that a run which goes back meets at its next push and not before, if there is one: its base
/// holds what nobody agreed to, and a return takes nothing of the base. What keeps the run from a return that it
/// took up before is said by whoever looks for that.
///
/// # Errors
/// A refusal that a return meets at once. Another base can have brought in commits that the files of an
/// earlier turn lack, and what the pull request shows can hold the code of a fork by now.
pub(super) fn held_until_the_push(
    record: &Record,
    pull: &OpenPull,
    journal: &Journal,
    trees: &Trees,
) -> Result<Option<Failure>, Failure> {
    let refused = may_take_its_base(record, journal).err();
    if record.progress.run.going_back().is_some() {
        return Ok(refused);
    }
    if pull.base != pull.target.base {
        return Err(goes_elsewhere(record.progress.run.key(), pull));
    }
    if refused.is_some() {
        has_only_what_is_agreed(record, pull, None, journal, trees)?;
    }
    Ok(refused)
}
