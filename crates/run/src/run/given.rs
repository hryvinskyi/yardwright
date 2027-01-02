//! What the agents of a run are given of it, beside the item.

use super::Run;
use crate::pipeline::PipelineStep;
use crate::prompts::{AskedFor, Given, HandingOver, LastAccount, WorkThere};

impl Run {
    /// What its agent is given for the work of its state.
    pub fn given(&self) -> Given<'_> {
        Given {
            instructions: self.step_now().and_then(PipelineStep::instructions),
            in_words: self.answers_in_words(),
            outcomes: self.step_now().map_or(&[], PipelineStep::outcomes),
            answers: self.step_answers(),
            decisions: &self.decisions,
            unreviewed: !self.may_be_reviewed(),
            beyond_reach: &[],
            checks: self.last_checks(),
            expect: self.expected(),
            beside: &self.beside,
            review: self.review(),
            exchange: self.exchange(),
            said: self.told(),
            word_pictures: None,
            handing_over: self.untold.then(|| self.handing_over()),
            went_back: self.turns.since(),
            work_there: self.began_from_other_work().then(WorkThere::default),
            bringing: self.bringing(),
            template: None,
            views: &[],
            pictures: None,
        }
    }

    /// What the run knows of its work so far that an agent in a new session does not. Which files are
    /// changed and what was said of the change is not among it.
    fn handing_over(&self) -> HandingOver<'_> {
        HandingOver {
            heard: self.heard_in_talk(),
            clarifications: self.clarified_in_talk(),
            unread_answers: &self.unread_answers,
            changed: None,
            account: LastAccount::default(),
            went_back_to: self.went_back_to(),
            holds_more: self.holds_more_than_its_talk(),
        }
    }

    /// What its reviewer judges the work by, beside the item.
    pub fn asked_for(&self) -> AskedFor<'_> {
        AskedFor {
            answers: self.step_answers(),
            decisions: &self.decisions,
            clarifications: self.clarifications(),
            said: self.heard(),
            word_pictures: None,
        }
    }
}
