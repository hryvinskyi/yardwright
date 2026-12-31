//! Words that ask a run to go back to an earlier turn, which it takes only when nothing stands in the way:
//! until then they are their person's to change, and nothing of the run is touched.

use yw_domain::run::sessions::{RunSessions, WhyPutOff};
use yw_domain::run::words::SaidToRun;
use yw_run::{BackRequest, Run, Workplace};
use yw_run_local::{Trees, way_back, way_back_at};

use super::takeover::{LeftWaiting, Refused, Takeovers};

impl Takeovers<'_> {
    /// Whether the agent of the `run`, which had these `sessions` and is at its work in one of the `trees`,
    /// takes what was `said`. What asks to go back waits without a word while the run is at something that it
    /// does not go back from.
    ///
    /// # Errors
    /// [`LeftWaiting`] when it cannot do what is asked for with it.
    pub(super) fn takes_at_work(
        &self,
        trees: &Trees,
        said: &SaidToRun,
        run: &Run,
        sessions: Option<&RunSessions>,
    ) -> Result<bool, LeftWaiting> {
        let is_taken = self.takes(said, run, sessions)?;
        let Some(request) = request_in(said).filter(|_| is_taken) else {
            return Ok(is_taken);
        };
        match way_back(trees, run, sessions, &request) {
            Ok(_) => Ok(true),
            Err(error) => match error.why() {
                Some(why) => Err(Refused::no_way_back(why, &error).leaves(&said.key)),
                None => Ok(false),
            },
        }
    }

    /// Whether the agent of a `run` whose pull request waits for its person, which had these `sessions` and
    /// has its branch in one of the `trees` at `place`, takes what was `said`.
    ///
    /// # Errors
    /// [`LeftWaiting`] when it cannot do what is asked for with it.
    pub(super) fn takes_at(
        &self,
        (trees, place): (&Trees, &Workplace),
        said: &SaidToRun,
        run: &Run,
        sessions: Option<&RunSessions>,
    ) -> Result<bool, LeftWaiting> {
        let is_taken = self.takes(said, run, sessions)?;
        let Some(request) = request_in(said).filter(|_| is_taken) else {
            return Ok(is_taken);
        };
        let error = match way_back_at(trees, place, run, sessions, &request) {
            Ok(_) => return Ok(true),
            Err(error) => error,
        };
        // Whoever has the run go on waits for an answer, so nothing passes without a word here.
        let why = error.why().unwrap_or(WhyPutOff::Other);
        Err(Refused::no_way_back(why, &error).leaves(&said.key))
    }
}

/// The request to go back that was `said`, if it is one.
pub(super) fn request_in(said: &SaidToRun) -> Option<BackRequest> {
    BackRequest::try_from(said.clone()).ok()
}
