//! The refused and the cancelled jobs of the forge that a run has started again: which they are, and whether
//! the forge took the request where no answer says so.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use yw_run::CiStanding;
use yw_run_local::{CiJob, Rerun};

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::saved::checkpoint;
use crate::failure::Failure;

/// How often in a row a workflow has to be over, and for how long, before a request nobody answered counts as not
/// taken: the forge shows a new run of its jobs a moment later.
const LOOKS: u32 = 3;
const LONG_ENOUGH: Duration = Duration::from_secs(10);

/// The jobs of a workflow that refused the commit or were cut off.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Again {
    workflow: u64,
    jobs: BTreeSet<u64>,
    /// Whether one of them refused the commit. While that stands, the others need not run.
    has_refused: bool,
}

/// What to start again of `jobs`, those with a refusal first. Nothing where a refusal belongs to no workflow, as it
/// would stand all the same.
fn to_start_again(jobs: &[CiJob]) -> Vec<Again> {
    let of = |standing: CiStanding| {
        jobs.iter()
            .filter(move |job| job.check.standing == standing)
    };
    let refused = of(CiStanding::Refused).map(|job| job.workflow);
    let Some(refused) = refused.collect::<Option<BTreeSet<_>>>() else {
        return Vec::new();
    };
    let cut_off: BTreeSet<_> = of(CiStanding::Cancelled)
        .filter_map(|job| job.workflow)
        .filter(|workflow| !refused.contains(workflow))
        .collect();
    let again = |workflow: u64, has_refused: bool| Again {
        workflow,
        jobs: of(CiStanding::Refused)
            .chain(of(CiStanding::Cancelled))
            .filter(|job| job.workflow == Some(workflow))
            .filter_map(|job| job.job)
            .collect(),
        has_refused,
    };
    let refused = refused.into_iter().map(|workflow| again(workflow, true));
    let cut_off = cut_off.into_iter().map(|workflow| again(workflow, false));
    refused.chain(cut_off).collect()
}

/// A workflow that the forge may have started again: the request left, and no answer came.
#[derive(Debug)]
struct Unsure {
    again: Again,
    /// How often it was over since, and from when on.
    over: u32,
    since: Option<Instant>,
}

impl Unsure {
    fn of(again: Again) -> Self {
        Self {
            again,
            over: 0,
            since: None,
        }
    }

    /// Whether the forge took the request, by the jobs it has `listed` by `now` and by whether the workflow
    /// `is_over`, where that could be read. `None` while neither tells.
    fn was_taken(
        &mut self,
        listed: &BTreeSet<u64>,
        is_over: impl FnOnce() -> Option<bool>,
        now: Instant,
    ) -> Option<bool> {
        if !self.again.jobs.is_subset(listed) || !is_over()? {
            return Some(true);
        }
        let since = *self.since.get_or_insert(now);
        self.over += 1;
        let is_long_enough = now.duration_since(since) >= LONG_ENOUGH;
        (self.over >= LOOKS && is_long_enough).then_some(false)
    }
}

/// The requests of an earlier wait whose old jobs are among `jobs` all the same, by the jobs that were to be
/// `restarted`: whether the forge took them is not known, as that wait can have been cut off.
fn left_open(jobs: &[CiJob], restarted: &BTreeSet<u64>) -> Vec<Unsure> {
    let is_restarted = |job: &&CiJob| job.job.is_some_and(|id| restarted.contains(&id));
    let old: Vec<_> = jobs.iter().filter(is_restarted).cloned().collect();
    to_start_again(&old).into_iter().map(Unsure::of).collect()
}

/// The requests of one wait to start jobs again.
#[derive(Debug, Default)]
pub(super) struct Reruns {
    /// `None` until the wait has seen its first jobs.
    unsure: Option<Vec<Unsure>>,
}

impl Reruns {
    /// Starts the refused and the cancelled ones of `jobs` again by `ask`. Whether the run has something new to
    /// wait for. They are written down before the forge is asked, so that a run cut off in between neither asks
    /// again nor takes their old answer for a new one.
    ///
    /// # Errors
    /// A [`Failure`] when the journal cannot be written.
    pub(super) fn start(
        &mut self,
        jobs: &[CiJob],
        journal: &Journal,
        record: &mut Record,
        ask: impl Fn(u64) -> Rerun,
    ) -> Result<bool, Failure> {
        let chosen = to_start_again(jobs);
        let Some(ci) = record.ci.as_mut().filter(|_| !chosen.is_empty()) else {
            return Ok(false);
        };
        ci.reruns += 1;
        ci.restarted
            .extend(chosen.iter().flat_map(|again| &again.jobs));
        checkpoint(journal, record)?;
        let asked = asked(chosen, ask);
        let waits = asked.waits;
        self.unsure.get_or_insert_default().extend(asked.unsure);
        forget(&asked.untaken, journal, record)?;
        Ok(waits)
    }

    /// Settles what the forge took of the requests that nobody answered, those of an earlier wait among them, by the
    /// `jobs` it lists now. The old answer of the others counts again.
    ///
    /// # Errors
    /// A [`Failure`] when the journal cannot be written.
    pub(super) fn settle(
        &mut self,
        jobs: &[CiJob],
        journal: &Journal,
        record: &mut Record,
        is_over: impl Fn(u64) -> Option<bool>,
    ) -> Result<(), Failure> {
        let listed: BTreeSet<_> = jobs.iter().filter_map(|job| job.job).collect();
        let now = Instant::now();
        let mut untaken = BTreeSet::new();
        let restarted = record.ci.as_ref().map(|ci| &ci.restarted);
        let earlier = || restarted.map_or_else(Vec::new, |jobs_of| left_open(jobs, jobs_of));
        self.unsure.get_or_insert_with(earlier).retain_mut(|one| {
            let workflow = one.again.workflow;
            let taken = one.was_taken(&listed, || is_over(workflow), now);
            if taken == Some(false) {
                untaken.append(&mut one.again.jobs);
            }
            taken.is_none()
        });
        forget(&untaken, journal, record)
    }
}

/// What came of the requests to start jobs again.
#[derive(Debug, Default)]
struct Asked {
    /// The jobs that stay as they are.
    untaken: BTreeSet<u64>,
    unsure: Vec<Unsure>,
    /// Whether some run again, or may do so.
    waits: bool,
}

/// Has each of the `chosen` started again by `ask`. Once a refusal stays, the rest is not asked for.
fn asked(chosen: Vec<Again>, ask: impl Fn(u64) -> Rerun) -> Asked {
    let mut asked = Asked::default();
    let mut refusal_stays = false;
    for mut again in chosen {
        let answer = if refusal_stays {
            Rerun::Refused
        } else {
            ask(again.workflow)
        };
        match answer {
            Rerun::Taken => asked.waits = true,
            Rerun::Refused => {
                refusal_stays |= again.has_refused;
                asked.untaken.append(&mut again.jobs);
            }
            Rerun::Unknown => {
                asked.waits = true;
                asked.unsure.push(Unsure::of(again));
            }
        }
    }
    asked
}

/// Lets the old answer of the jobs `untaken` count again.
fn forget(untaken: &BTreeSet<u64>, journal: &Journal, record: &mut Record) -> Result<(), Failure> {
    let Some(ci) = record.ci.as_mut().filter(|_| !untaken.is_empty()) else {
        return Ok(());
    };
    ci.restarted.retain(|job| !untaken.contains(job));
    journal.note("ci_jobs_do_not_run_again");
    checkpoint(journal, record)
}

#[cfg(test)]
mod tests {
    use yw_run::CiCheck;

    use super::*;

    fn job(id: u64, workflow: Option<u64>, standing: CiStanding) -> CiJob {
        CiJob {
            check: CiCheck {
                name: format!("job {id}"),
                standing,
            },
            job: Some(id),
            workflow,
        }
    }

    #[test]
    fn a_job_that_was_cut_off_never_keeps_a_refused_one_from_running_again() {
        use CiStanding::{Cancelled, Refused};
        use Rerun::{Refused as No, Taken as Yes, Unknown};
        let refused = || job(1, Some(31), Refused);
        let cut_off = || job(2, Some(30), Cancelled);
        let another = || job(4, Some(32), Refused);
        // The answers of the workflows 30, 31 and 32, and which jobs stay as they are.
        for (jobs, answers, waits, untaken, unsure) in [
            (vec![cut_off(), refused()], [Yes, Yes, No], true, vec![], 0),
            (vec![cut_off(), refused()], [No, Yes, No], true, vec![2], 0),
            (
                vec![cut_off(), refused()],
                [Yes, No, No],
                false,
                vec![1, 2],
                0,
            ),
            (
                vec![cut_off(), refused()],
                [Yes, Unknown, No],
                true,
                vec![],
                1,
            ),
            (vec![refused(), another()], [No, Yes, No], true, vec![4], 0),
            (
                vec![refused(), another()],
                [No, No, Yes],
                false,
                vec![1, 4],
                0,
            ),
            (vec![cut_off()], [Yes, No, No], true, vec![], 0),
            (vec![cut_off()], [No, No, No], false, vec![2], 0),
            (vec![cut_off()], [Unknown, No, No], true, vec![], 1),
            (
                vec![refused(), job(3, None, Refused)],
                [No, Yes, No],
                false,
                vec![],
                0,
            ),
            (
                vec![refused(), job(3, None, Cancelled)],
                [No, Yes, No],
                true,
                vec![],
                0,
            ),
        ] {
            let by = |workflow: u64| {
                let [thirtieth, next, last] = answers;
                match workflow {
                    30 => thirtieth,
                    31 => next,
                    _ => last,
                }
            };
            let asked = asked(to_start_again(&jobs), by);
            let stays: Vec<_> = asked.untaken.into_iter().collect();
            assert_eq!(
                (asked.waits, stays, asked.unsure.len()),
                (waits, untaken, unsure),
                "{jobs:?} where the forge answers {answers:?}"
            );
        }
    }

    #[test]
    fn a_request_nobody_answered_counts_as_taken_once_its_jobs_go_and_as_not_taken_when_nothing_moves()
     {
        let old = [1, 2];
        let begun = Instant::now();
        // Each look: the second it was made in, the old jobs that are listed, and whether the workflow is over.
        for (case, looks, taken) in [
            (
                "a job is gone",
                vec![(0, &old[1..], Some(true))],
                Some(true),
            ),
            ("it runs", vec![(0, &old[..], Some(false))], Some(true)),
            (
                "it runs at last",
                vec![(0, &old[..], Some(true)), (30, &old, Some(false))],
                Some(true),
            ),
            (
                "over for long and seen twice",
                vec![(0, &old, Some(true)), (60, &old, Some(true))],
                None,
            ),
            (
                "over at three looks in a moment",
                vec![
                    (0, &old, Some(true)),
                    (4, &old, Some(true)),
                    (9, &old, Some(true)),
                ],
                None,
            ),
            (
                "a look that told nothing",
                vec![
                    (0, &old, Some(true)),
                    (5, &old, None),
                    (10, &old, Some(true)),
                ],
                None,
            ),
            (
                "over for long",
                vec![
                    (0, &old, Some(true)),
                    (5, &old, Some(true)),
                    (10, &old, Some(true)),
                ],
                Some(false),
            ),
        ] {
            let again = Again {
                workflow: 31,
                jobs: old.into(),
                has_refused: true,
            };
            let mut unsure = Unsure::of(again);
            let mut said = None;
            for (second, listed, is_over) in looks {
                assert_eq!(said, None, "{case}");
                let listed = listed.iter().copied().collect();
                let now = begun + Duration::from_secs(second);
                said = unsure.was_taken(&listed, || is_over, now);
            }
            assert_eq!(said, taken, "{case}");
        }
    }
}
