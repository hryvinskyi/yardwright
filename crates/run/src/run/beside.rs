//! The steps that judge the work at the same time as the one a run stands on, and how the run goes on once
//! all of them have.

use serde::{Deserialize, Serialize};

use yw_domain::commit::CommitSha;
use yw_domain::run::pipeline::PipelineName;

use super::Run;
use super::as_it_is::refused_by;
use crate::limits::Spent;
use crate::outcome::{Checks, Review};
use crate::pipeline::{Expect, PipelineStep};
use crate::state::{Assignment, State};

/// What the commands of a step said of the work that others judge at the same time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JudgedBeside {
    /// The step.
    pub step: PipelineName,
    /// The commit that the work was at.
    pub commit: CommitSha,
    /// What they said.
    pub checks: Checks,
    /// How that step has them end.
    pub expect: Expect,
}

/// A review that came to its end while a step beside it did not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct KeptReview {
    commit: CommitSha,
    review: Review,
}

impl Run {
    /// The steps whose commands judge the work now beside the step that the run stands on, in order.
    pub fn steps_beside(&self) -> Vec<&PipelineStep> {
        if matches!(self.state, State::Checking | State::Reviewing) {
            self.way().beside(self.place())
        } else {
            Vec::new()
        }
    }

    /// What the commands of `step` said of the work at `commit`, while others that judge it at the same time
    /// have not.
    pub fn judged_beside(&self, step: &PipelineName, commit: &CommitSha) -> Option<&JudgedBeside> {
        let mut judged = self.beside.iter();
        judged.find(|judged| judged.step == *step && judged.commit == *commit)
    }

    /// Keeps what the commands of a step said, until all that judge the work at the same time have.
    pub fn record_beside(&mut self, judged: JudgedBeside) {
        self.beside.retain(|before| before.step != judged.step);
        self.beside.push(judged);
    }

    /// Keeps a `review` of the work at `commit` that a step beside it kept from counting.
    pub fn keep_review(&mut self, commit: CommitSha, review: Review) {
        self.kept_review = Some(KeptReview { commit, review });
    }

    /// The run while a `review` of the work at `commit`, which took `spent`, is done and a step beside it is
    /// not: should its process end now, the next one pays for no second review.
    #[must_use]
    pub fn with_review_done(&self, commit: CommitSha, review: Review, spent: Spent) -> Self {
        let mut next = self.clone();
        next.mark_agent_returned();
        next.spent = next.spent().plus(spent);
        next.keep_review(commit, review);
        next
    }

    /// The review that was kept of the work at `commit`.
    pub fn kept_review(&self, commit: &CommitSha) -> Option<&Review> {
        let kept = self.kept_review.as_ref();
        kept.filter(|kept| kept.commit == *commit)
            .map(|kept| &kept.review)
    }

    /// Forgets what was judged beside a step, as the run goes on from there or its work is another.
    pub(super) fn forget_what_was_beside(&mut self) {
        self.beside.clear();
        self.kept_review = None;
    }

    /// The state of the run once the step it stands on and all beside it judged the work. That step `passed`
    /// it, or sends it back with `assignment` and for the reason `why`; the others said what they did.
    pub(super) fn all_judged(
        &mut self,
        passed: bool,
        assignment: Assignment,
        why: impl FnOnce() -> String,
    ) -> State {
        let steps = self.steps_beside();
        let refused = self.beside.iter().filter(|judged| {
            !judged.checks.passed() && steps.iter().any(|step| step.name == judged.step)
        });
        let refused: Vec<_> = refused.cloned().collect();
        let mut refusers: Vec<_> = refused.iter().map(|judged| judged.step.clone()).collect();
        if !passed {
            refusers.extend(self.step_now().map(|step| step.name.clone()));
            return self.refused(assignment, &refusers, why);
        }
        match refused.first() {
            Some(first) => self.refused(Assignment::FailedChecks, &refusers, || {
                refused_by(&first.checks)
            }),
            None => self.pass_on(),
        }
    }
}
