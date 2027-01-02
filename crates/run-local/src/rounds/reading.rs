//! The work of an agent that only reads the tree: the answer of a step that changes no file, and the
//! proof that the tree is as it was.

use std::sync::atomic::Ordering;

use yw_domain::commit::CommitSha;
use yw_domain::run::pipeline::StepOutcome;
use yw_domain::run::words::SaidToRun;
use yw_run::{
    Assignment, BackRequest, Given, ItemBrief, Order, Spent, Step, Work, Workplace,
    after_a_cut_in_words, answer_of, implementer_prompt,
};

use super::ends::{agent_outcome, broken, time_left, tree_failure};
use super::named::readable;
use super::{Progress, Rounds};
use crate::metrics::StageMetric;

impl Rounds<'_> {
    /// The implementer's answer in words, in the session its work goes on with. Nothing it says here
    /// tells of the change, which nobody made yet.
    pub(super) fn answer(
        &self,
        item: &ItemBrief<'_>,
        assignment: Assignment,
        place: &Workplace,
        progress: &mut Progress,
        metric: &mut StageMetric,
    ) -> (Step, Spent) {
        let run = &progress.run;
        let at = match self.trees.clean_head(place) {
            Ok(at) => at,
            Err(error) => return (tree_failure(error), Spent::default()),
        };
        let word_pictures = self.word_pictures_at_hand(run);
        let changed = self.files_to_hand_over(run, place);
        let change_there = match self.change_there(run, place) {
            Ok(change) => change,
            Err(error) => return (tree_failure(error), Spent::default()),
        };
        let known = run.given();
        let given = Given {
            word_pictures: Some(&word_pictures),
            handing_over: progress.handing_over(changed.as_deref()),
            work_there: self.work_there(&known, change_there.as_deref()),
            ..known
        };
        let prompt = implementer_prompt(item, assignment, &[], given);
        let prompt = if run.was_cut_off() {
            after_a_cut_in_words(&prompt, known.outcomes)
        } else {
            prompt
        };
        let order = Order {
            prompt: &prompt,
            work: Work::Answer {
                session: progress.session.as_ref(),
            },
            budget: run.limits().budget_left(run.spent()),
            profile: &self.settings.implementer_profile,
            readable: &readable(item, None, &word_pictures),
        };
        let launched = match self.records_of(run) {
            Ok(records) => self.agents.launch(
                self.implementer,
                &order,
                self.place(run, place, &records),
                self.trees.time_left(time_left(run)),
            ),
            Err(why) => return (broken(why), Spent::default()),
        };
        progress.measure(&launched.outcome);
        let run = &progress.run;
        let (answer, spent) = agent_outcome(launched, metric);
        let step = run.step_now().map_or("", |step| step.name.as_str());
        let changed = format!("the agent changed files in step '{step}', which only answers");
        let ended = broken(changed.clone());
        if let Some(step) = self.changed_by_a_reader(place, &at, &changed, ended) {
            return (step, spent);
        }
        let answer = match answer {
            Ok(answer) => answer,
            Err(step) => return (step, spent),
        };
        if let Some(session) = answer.session {
            progress.session = Some(session);
        }
        let private = self.private_directories(place);
        let private: Vec<&str> = private.iter().map(String::as_str).collect();
        let report = match self.report_of(answer.said, progress.session.is_some(), &private) {
            Ok(report) => report,
            Err(step) => return (step, spent),
        };
        progress.hear(&report);
        let text = answer_of(&report, &private);
        let outcome = StepOutcome::parse(&report.outcome).ok();
        (self.leave_with(text, outcome, progress, spent), spent)
    }

    /// The step that leaves an answer with `text`, which came to `outcome` and took `spent`, and with what
    /// the person said meanwhile. A run stopped by then leaves their words where they wait.
    fn leave_with(
        &self,
        text: String,
        outcome: Option<StepOutcome>,
        progress: &mut Progress,
        spent: Spent,
    ) -> Step {
        let left = Step::Explained {
            text: text.clone(),
            outcome: outcome.clone(),
            said: None,
        };
        // Their words are asked for only while another agent may start. This one is counted by what it
        // `spent`, and no more as one at work, whose usage nobody knows.
        let mut returned = progress.run.clone();
        returned.mark_agent_returned();
        let said = match returned.after(left, spent) {
            Ok(left) => progress.next_words_at(&left, self.words),
            Err(_) => None,
        };
        // Words that ask to go back are for no agent that works from here on. They wait for the next look.
        let is_heard = |said: &SaidToRun| BackRequest::try_from(said.clone()).is_err();
        let said = said.filter(is_heard).map(Box::new);
        if self.stop.load(Ordering::Relaxed) {
            return Step::Stopped;
        }
        Step::Explained {
            text,
            outcome,
            said,
        }
    }

    /// The end of a run whose agent was only to read and did not leave the tree at `at`: `ended`, once
    /// the tree is back there. `changed` says what the agent did. None when all is as it was.
    pub(super) fn changed_by_a_reader(
        &self,
        place: &Workplace,
        at: &CommitSha,
        changed: &str,
        ended: Step,
    ) -> Option<Step> {
        if let Err(error) = self.trees.require_branch(place) {
            return Some(tree_failure(error));
        }
        match self.trees.is_at(&place.tree, at) {
            Ok(true) => None,
            Ok(false) => Some(match self.trees.restore(&place.tree, at) {
                Ok(()) => ended,
                Err(error) => broken(format!(
                    "{changed} and git could not restore it: {}",
                    error.diagnostic()
                )),
            }),
            Err(error) => Some(broken(error.diagnostic().into_owned())),
        }
    }
}
