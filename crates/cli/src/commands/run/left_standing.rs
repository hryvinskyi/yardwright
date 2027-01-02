//! What becomes of the open pull request of a run once work on it ended: it is its person's again as it was, and
//! what that work left stays on the branch of the run.

use yw_run::{Run, State};
use yw_run_local::Trees;

use super::super::journal::Journal;
use super::super::journal::record::{KeptWork, NewBase, Record};
use super::looked_over::give_back;
use super::open_pull::stands_at;
use super::publication;
use super::questions::{lift_question, said_at_the_end};
use super::rescue::rescue_work;
use super::saved::checkpoint;
use crate::context::{Connection, Context};
use crate::failure::Failure;

/// Gives the pull request back to its person as it was last published when work on it ended there.
/// Whether that work was cut short: what there is of it is kept on the run's local branch. An agent
/// that was only asked something adds nothing to what was kept there before. What the agent said is
/// printed, of work that was cut short only when it `was_heard` in this stretch: its last words may be
/// of an earlier one. After a review that its person asked for, all is as it was before that.
pub(super) async fn leave_standing(
    connection: &Connection,
    trees: &Trees,
    journal: &Journal,
    record: &mut Record,
    was_heard: bool,
    ctx: &Context,
) -> Result<bool, Failure> {
    if !ended_on_standing(record) {
        return Ok(false);
    }
    if record.look.is_some() {
        give_back(connection, trees, journal, record, ctx).await?;
        // Whatever the checks or its work before still ask for waits for the person as well.
        return Ok(true);
    }
    let cut_short = record.progress.run.unfinished().is_some();
    if cut_short {
        rescue_work(connection, trees, journal, record, ctx).await?;
    }
    // Work that was not owed may have been brought together with what the pull request got.
    record.kept = if record.new_base.is_some() {
        gives_up_its_base(record, trees, journal)
    } else {
        kept(record, trees)
    };
    if let Some(said) = said_at_the_end(record).filter(|_| was_heard || !cut_short) {
        print!("{said}");
    }
    if !cut_short && record.kept.is_some() {
        println!("The work it left before is on its branch and not in the pull request yet.");
    }
    lift_question(connection, journal, record, "ended").await?;
    record.publication = record.standing.take();
    record.shown = None;
    record.pending = None;
    checkpoint(journal, record)?;
    Ok(cut_short)
}

/// Takes the base that the pull request was to get out of the branch again, with all that was done on top of
/// it: the pull request keeps the base it has, and nothing of the other one may reach that with later work.
/// What the run had left on its branch before stays there.
fn gives_up_its_base(record: &mut Record, trees: &Trees, journal: &Journal) -> Option<KeptWork> {
    let new = record.new_base.take()?;
    let place = record.progress.run.workplace()?.clone();
    let at = match trees.put_branch_back(&place.tree, &place.branch, &new.began) {
        Ok(at) => at,
        Err(error) => {
            tracing::debug!(%error, "the run's branch could not be put back");
            None
        }
    };
    let NewBase { branch, began, .. } = new;
    let Some(at) = at else {
        journal.note(&format!("its branch still has {branch} in it"));
        println!(
            "The branch {} still has {branch} in it: its worktree could not be put back to commit {began}.",
            place.branch
        );
        return None;
    };
    record.progress.run.stands_on(new.counted_from);
    if at != began {
        journal.note(&format!("the work with {branch} in it was commit {at}"));
        println!("The work with {branch} in it is not on the branch any more: it was commit {at}.");
    }
    let kept = record.kept.take().filter(|kept| kept.head == began)?;
    Some(KeptWork {
        goes_along: false,
        ..kept
    })
}

/// Whether what `run` leaves on its branch is published also when nothing is added to it, as all work on an
/// item that is still owed is. What was left there `before` and is not owed stays so, whatever was said of
/// it.
pub(super) fn is_owed(run: &Run, before: Option<&KeptWork>) -> bool {
    run.owes_its_item() || (!run.told().is_empty() && before.is_none_or(|kept| kept.owed))
}

/// What the run's branch holds on this machine and its pull request does not show, when only the run
/// has worked on it.
fn kept(record: &Record, trees: &Trees) -> Option<KeptWork> {
    let run = &record.progress.run;
    let head = stands_at(&record.checkout, &run.workplace()?.branch)?;
    // Before it goes back, all its work is a commit, whatever becomes of its tree after that.
    let is_saved = run.going_back().is_some_and(|going| going.from == head);
    if run.tree_changed() && !is_saved {
        return None;
    }
    let on = publication::replaced(record)?;
    // Work that is not owed stays so while nothing is added to it, whatever was said of it. That it was
    // brought together with what the pull request shows adds nothing.
    let is_still = |kept: &KeptWork| {
        kept.head == head
            || trees.joins(&head, &kept.head, &on).unwrap_or_else(|error| {
                tracing::debug!(%error, "what the run's branch joins could not be read");
                false
            })
    };
    let before = record.kept.as_ref().filter(|kept| is_still(kept));
    let owed = is_owed(run, before);
    (head != on).then_some(KeptWork {
        head,
        on,
        owed,
        goes_along: false,
    })
}

/// Whether work on the run's open pull request ended before it was published.
pub(super) fn ended_on_standing(record: &Record) -> bool {
    record.standing.is_some()
        && record.publication.is_none()
        && matches!(record.progress.run.state(), State::WaitingForPerson(_))
}
