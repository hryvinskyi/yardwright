//! What a run owes that goes on in a pull request which was open before it.

use yw_domain::commit::CommitSha;
use yw_domain::review::PrRef;

use super::{Failure, Run, StartCommit, State, Unfinished, Workplace};

impl Run {
    /// Whether its agent is to do the item still, though its pull request is open: that shows the work the
    /// run began from, and none of its own.
    pub const fn owes_its_item(&self) -> bool {
        self.owes_its_item
    }

    /// Whether there is work for its agent that its person need not ask for again: words that nobody
    /// worked on, or the item.
    pub const fn has_work_left(&self) -> bool {
        !self.told.is_empty() || self.owes_its_item
    }

    /// The commit that its branch stood at when the run began, where that held work which its base does not
    /// hold. The run may go on from commits of others since, and has its own work below those.
    pub const fn began_from(&self) -> Option<&CommitSha> {
        self.began_from.as_ref()
    }

    /// Whether its branch held work before the run that its base does not hold.
    pub const fn began_from_other_work(&self) -> bool {
        self.began_from.is_some()
    }

    /// Begins at `place`.
    pub(super) fn begin_at(&mut self, place: Workplace) {
        self.began_from = place.from.as_ref().map(StartCommit::commit).cloned();
        self.workplace = Some(place);
    }

    /// Begins at `place` in the open pull request `pull`.
    pub(super) fn begin_in(&mut self, place: Workplace, pull: PrRef) {
        self.begin_at(place);
        self.published = Some(pull);
        self.owes_its_item = true;
    }

    /// Goes on in the tree at `place`. Where the work on a branch started stays what it was when the tree
    /// is made anew, which does not know of it; another branch has another start.
    pub(super) fn go_on_at(&mut self, place: Workplace) {
        let before = self.workplace.take();
        let before = before.filter(|before| before.branch == place.branch);
        let from = place.from.or_else(|| before?.from);
        self.workplace = Some(Workplace { from, ..place });
    }

    /// Has its branch stand on `base` again, once what came in with another one was taken out of it.
    pub fn stands_on(&mut self, base: CommitSha) {
        if let Some(place) = &mut self.workplace {
            place.base = base;
        }
    }

    /// Where the run stands once its agent changed nothing. One that was to do its item on top of other
    /// work ends with that for its reason; after words alone nothing is missing.
    pub(super) fn end_without_a_change(&mut self) -> State {
        let Some(pull) = self.published.clone() else {
            return State::Failed(Failure::NothingAdded);
        };
        if self.owes_its_item {
            self.owes_its_item = false;
            self.unfinished = Some(Unfinished::Failed(Failure::NothingAdded));
        }
        self.unshown = 0;
        State::WaitingForPerson(pull)
    }

    /// Where the run stands once an answer is all that it came to. Where a pull request is open, what becomes
    /// of that is its person's to say, and the item asked for no more than the answer.
    pub(super) fn end_with_an_answer(&mut self) -> State {
        self.owes_its_item = false;
        self.unshown = 0;
        let pull = self.published.clone();
        pull.map_or(State::Answered, State::WaitingForPerson)
    }

    /// Goes back to where the work begins that is due: to the first step for the whole item, and to the
    /// nearest one of its agent for anything else.
    pub(super) fn back_to_the_work_left(&mut self) {
        if self.owes_its_item {
            self.stand_at(0);
        } else {
            self.back_to_the_nearest_agent();
        }
    }
}
