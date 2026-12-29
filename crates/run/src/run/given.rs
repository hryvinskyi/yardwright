//! What the agents of a run are given of it, beside the item.

use super::Run;
use crate::pipeline::PipelineStep;
use crate::prompts::{AskedFor, Given};

impl Run {
    /// What its agent is given for the work of its state.
    pub fn given(&self) -> Given<'_> {
        Given {
            instructions: self.step_now().and_then(PipelineStep::instructions),
            in_words: self.answers_in_words(),
            answers: self.step_answers(),
            unreviewed: !self.pipeline().has_review(),
            checks: self.last_checks(),
            expect: self.expected(),
            review: self.review(),
            exchange: self.exchange(),
            said: self.told(),
            word_pictures: None,
            bringing: self.bringing(),
            template: None,
            views: &[],
            pictures: None,
        }
    }

    /// What its reviewer judges the work by, beside the item.
    pub fn asked_for(&self) -> AskedFor<'_> {
        AskedFor {
            answers: self.step_answers(),
            clarifications: self.clarifications(),
            said: self.heard(),
            word_pictures: None,
        }
    }
}
