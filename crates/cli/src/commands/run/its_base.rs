//! Whether a run goes on at its open pull request, as far as the base of that goes.

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::gone_back::goes_back_only_to;
use super::open_pull::OpenPull;
use super::start::{ForkRuns, may_take_its_base, shows_what_is_agreed};
use super::told_apart::goes_elsewhere;
use crate::failure::Failure;

/// Refuses work that is not about the base of the `pull` request while others have given it another one, or
/// while that base holds the code of a fork to which the person of the run in `record` did not agree.
pub(super) fn keeps_its_base(
    record: &Record,
    pull: &OpenPull,
    journal: &Journal,
) -> Result<(), Failure> {
    if pull.base != pull.target.base {
        return Err(goes_elsewhere(record.progress.run.key(), pull));
    }
    has_what_is_agreed(record, pull, journal)
}

/// Refuses work while the base holds the code of a fork that nobody agreed to, and says how the work goes on
/// where the `pull` request can have got that code already.
fn has_what_is_agreed(record: &Record, pull: &OpenPull, journal: &Journal) -> Result<(), Failure> {
    if pull.head == pull.target.head {
        may_take_its_base(record, journal)
    } else {
        shows_what_is_agreed(record, &ForkRuns::of(&journal.beside()))
    }
}

/// The refusal that a run which goes back meets at its next push and not before, if there is one: its base
/// holds what nobody agreed to, and a return takes nothing of the base.
///
/// # Errors
/// A refusal that a return meets at once. Another base can have brought in commits that the files of an
/// earlier turn lack. A pull request that shows more than the run published can hold the code of a fork by now;
/// for a return that the run took up before, whoever compares the two branches says so.
pub(super) fn held_until_the_push(
    record: &Record,
    pull: &OpenPull,
    journal: &Journal,
) -> Result<Option<Failure>, Failure> {
    let is_undone = record.progress.run.going_back().is_some();
    if pull.base != pull.target.base {
        return Err(if is_undone {
            goes_back_only_to(record, pull)
        } else {
            goes_elsewhere(record.progress.run.key(), pull)
        });
    }
    let Err(refused) = has_what_is_agreed(record, pull, journal) else {
        return Ok(None);
    };
    if is_undone || pull.head == pull.target.head {
        Ok(Some(refused))
    } else {
        Err(refused)
    }
}
