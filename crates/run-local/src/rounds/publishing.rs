//! The approved work brought to its pull request.

use std::sync::atomic::Ordering;

use yw_run::{Decision, Failure, ItemBrief, Limit, Spent, Step, Workplace, publication_text};

use super::ends::{broken, elapsed, limit, time_left, tree_failure};
use super::{Progress, Rounds};
use crate::publish::{Publication, PublishError, PushEvidence};

impl Rounds<'_> {
    /// The work published that every judge of its pipeline passed: a pipeline with a review has it
    /// approved.
    pub(super) fn publish(
        &self,
        item: &ItemBrief<'_>,
        place: &Workplace,
        progress: &Progress,
    ) -> (Step, Spent) {
        let run = &progress.run;
        let Some(publisher) = self.publisher else {
            let why = "there is nothing to publish the work with".to_owned();
            return (broken(why), Spent::default());
        };
        let (Some(checks), Some(head)) = (run.checks(), run.checked_head()) else {
            return (Step::Recheck, Spent::default());
        };
        if run.pipeline().has_review() {
            let Some(review) = run.review() else {
                return (Step::Recheck, Spent::default());
            };
            if review.decision() != Decision::Approve {
                return (
                    broken("there is no checked and approved work to publish".to_owned()),
                    Spent::default(),
                );
            }
        }
        if let Err(error) = self.trees.require_at(place, head) {
            return (tree_failure(error), Spent::default());
        }
        let started = std::time::Instant::now();
        let (failure, spent) = self.required(
            &self.settings.before_push,
            place,
            run,
            head,
            Some(head),
            "before push",
        );
        if let Some(failure) = failure {
            return (failure, spent);
        }
        if self.stop.load(Ordering::Relaxed) {
            return (Step::Stopped, spent);
        }
        if started.elapsed() >= time_left(run) {
            return (limit(Limit::Time), spent);
        }
        let (title, body) = publication_text(
            run.key(),
            head,
            &[item.id],
            &[],
            checks.all().len(),
            !run.pipeline().has_review(),
        );
        let evidence = PushEvidence {
            head,
            expected_remote: self.began_at,
        };
        let step = match publisher.publish(place, &self.settings.base, evidence, &title, &body) {
            Ok(Publication::Rebased(onto)) => Step::Rebased(onto),
            Ok(Publication::Opened(pull_request)) => Step::Published(pull_request),
            Err(PublishError::Tree(error)) => tree_failure(error),
            Err(PublishError::Policy(why)) => Step::Failed(Failure::WorkChanged(why)),
            Err(PublishError::Forge(_)) => {
                broken("the forge could not open the pull request".to_owned())
            }
        };
        (step, Spent::time(elapsed(started.elapsed())))
    }
}
