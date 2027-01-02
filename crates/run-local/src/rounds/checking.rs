//! What judges the work of a step.

use std::collections::BTreeMap;

use yw_domain::commit::CommitSha;
use yw_run::{Does, Expect, Judges, PipelineStep, Run, Spent, Step, StepCommand, Workplace};

use super::ends::{broken, check_failure, elapsed, time_left, tree_failure};
use super::{Progress, Rounds};
use crate::checks::{CheckedOutcome, Judge, Work};
use crate::settings::ProjectCheck;
use crate::trees::TreeError;

impl Rounds<'_> {
    /// What judges the `work` in the `step` that the run stands on: its own commands, else the checks of the
    /// settings.
    fn judges<'j>(
        &'j self,
        step: Option<&'j PipelineStep>,
        work: Work<'j>,
    ) -> Vec<Box<dyn Judge + 'j>> {
        let checker = self.checker;
        if let Some(Does::Checks(Judges::Own {
            commands, expect, ..
        })) = step.map(|step| &step.does)
        {
            let judge =
                |own: &'j StepCommand| checker.by_command((&own.name, &own.command), *expect, None);
            return commands.iter().map(judge).collect();
        }
        let judge = |check: &'j ProjectCheck| match check {
            ProjectCheck::Command(check) => {
                checker.by_command((&check.name, &check.command), Expect::Pass, None)
            }
            ProjectCheck::Extension(check) => checker.by_extension(check, work),
        };
        self.settings.checks.iter().map(judge).collect()
    }

    /// What a program that is plugged in is told of the work that it judges beside where it is.
    fn context(&self, run: &Run) -> BTreeMap<String, String> {
        let step = run.step_now().map(|step| ("step", step.name.to_string()));
        [
            ("project", self.project.to_owned()),
            ("run", run.key().to_string()),
            ("attempt", (run.fixes() + 1).to_string()),
        ]
        .into_iter()
        .chain(step)
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
    }

    /// Whether `step` is for files of which the work at `head` changed none: what its branch holds beside its
    /// base, also of work that it began from.
    pub(super) fn is_for_other_files(
        &self,
        step: &PipelineStep,
        place: &Workplace,
        head: &CommitSha,
    ) -> Result<bool, TreeError> {
        if step.when_changed().is_empty() {
            return Ok(false);
        }
        let changed = self.trees.changed_paths(place, None, Some(head))?;
        let changed = changed.into_iter().map(String::from_utf8);
        // No pattern says anything of a name that is no text, so the step could be for that file.
        let changed: Result<Vec<_>, _> = changed.collect();
        Ok(changed.is_ok_and(|changed| !step.is_for(&changed)))
    }

    /// The judges of the run's step on the work, and those of the steps beside it.
    pub(super) fn check(
        &self,
        place: &Workplace,
        progress: &mut Progress,
        proof: &mut Option<CommitSha>,
    ) -> (Step, Spent) {
        let run = &progress.run;
        let head = match self.trees.clean_head(place) {
            Ok(head) => head,
            Err(error) => return (tree_failure(error), Spent::default()),
        };
        let has_nothing_to_check = run.step_now().map_or(Ok(false), |step| {
            self.is_for_other_files(step, place, &head)
        });
        let has_nothing_to_check = match has_nothing_to_check {
            Ok(has_nothing) => has_nothing,
            Err(error) => return (tree_failure(error), Spent::default()),
        };
        let beside = match self.beside(place, run, &head) {
            Ok(beside) => beside,
            Err(ended) => return (ended, Spent::default()),
        };
        let judged = run
            .step_now()
            .and_then(|step| run.judged_beside(&step.name, &head))
            .map(|judged| judged.checks.clone());
        let (done, came) = self.while_beside(beside, (run, place, &head), || {
            if has_nothing_to_check {
                (Step::NothingToCheck, Spent::default())
            } else if let Some(judged) = &judged {
                (Step::Checked(judged.clone()), Spent::default())
            } else {
                self.check_here(place, run, &head, proof)
            }
        });
        came.written_into(&mut progress.run, &head, done)
    }

    /// The judges of the run's step on the work at `head`.
    fn check_here(
        &self,
        place: &Workplace,
        run: &Run,
        head: &CommitSha,
        proof: &mut Option<CommitSha>,
    ) -> (Step, Spent) {
        let records = match self.records_of(run) {
            Ok(records) => records,
            Err(why) => return (broken(why), Spent::default()),
        };
        let context = self.context(run);
        let work = Work {
            extensions: self.extensions,
            trees: self.trees,
            commit: head,
            context: &context,
        };
        let judges = self.judges(run.step_now(), work);
        let checked = self.checker.run_stage(
            &judges,
            self.place(run, place, &records),
            self.trees.time_left(time_left(run)),
            &|| self.trees.require_at(place, head),
        );
        let spent = Spent::time(elapsed(checked.took));
        let step = match checked.outcome {
            CheckedOutcome::Ran(checks) => {
                *proof = Some(head.clone());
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
