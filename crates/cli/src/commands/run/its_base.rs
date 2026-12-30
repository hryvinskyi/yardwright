//! Whether a run goes on at its open pull request, as far as the base of that goes.

use yw_domain::commit::CommitSha;
use yw_run_local::Trees;

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::gone_back::goes_back_only_to;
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
    has_only_what_is_agreed(record, pull, journal, trees)?;
    Err(refused)
}

/// Refuses work on a `pull` request that may hold the code of a fork to which the person of the run in `record`
/// did not agree.
pub(super) fn has_only_what_is_agreed(
    record: &Record,
    pull: &OpenPull,
    journal: &Journal,
    trees: &Trees,
) -> Result<(), Failure> {
    shown_without_consent(record, &pull.head, journal, trees)?.map_or(Ok(()), Err)
}

/// The refusal of a run whose pull request may hold the code of a fork that nobody agreed to, at the commit it
/// has `shown`: its base holds such code, and more of that base is in there than the run works from. None where
/// it is not so.
///
/// # Errors
/// A [`Failure`] when git does not say what of the base is in there.
pub(super) fn shown_without_consent(
    record: &Record,
    shown: &CommitSha,
    journal: &Journal,
    trees: &Trees,
) -> Result<Option<Failure>, Failure> {
    let Err(refused) = shows_what_is_agreed(record, &ForkRuns::of(&journal.beside())) else {
        return Ok(None);
    };
    Ok(shows_more_of_its_base(record, shown, trees)?.then_some(refused))
}

/// Whether the commit that the open pull request has `shown` holds another commit of the base than the run in
/// `record` works from. The run published none like that, but the forge or others can have merged one in, and
/// the word of its person to go on from there says nothing of it.
pub(super) fn shows_more_of_its_base(
    record: &Record,
    shown: &CommitSha,
    trees: &Trees,
) -> Result<bool, Failure> {
    let Some(attempt) = &record.publication else {
        return Ok(false);
    };
    let target = &attempt.target;
    if attempt.published_in().is_some() && target.head == *shown {
        return Ok(false);
    }
    let (Some(place), Some(policy)) = (record.progress.run.workplace(), &record.policy) else {
        return Ok(true);
    };
    let base = trees.base_shown(&policy.settings.base, target, shown);
    Ok(base.map_err(not_brought_back)? != place.base)
}

/// The refusal that a run which goes back meets at its next push and not before, if there is one: its base
/// holds what nobody agreed to, and a return takes nothing of the base.
///
/// # Errors
/// A refusal that a return meets at once. Another base can have brought in commits that the files of an
/// earlier turn lack, and what the pull request shows can hold the code of a fork by now. What keeps the run from
/// a return that it took up before is said by whoever looks for that.
pub(super) fn held_until_the_push(
    record: &Record,
    pull: &OpenPull,
    journal: &Journal,
    trees: &Trees,
) -> Result<Option<Failure>, Failure> {
    let is_undone = record.progress.run.going_back().is_some();
    if pull.base != pull.target.base {
        return Err(if is_undone {
            goes_back_only_to(record, pull)
        } else {
            goes_elsewhere(record.progress.run.key(), pull)
        });
    }
    let Err(refused) = may_take_its_base(record, journal) else {
        return Ok(None);
    };
    if !is_undone {
        has_only_what_is_agreed(record, pull, journal, trees)?;
    }
    Ok(Some(refused))
}
