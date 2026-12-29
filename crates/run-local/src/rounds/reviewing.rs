//! The review of the work by another agent.

use yw_run::{
    AskedFor, Failure, ItemBrief, Limit, Order, Said, Spent, Step, Work, Workplace, reviewer_prompt,
};

use super::ends::{agent_outcome, broken, limit, time_left, tree_failure};
use super::named::readable;
use super::{Progress, Rounds};
use crate::metrics::StageMetric;

impl Rounds<'_> {
    /// Another agent's review of the work, which must leave the tree as it found it.
    pub(super) fn review(
        &self,
        item: &ItemBrief<'_>,
        place: &Workplace,
        progress: &mut Progress,
        metric: &mut StageMetric,
    ) -> (Step, Spent) {
        let run = &progress.run;
        let Some(checks) = run.checks() else {
            return (
                broken("there are no checks to review by".to_owned()),
                Spent::default(),
            );
        };
        let Some(at) = run.checked_head() else {
            return (Step::Recheck, Spent::default());
        };
        if let Err(error) = self.trees.require_at(place, at) {
            return (tree_failure(error), Spent::default());
        }
        let prepared = self.records_of(run).and_then(|records| {
            let diff = self
                .trees
                .diff(&place.tree, &place.base, at)
                .map_err(|error| error.diagnostic().into_owned())?;
            Ok((records, diff))
        });
        let (records, diff) = match prepared {
            Ok(prepared) => prepared,
            Err(why) => return (broken(why), Spent::default()),
        };
        let pictures = self.pictures_at_hand(progress, at);
        let word_pictures = self.word_pictures_at_hand(run);
        let prompt = reviewer_prompt(
            item,
            &diff,
            checks,
            AskedFor {
                word_pictures: Some(&word_pictures),
                ..run.asked_for()
            },
            &progress.reply,
            pictures.as_ref(),
        );
        let order = Order {
            prompt: &prompt,
            work: Work::Review,
            budget: run.limits().budget_left(run.spent()),
            profile: &self.settings.reviewer_profile,
            readable: &readable(item, pictures.as_ref(), &word_pictures),
        };
        let launched = self.agents.launch(
            self.reviewer,
            &order,
            self.place(run, place, &records),
            self.trees.time_left(time_left(run)),
        );
        let (answer, spent) = agent_outcome(launched, metric);
        if let Some(step) = self.changed_by_a_reader(
            place,
            at,
            "the reviewer changed the work",
            Step::Failed(Failure::ReviewerChangedTheWork),
        ) {
            return (step, spent);
        }
        let answer = match answer {
            Ok(answer) => answer,
            Err(step) => return (step, spent),
        };
        let step = match answer.said {
            Said::Reviewed(review) => {
                progress.reviews = progress.reviews.saturating_add(1);
                Step::Reviewed(review)
            }
            Said::OutOfBudget => limit(Limit::Budget),
            Said::Done(_) | Said::Asked(_) => broken(format!(
                "{} ended its review without a verdict",
                self.reviewer.program.name()
            )),
            Said::Broken(_) => Step::CutOff,
        };
        (step, spent)
    }
}
