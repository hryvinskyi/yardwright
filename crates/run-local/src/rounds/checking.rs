//! The commands that judge the work of a step.

use std::borrow::Cow;

use yw_domain::commit::CommitSha;
use yw_run::{Does, Expect, Run, Spent, Step, Workplace};

use super::Rounds;
use super::ends::{broken, check_failure, elapsed, time_left, tree_failure};
use crate::checks::{CheckedOutcome, Judges};
use crate::settings::CheckCommand;

impl Rounds<'_> {
    /// The commands that judge the work in the step the run stands on, and how each has to end.
    fn judges(&self, run: &Run) -> (Cow<'_, [CheckCommand]>, Expect) {
        match run.step_now().map(|step| &step.does) {
            Some(Does::Checks(yw_run::Judges::Own { commands, expect })) => {
                (commands.iter().map(CheckCommand::from).collect(), *expect)
            }
            _ => (Cow::Borrowed(&self.settings.checks), Expect::Pass),
        }
    }

    /// The judges of the run's step on the work.
    pub(super) fn check(
        &self,
        place: &Workplace,
        run: &Run,
        proof: &mut Option<CommitSha>,
    ) -> (Step, Spent) {
        let head = match self.trees.clean_head(place) {
            Ok(head) => head,
            Err(error) => return (tree_failure(error), Spent::default()),
        };
        let records = match self.records_of(run) {
            Ok(records) => records,
            Err(why) => return (broken(why), Spent::default()),
        };
        let (commands, expect) = self.judges(run);
        let judges = Judges {
            commands: &commands,
            expect,
            evidence_head: None,
        };
        let checked = self.checker.run_stage(
            judges,
            self.place(run, place, &records),
            self.trees.time_left(time_left(run)),
            || self.trees.require_at(place, &head),
        );
        let spent = Spent::time(elapsed(checked.took));
        let step = match checked.outcome {
            CheckedOutcome::Ran(checks) => {
                *proof = Some(head);
                Step::Checked(checks)
            }
            other @ (CheckedOutcome::OutOfTime
            | CheckedOutcome::Stopped
            | CheckedOutcome::NotRun(_)
            | CheckedOutcome::HeldUp(_)
            | CheckedOutcome::WorkChanged(_)
            | CheckedOutcome::NotIgnored(_)) => check_failure(other),
        };
        (step, spent)
    }
}
