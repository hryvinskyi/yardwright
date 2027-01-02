//! What the person who runs a run says to its agent, and what the agent asks them.

use std::collections::BTreeSet;

use yw_domain::item::SendingKey;
use yw_domain::run::wishes::{ChosenAgents, WordsWish};
use yw_domain::run::words::{SaidToRun, WordPicture};

use super::{Exchange, ReviewRequest, Run};
use crate::state::{Failure, State, Unfinished};

/// The session that the agent of a run goes on in once what its person asked for is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoesOnIn {
    /// The one it was in.
    SameSession,
    /// One that begins now.
    NewSession,
}

impl Run {
    /// What the person who runs it asked for together with their words, and nobody did yet.
    pub const fn wish(&self) -> Option<&WordsWish> {
        self.wish.as_ref()
    }

    /// The agents its person chose, once an agent is to do the work of its state: nobody else begins it
    /// before they took the run over.
    pub fn awaits_agents(&self) -> Option<&ChosenAgents> {
        let State::Implementing(_) = self.state else {
            return None;
        };
        self.wish.as_ref()?.agents()
    }

    /// Lets go of the wish, which is done now, and notes what session the agent goes on in. One that
    /// begins now was told nothing and never broke off; the same one is what it was.
    pub fn wish_is_done(&mut self, goes_on_in: GoesOnIn) {
        self.wish = None;
        match goes_on_in {
            GoesOnIn::SameSession => {}
            GoesOnIn::NewSession => {
                self.untold = true;
                self.cuts = 0;
            }
        }
    }

    /// The questions the agent asked last and their answer, until it worked on them.
    pub const fn exchange(&self) -> Option<&Exchange> {
        self.exchange.as_ref()
    }

    /// Questions answered during implementation, in order, for each independent review.
    pub fn clarifications(&self) -> &[Exchange] {
        &self.clarifications
    }

    /// What the person who runs it said and the agent has to work on, in order.
    pub fn told(&self) -> &[SaidToRun] {
        &self.told
    }

    /// What they said and the agent worked on, in order, for each independent review.
    pub fn heard(&self) -> &[SaidToRun] {
        &self.heard
    }

    /// The pictures that go with all they said, each once: in the order of the words, then those of a
    /// request for a review that is under way, and at the end those of words that the run left when it went
    /// back or that ask for it. It can go back to where it was told them.
    pub fn word_pictures(&self) -> impl Iterator<Item = &WordPicture> {
        let request = self.review_request().map(ReviewRequest::said);
        let mut known = BTreeSet::new();
        self.heard
            .iter()
            .chain(&self.told)
            .chain(request)
            .chain(self.turns.words())
            .flat_map(|said| said.pictures.all())
            .filter(move |picture| known.insert(&picture.key))
    }

    /// Whether the words sent under `key` are the run's already, those included that asked for a review or
    /// to go back, and those that it went back before.
    pub fn knows(&self, key: &SendingKey) -> bool {
        let mut said = self.told.iter().chain(&self.heard);
        said.any(|said| said.key == *key) || self.looks.know(key) || self.turns.know(key)
    }

    /// Whether the agent's work is over when it leaves what is there as it is: its person said what to do,
    /// and may only have asked, or it finds nothing to add to the work that the run began from. While steps
    /// of work are to come, only the last of them can tell the latter.
    pub fn may_leave_as_it_is(&self) -> bool {
        let is_shown = self.published.is_some();
        if self.owes_its_item || (!is_shown && self.began_from_other_work()) {
            let way = self.way();
            way.after(self.place()) == way.judged_from()
        } else {
            self.by_word && is_shown
        }
    }

    /// Takes what a person said, for the agent to work on, and what they asked for with it. All that is
    /// said to the run comes through here, and each of it once: words that are worked on again bring
    /// no wish back.
    pub(super) fn hear(&mut self, said: Option<SaidToRun>) {
        if let Some(wish) = said.as_ref().and_then(|said| said.wish.as_ref()) {
            self.add_to_the_wish(wish);
        }
        self.told.extend(said);
    }

    /// Asks for what `more` does beside what was asked for before. Of two choices of agents the later
    /// one counts.
    fn add_to_the_wish(&mut self, more: &WordsWish) {
        let before = self.wish.take();
        let before = before.as_ref();
        let new_session = more.new_session() || before.is_some_and(WordsWish::new_session);
        let agents = more.agents().or_else(|| before.and_then(WordsWish::agents));
        // Two wishes that each ask for something make one that does.
        self.wish = WordsWish::new(new_session, agents.cloned()).ok();
    }

    /// Makes what a person said the next work. Why the work before it was left to them counts no
    /// longer.
    pub(super) fn work_on(&mut self, said: Option<SaidToRun>) {
        self.hear(said);
        self.by_word = true;
        self.unfinished = None;
    }

    /// Has what the pull request does not show of what a person said worked on again, unless the work
    /// on it was sent back as often as it may be: how it goes on from there is for them to say. An item
    /// that is owed goes the same way.
    pub(super) fn leave_what_was_said(&mut self, why: &Unfinished) {
        let unshown = std::mem::take(&mut self.unshown);
        if matches!(
            why,
            Unfinished::Failed(Failure::NoRoundsLeft | Failure::NoAttemptsLeft(_))
        ) {
            self.owes_its_item = false;
        } else {
            let shown = self.heard.len().saturating_sub(unshown);
            let mut again = self.heard.split_off(shown);
            again.append(&mut self.told);
            self.told = again;
        }
    }

    /// Notes that the agent at work knows the run now: what it did before, and where it went back to.
    pub(super) fn agent_was_told(&mut self) {
        self.untold = false;
        self.turns.is_told();
    }

    /// Notes that the agent at work came to its answer, and so was told all that it was given.
    pub(super) fn record_what_was_heard(&mut self) {
        self.agent_was_told();
        self.clarifications.extend(self.exchange.take());
        self.unshown += self.told.len();
        self.heard.append(&mut self.told);
    }
}
