//! The return of a run whose pull request waits for its person, once its branch is in a tree again: the one
//! they ask for now, or the one that an earlier stretch of the run left undone.

use yw_domain::run::RunKey;
use yw_domain::run::sessions::{RunSessions, WhyPutOff};
use yw_run::{BackRequest, GoingBack, Run, Workplace};
use yw_run_local::{NoWayBack, Progress, Trees, going_back, going_on_back, way_back_at};

use super::super::takeover::Refused;
use super::open_pull::not_brought_back;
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
        way_back_at(self.trees, self.place, run, self.sessions(), request).map_err(|error| {
            let mut failure = refused(&error);
            failure.message = format!("{} {}", failure.message, another(run.key()));
            failure
        })?;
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

/// That the work here and what the pull request shows went apart before run `key` went back.
pub(super) fn apart(key: &RunKey) -> Failure {
    Failure::refused(
        "run_branches_apart",
        format!(
            "Run {key} is still to go back, and since then its pull request got what its branch here does not have. Go on there by hand, or start a new run."
        ),
    )
}

fn refused(error: &NoWayBack) -> Failure {
    Refused::no_way_back(WhyPutOff::Other, error).failure
}

/// How run `key` goes back elsewhere.
fn another(key: &RunKey) -> String {
    format!(
        "To have it go back to another turn, or without the files, use yw run tell {key} \"<words>\" --back-to <turn>."
    )
}
