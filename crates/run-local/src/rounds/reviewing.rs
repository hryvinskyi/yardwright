//! The review of the work by another agent: the one its pipeline asks for, and one that its person asks
//! for once the pull request is open.

use std::io;

use yw_domain::commit::CommitSha;
use yw_run::{
    Answer, AskedFor, Failure, ItemBrief, Limit, Order, PicturesAtHand, Requested, Said, Spent,
    Step, WordPicturesAtHand, Work, Workplace, requested_review_prompt, reviewer_prompt,
};

use super::beside::Beside;
use super::ends::{agent_outcome, broken, limit, time_left, tree_failure};
use super::named::readable;
use super::{Progress, Rounds};
use crate::metrics::StageMetric;
use crate::outputs::StageRecords;

/// The commit under review, and what a reviewer is given of it.
struct UnderReview<'a> {
    place: &'a Workplace,
    at: &'a CommitSha,
    records: StageRecords,
    diff: String,
    pictures: Option<PicturesAtHand>,
    word_pictures: WordPicturesAtHand,
}

impl Rounds<'_> {
    /// Another agent's review of the work, which must leave the tree as it found it. `save` writes down a
    /// review that is done before the steps beside it are.
    pub(super) fn review(
        &self,
        item: &ItemBrief<'_>,
        place: &Workplace,
        progress: &mut Progress,
        metric: &mut StageMetric,
        save: &mut dyn FnMut(&Progress) -> io::Result<()>,
    ) -> io::Result<(Step, Spent)> {
        let run = &progress.run;
        let Some(checks) = run.checks() else {
            return Ok((
                broken("there are no checks to review by".to_owned()),
                Spent::default(),
            ));
        };
        let Some(at) = run.checked_head().cloned() else {
            return Ok((Step::Recheck, Spent::default()));
        };
        if let Err(error) = self.trees.require_at(place, &at) {
            return Ok((tree_failure(error), Spent::default()));
        }
        let beside = match self.beside(place, run, &at) {
            Ok(beside) => beside,
            Err(ended) => return Ok((ended, Spent::default())),
        };
        if let Some(review) = run.kept_review(&at).cloned() {
            let kept = || (Step::Reviewed(review), Spent::default());
            let (done, came) = self.while_beside(beside, (run, place, &at), kept);
            return Ok(came.written_into(&mut progress.run, &at, done));
        }
        let seen = match self.under_review(progress, place, &at) {
            Ok(seen) => seen,
            Err(why) => return Ok((broken(why), Spent::default())),
        };
        let prompt = reviewer_prompt(
            item,
            &seen.diff,
            checks,
            AskedFor {
                word_pictures: Some(&seen.word_pictures),
                ..run.asked_for()
            },
            &progress.reply,
            seen.pictures.as_ref(),
        );
        self.judged(item, &prompt, (&seen, beside), (progress, metric), save)
    }

    /// The review that the person of the run asked for, of the branch as it stands: also of work that the
    /// pull request does not show, and of work that no checks passed on. It leaves the tree as it found
    /// it too.
    pub(super) fn look_over(
        &self,
        item: &ItemBrief<'_>,
        place: &Workplace,
        progress: &mut Progress,
        metric: &mut StageMetric,
        save: &mut dyn FnMut(&Progress) -> io::Result<()>,
    ) -> io::Result<(Step, Spent)> {
        let run = &progress.run;
        let Some(request) = run.review_request() else {
            return Ok((
                broken("nobody asked for this review".to_owned()),
                Spent::default(),
            ));
        };
        let at = match self.trees.clean_head(place) {
            Ok(at) => at,
            Err(error) => return Ok((tree_failure(error), Spent::default())),
        };
        let seen = match self.under_review(progress, place, &at) {
            Ok(seen) => seen,
            Err(why) => return Ok((broken(why), Spent::default())),
        };
        let prompt = requested_review_prompt(
            item,
            &seen.diff,
            Requested {
                by: request,
                shown: self.shown.filter(|shown| **shown != at),
            },
            AskedFor {
                word_pictures: Some(&seen.word_pictures),
                ..run.asked_for()
            },
            &progress.reply,
            seen.pictures.as_ref(),
        );
        self.judged(item, &prompt, (&seen, Vec::new()), (progress, metric), save)
    }

    /// The commit `at` of the work at `place`, as a reviewer is given it, or why it could not be read.
    fn under_review<'a>(
        &self,
        progress: &Progress,
        place: &'a Workplace,
        at: &'a CommitSha,
    ) -> Result<UnderReview<'a>, String> {
        let records = self.records_of(&progress.run)?;
        let diff = self
            .trees
            .diff(&place.tree, &place.base, at)
            .map_err(|error| error.diagnostic().into_owned())?;
        Ok(UnderReview {
            place,
            at,
            records,
            diff,
            pictures: self.pictures_at_hand(progress, at),
            word_pictures: self.word_pictures_at_hand(&progress.run),
        })
    }

    /// What the reviewer answers to `prompt` about the work it is given in `seen`, while the steps `beside`
    /// judge that work too.
    fn judged(
        &self,
        item: &ItemBrief<'_>,
        prompt: &str,
        (seen, beside): (&UnderReview<'_>, Vec<Beside>),
        (progress, metric): (&mut Progress, &mut StageMetric),
        save: &mut dyn FnMut(&Progress) -> io::Result<()>,
    ) -> io::Result<(Step, Spent)> {
        let run = &progress.run;
        let others_judge = !beside.is_empty();
        let order = Order {
            prompt,
            work: Work::Review,
            budget: run.limits().budget_left(run.spent()),
            profile: &self.settings.reviewer_profile,
            readable: &readable(item, seen.pictures.as_ref(), &seen.word_pictures),
        };
        let ((answer, spent, saved), came) =
            self.while_beside(beside, (run, seen.place, seen.at), || {
                let launched = self.agents.launch(
                    self.reviewer,
                    &order,
                    self.place(run, seen.place, &seen.records),
                    self.trees.time_left(time_left(run)),
                );
                let (answer, spent) = agent_outcome(launched, metric);
                let saved = match &answer {
                    Ok(Answer {
                        said: Said::Reviewed(review),
                        ..
                    }) if others_judge => save(&Progress {
                        run: run.with_review_done(seen.at.clone(), review.clone(), spent),
                        reviews: progress.reviews.saturating_add(1),
                        ..progress.clone()
                    }),
                    Ok(_) | Err(_) => Ok(()),
                };
                (answer, spent, saved)
            });
        saved?;
        // Looked at once nothing runs there any more, for a command may leave a file for a while.
        let changed = if came.found_the_tree_changed() {
            None
        } else {
            self.changed_by_a_reader(
                seen.place,
                seen.at,
                "the reviewer changed the work",
                Step::Failed(Failure::ReviewerChangedTheWork),
            )
        };
        let step = match (changed, answer) {
            (Some(step), _) | (None, Err(step)) => step,
            (None, Ok(answer)) => self.verdict(answer, progress),
        };
        Ok(came.written_into(&mut progress.run, seen.at, (step, spent)))
    }

    /// What the `answer` of a reviewer that left the tree as it was makes of the run.
    fn verdict(&self, answer: Answer, progress: &mut Progress) -> Step {
        match answer.said {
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
        }
    }
}
