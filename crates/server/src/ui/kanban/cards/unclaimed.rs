//! The run that stands on the card of an item nobody holds: one that is being made ready, the one whose
//! answer the item waits with, or the last one, whose work a person has to decide about.

use yw_app::use_cases::NamedRun;
use yw_domain::ids::ItemId;
use yw_domain::item::Hold;
use yw_domain::run::RunState;

use super::{Reading, Reason, RunTag, RunnerTag};
use crate::ui::links::PersonView;

/// The run being made ready for an item nobody holds: it claims the item only once its worktree
/// stands. Of several it is the viewer's own, and among those the one started last.
pub(super) fn being_made_ready(item: ItemId, reading: &Reading<'_>) -> Option<RunTag> {
    reading
        .runs
        .iter()
        .filter(|named| {
            let report = &named.run.report;
            report.standing.state == RunState::Preparing
                && report.items.all().iter().any(|of| of.item == item)
                && named.run.is_at_work(None, reading.now)
        })
        .map(|named| (named.holder == *reading.viewer, named))
        .max_by_key(|(mine, named)| (*mine, named.run.started_at))
        .map(|(_, named)| unclaimed_run(named, reading))
}

/// The run whose answer an item nobody holds waits with. The hold that puts it before its person has
/// to be among its `reasons`: the card is where they lift it.
pub(super) fn answered(item: ItemId, reasons: &[Reason], reading: &Reading<'_>) -> Option<RunTag> {
    let waits = reading.answered.get(&item)?;
    let is_its_hold =
        |reason: &Reason| matches!(reason, Reason::Hold { hold, .. } if hold.id == waits.hold);
    if !reasons.iter().any(is_its_hold) {
        return None;
    }
    let named = reading
        .runs
        .iter()
        .find(|named| named.run.run == waits.run)?;
    Some(unclaimed_run(named, reading))
}

/// The hold the last check of an item left for a person, while it stands.
pub(super) fn left_for_a_person<'a>(item: ItemId, reading: &Reading<'a>) -> Option<&'a Hold> {
    reading.qa.get(&item)?.waits.as_ref()
}

/// The run that worked on an item nobody holds any more: the one started last of those that claimed
/// it, which a run that ended while it was made ready never did. It stands before a person with what its
/// work's check left.
pub(super) fn last_run(item: ItemId, reading: &Reading<'_>) -> Option<RunTag> {
    reading
        .runs
        .iter()
        .filter(|named| {
            let mut items = named.run.report.items.all().iter();
            items.any(|of| of.item == item && of.claimed_at.is_some())
        })
        .max_by_key(|named| named.run.started_at)
        .map(|named| unclaimed_run(named, reading))
}

/// The row of a run on an item nobody holds, which says whose it is.
fn unclaimed_run(named: &NamedRun, reading: &Reading<'_>) -> RunTag {
    let runner = RunnerTag {
        holder: PersonView::of(&named.holder),
        mine: named.holder == *reading.viewer,
    };
    RunTag::of(&named.run, Some(runner), reading.now)
}
