//! The return of a run whose pull request waits for its person, once its branch is in a tree again: the one
//! they ask for now, or the one that an earlier stretch of the run left undone.

use yw_domain::radar::BranchName;
use yw_domain::run::RunKey;
use yw_domain::run::sessions::{RunSessions, WhyPutOff};
use yw_run::{BackRequest, GoingBack, Run, Workplace};
use yw_run_local::{NoWayBack, Progress, Trees, going_back, going_on_back, way_back_at};

use super::super::journal::Journal;
use super::super::journal::record::Record;
use super::super::takeover::Refused;
use super::super::wording::released_for_a_run_beside;
use super::open_pull::not_brought_back;
use super::start::may_take_its_base;
use super::told_apart::to_go_back_without_files;
use crate::failure::Failure;

/// A run that waits for its person, with its branch in a tree again.
#[derive(Clone, Copy)]
pub(super) struct InATree<'a> {
    pub trees: &'a Trees,
    pub place: &'a Workplace,
    pub progress: &'a Progress,
    /// The issues that its commits name.
    pub issues: &'a [u64],
}

impl InATree<'_> {
    /// What the run writes down to go back as its person asks now with this `request`.
    ///
    /// # Errors
    /// A [`Failure`] when it cannot go back any more since they were told that it can.
    pub(super) fn asked(&self, request: BackRequest) -> Result<GoingBack, Failure> {
        let to = way_back_at(
            self.trees,
            self.place,
            self.run(),
            self.sessions(),
            &request,
        );
        let to = to.map_err(|error| refused(&error))?;
        going_back(self.trees, self.place, request, to, self.issues).map_err(not_brought_back)
    }

    /// The return that the run was to make when its work ended the last time, where it has to be written down
    /// anew: its branch may hold what that work left. `None` when there is none, or it is as it was.
    ///
    /// # Errors
    /// A [`Failure`] when something stands in its way by now. The person can ask for another one.
    pub(super) fn left_undone(&self) -> Result<Option<GoingBack>, Failure> {
        let run = self.run();
        let Some(going) = run.going_back() else {
            return Ok(None);
        };
        let request = &going.request;
        way_back_at(self.trees, self.place, run, self.sessions(), request)
            .map_err(|error| refused(&error).followed_by(&another(run.key())))?;
        let again = going_on_back(self.trees, self.place, going).map_err(not_brought_back)?;
        Ok(Some(again).filter(|again| again != going))
    }

    fn run(&self) -> &Run {
        &self.progress.run
    }

    fn sessions(&self) -> Option<&RunSessions> {
        self.progress.sessions.as_ref()
    }
}

/// Refuses to bring the base into the branch of a run that is to go back: nothing goes with a return.
pub(super) fn is_to_go_back_first(run: &Run) -> Result<(), Failure> {
    if run.going_back().is_none() {
        return Ok(());
    }
    let key = run.key();
    Err(Failure::refused(
        "run_goes_back_first",
        format!(
            "Run {key} is still to go back as you asked. Have it do that first: yw run resume {key}."
        ),
    ))
}

/// That the run in `record` makes its return only while its pull request goes into the base it had, and not into
/// the branch where that goes `now`.
pub(super) fn goes_back_only_to(record: &Record, now: &BranchName) -> Failure {
    let (key, anew) = (record.progress.run.key(), or_beside(record));
    let before = record.in_a_pull().map(|(target, _)| target.base.as_str());
    let before = before.unwrap_or("the base it had");
    Failure::refused(
        "run_pull_retargeted",
        format!(
            "Run {key} is still to go back as you asked, which it does only while its pull request goes into {before}. That goes into {now} now. Give it {before} back as its base on the forge, then use yw run resume {key}. Or go on there by hand{anew}."
        ),
    )
}

/// How the work goes on without the run in `record`, beside going on by hand in its pull request.
pub(super) fn or_beside(record: &Record) -> String {
    let anew = record.shown_in().map(|pull| {
        let anew = released_for_a_run_beside(record, pull);
        format!(", or {anew}")
    });
    anew.unwrap_or_default()
}

/// The same where the base of its pull request holds the code of a fork, which a new run gets by consent alone.
pub(super) fn or_beside_by_consent(record: &Record) -> String {
    let anew = or_beside(record);
    if anew.is_empty() || record.works_with_fork_code() {
        return anew;
    }
    format!("{anew} --run-fork-code. yw run --help says what you agree to")
}

/// That the work here and what the pull request shows went apart before the run in `record` went back. That
/// pull request is open, and the item waits in review with it.
pub(super) fn apart(record: &Record, journal: &Journal) -> Failure {
    let anew = if may_take_its_base(record, journal).is_ok() {
        or_beside(record)
    } else {
        or_beside_by_consent(record)
    };
    gone_apart(record, &anew)
}

fn gone_apart(record: &Record, anew: &str) -> Failure {
    let key = record.progress.run.key();
    Failure::refused(
        "run_branches_apart",
        format!(
            "Run {key} is still to go back, and since then its pull request got what its branch here does not have. Go on there by hand{anew}."
        ),
    )
}

pub(super) fn refused(error: &NoWayBack) -> Failure {
    Refused::no_way_back(WhyPutOff::Other, error).failure
}

/// How run `key` goes back elsewhere.
fn another(key: &RunKey) -> String {
    let without = to_go_back_without_files(key);
    format!("To have it go back to another turn, or without the files, use {without}.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::run::journal::record::CiOutcome;
    use crate::commands::run::sample::published;

    /// Its item is in review with the open pull request, so a plain new run would not begin.
    #[test]
    fn a_run_that_went_apart_before_it_went_back_names_the_new_run_that_can_begin() {
        let record = published(CiOutcome::Accepted, false);
        for (anew, begins) in [
            (or_beside(&record), "yw run 1 --pull 7 --beside."),
            (
                or_beside_by_consent(&record),
                "yw run 1 --pull 7 --beside --run-fork-code.",
            ),
        ] {
            let failure = gone_apart(&record, &anew);
            assert_eq!(failure.code, "run_branches_apart");
            for way in ["by hand", "yw release 1 ", begins] {
                assert!(failure.message.contains(way), "{way}: {}", failure.message);
            }
        }
    }
}
