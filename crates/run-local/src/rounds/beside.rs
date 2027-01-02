//! The steps that judge the work while something else is done with it, each in a thread of its own.

use std::thread;
use std::time::Duration;

use yw_domain::commit::CommitSha;
use yw_domain::run::pipeline::PipelineName;
use yw_run::{
    Does, Expect, Failure, JudgedBeside, Judges, Run, Spent, Step, StepCommand, Workplace,
};

use super::Rounds;
use super::ends::{broken, check_failure, elapsed, time_left, tree_failure};
use super::records::{records_beside, step_place};
use crate::checks::{Checked, CheckedOutcome};
use crate::outputs::StageRecords;

/// A step that is to judge the work beside another.
pub(super) struct Beside {
    step: PipelineName,
    commands: Vec<StepCommand>,
    expect: Expect,
    records: StageRecords,
}

/// What came of the steps that judged the work beside another.
pub(super) struct CameBeside(Vec<(Beside, Checked)>);

impl Rounds<'_> {
    /// The steps that are to judge the work at `head` beside the one the run stands on: those that did not
    /// yet, and that are for what the work changed.
    pub(super) fn beside(
        &self,
        place: &Workplace,
        run: &Run,
        head: &CommitSha,
    ) -> Result<Vec<Beside>, Step> {
        let mut beside = Vec::new();
        for step in run.steps_beside() {
            let Does::Checks(Judges::Own {
                commands, expect, ..
            }) = &step.does
            else {
                continue;
            };
            if run.is_judged_beside(&step.name, head)
                || self
                    .is_for_other_files(step, place, head)
                    .map_err(tree_failure)?
            {
                continue;
            }
            beside.push(Beside {
                step: step.name.clone(),
                commands: commands.clone(),
                expect: *expect,
                records: records_beside(self.records, run, &step.name).map_err(broken)?,
            });
        }
        Ok(beside)
    }

    /// Does `work` while the steps `beside` judge what is at `head`, and waits for all of them.
    pub(super) fn while_beside<T>(
        &self,
        beside: Vec<Beside>,
        (run, place, head): (&Run, &Workplace, &CommitSha),
        work: impl FnOnce() -> T,
    ) -> (T, CameBeside) {
        let (checker, trees) = (self.checker, self.trees);
        let time = trees.time_left(time_left(run));
        let judge = |step: &Beside| {
            let judges: Vec<_> = step
                .commands
                .iter()
                .map(|own| checker.by_command((&own.name, &own.command), step.expect, None))
                .collect();
            let at = step_place(run, place, &step.records);
            checker.run_stage(&judges, at, time, &|| trees.require_at(place, head))
        };
        let judge = &judge;
        let (done, checked) = thread::scope(|scope| {
            let at_work: Vec<_> = beside
                .iter()
                .map(|step| scope.spawn(move || judge(step)))
                .collect();
            let done = work();
            let checked: Vec<_> = at_work
                .into_iter()
                .map(|thread| {
                    thread.join().unwrap_or_else(|_| Checked {
                        took: Duration::ZERO,
                        outcome: CheckedOutcome::NotRun(
                            "yw broke off while the commands of a step ran".to_owned(),
                        ),
                    })
                })
                .collect();
            (done, checked)
        });
        (done, CameBeside(beside.into_iter().zip(checked).collect()))
    }
}

impl CameBeside {
    /// Whether one of them found the tree changed, which then stays as it is for a person to look at.
    pub(super) fn found_the_tree_changed(&self) -> bool {
        self.0
            .iter()
            .any(|(_, checked)| matches!(checked.outcome, CheckedOutcome::WorkChanged(_)))
    }

    /// Has the `run` keep what they said of the work at `head`. Answers how the stage ends whose own work
    /// ended with `step` and took `spent`: as one of them did that could not judge the work, when that work
    /// did not fail by itself.
    pub(super) fn written_into(
        self,
        run: &mut Run,
        head: &CommitSha,
        (step, spent): (Step, Spent),
    ) -> (Step, Spent) {
        let longest = self
            .0
            .iter()
            .map(|(_, checked)| elapsed(checked.took))
            .max();
        let more = longest.unwrap_or_default() - spent.worked();
        let spent = spent.plus(Spent::time(more.max(time::Duration::ZERO)));
        let mut ended = None;
        for (beside, checked) in self.0 {
            match checked.outcome {
                CheckedOutcome::Ran(checks) => run.record_beside(JudgedBeside {
                    step: beside.step,
                    commit: head.clone(),
                    checks,
                    expect: beside.expect,
                }),
                other @ (CheckedOutcome::OutOfTime
                | CheckedOutcome::Stopped
                | CheckedOutcome::NotRun(_)
                | CheckedOutcome::HeldUp(_)
                | CheckedOutcome::WorkChanged(_)
                | CheckedOutcome::NotIgnored(_)) => {
                    ended.get_or_insert(check_failure(other));
                }
            }
        }
        let step = match (step, ended) {
            (step, None) => step,
            (step @ (Step::Stopped | Step::Failed(_)), Some(ended)) => {
                let tree_changed = matches!(ended, Step::Failed(Failure::WorkChanged(_)));
                if tree_changed { ended } else { step }
            }
            (Step::Reviewed(review), Some(ended)) => {
                run.keep_review(head.clone(), review);
                ended
            }
            (_, Some(ended)) => ended,
        };
        (step, spent)
    }
}
