//! Which of a member's runs is in a pull request, so that no other of theirs goes on there.

use time::OffsetDateTime;

use super::listener::RunMachine;
use super::{KeptRun, RunKey, RunState};
use crate::claim::Claim;
use crate::ids::ItemId;
use crate::review::PrRef;

/// A run that is not over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenRun {
    /// The run.
    pub run: KeptRun,
    /// The claim that its member has on an item it works on.
    pub claim: Option<Claim>,
}

impl OpenRun {
    /// Whether the run works on the item.
    pub fn works_on(&self, item: ItemId) -> bool {
        let items = self.run.report.items.all();
        items.iter().any(|one| one.item == item)
    }
}

/// A run is in a pull request in which another of the same member was to go on: both would push to its
/// branch, and the work of one would not reach it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullTaken {
    /// The pull request.
    pub pull: PrRef,
    /// The run that is in it.
    pub run: RunKey,
    /// The machine that run is on, when its reports name one.
    pub machine: Option<RunMachine>,
    /// Whether it waits for its member there, rather than being at work.
    pub waits: bool,
}

impl PullTaken {
    /// The first of `runs`, all of one member, that is in `pull` at `now`: it
    /// [has](KeptRun::pull) that pull request, and it waits for its member or is
    /// [at work](KeptRun::is_at_work), whatever its item is.
    pub fn by<'a>(
        pull: &PrRef,
        runs: impl IntoIterator<Item = &'a OpenRun>,
        now: OffsetDateTime,
    ) -> Option<Self> {
        runs.into_iter().find_map(|open| {
            let run = &open.run;
            let waits = run.report.standing.state == RunState::WaitingForPerson;
            let is_there = waits || run.is_at_work(open.claim.as_ref(), now);
            (is_there && run.pull() == Some(pull)).then(|| Self {
                pull: pull.clone(),
                run: run.run.clone(),
                machine: run.report.machine.clone(),
                waits,
            })
        })
    }
}
