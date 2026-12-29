//! The commands that have to succeed on a commit before it goes any further.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use yw_domain::commit::CommitSha;
use yw_run::{Expect, Run, Spent, Step, Workplace};

use super::ends::{broken, check_failure, elapsed, time_left, tree_failure};
use super::records::{records_of, step_place};
use crate::checks::{CheckedOutcome, Checker, Judges};
use crate::settings::{CheckCommand, RunSettings};
use crate::trees::Trees;

/// Runs the required pre-push commands on the approved object.
///
/// # Errors
/// The run step and elapsed time when stopped or when required evidence is absent.
pub fn before_publication(
    checker: &Checker<'_>,
    trees: &Trees,
    settings: &RunSettings,
    records: &Path,
    run: &Run,
    stop: &AtomicBool,
) -> Result<Spent, Box<(Step, Spent)>> {
    if stop.load(Ordering::Relaxed) {
        return Err(Box::new((Step::Stopped, Spent::default())));
    }
    let (Some(place), Some(head)) = (run.workplace(), run.checked_head()) else {
        let unavailable = broken("the approved commit is unavailable".to_owned());
        return Err(Box::new((unavailable, Spent::default())));
    };
    // A resumed attempt may have waited while its tree changed. Check the
    // recorded commit before asking for evidence as well as after each command.
    if !settings.before_push.is_empty()
        && let Err(error) = trees.require_at(place, head)
    {
        return Err(Box::new((tree_failure(error), Spent::default())));
    }
    let (failure, spent) = RequiredChecks {
        checker,
        trees,
        records,
    }
    .run(
        &settings.before_push,
        place,
        run,
        head,
        Some(head),
        "before push",
    );
    if let Some(failure) = failure {
        return Err(Box::new((failure, spent)));
    }
    if stop.load(Ordering::Relaxed) {
        return Err(Box::new((Step::Stopped, spent)));
    }
    Ok(spent)
}

pub(super) struct RequiredChecks<'a> {
    pub(super) checker: &'a Checker<'a>,
    pub(super) trees: &'a Trees,
    pub(super) records: &'a Path,
}

impl RequiredChecks<'_> {
    pub(super) fn run(
        &self,
        commands: &[CheckCommand],
        place: &Workplace,
        run: &Run,
        head: &CommitSha,
        evidence_head: Option<&CommitSha>,
        stage: &str,
    ) -> (Option<Step>, Spent) {
        if commands.is_empty() {
            return (None, Spent::default());
        }
        let records = match records_of(self.records, run) {
            Ok(records) => records,
            Err(why) => return (Some(broken(why)), Spent::default()),
        };
        let judges = Judges {
            commands,
            expect: Expect::Pass,
            evidence_head,
        };
        let checked = self.checker.run_stage(
            judges,
            step_place(run, place, &records),
            self.trees.time_left(time_left(run)),
            || self.trees.require_at(place, head),
        );
        let failure = match checked.outcome {
            CheckedOutcome::Ran(checks) if checks.passed() => None,
            CheckedOutcome::Ran(checks) => {
                let failed: Vec<_> = checks
                    .all()
                    .iter()
                    .filter(|check| !check.passed)
                    .map(|check| check.name.as_str())
                    .collect();
                Some(broken(format!(
                    "required commands failed {stage}: {}",
                    failed.join(", ")
                )))
            }
            other @ (CheckedOutcome::OutOfTime
            | CheckedOutcome::Stopped
            | CheckedOutcome::NotRun(_)
            | CheckedOutcome::HeldUp(_)
            | CheckedOutcome::WorkChanged(_)
            | CheckedOutcome::NotIgnored(_)) => Some(check_failure(other)),
        };
        (failure, Spent::time(elapsed(checked.took)))
    }
}
