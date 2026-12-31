//! Which words of its person a run takes when its pull request, which waits for them, is taken up.

use yw_domain::run::words::SaidToRun;
use yw_run::{Run, Workplace};
use yw_run_local::{Progress, Trees};

use super::super::journal::record::{KeptWork, Record};
use super::super::takeover::{LeftWaiting, Refused, Takeovers};
use super::super::way_back::request_in;
use super::open_pull::{OpenPull, left_here};
use super::resume::Aim;

/// Whether the `run` can work on what was `said` when it is taken up for this `aim`. Nothing goes with a
/// return, so one that is not done yet leaves everything waiting but another one, which takes its place; and
/// words that ask for one wait while the base is brought in.
pub(super) fn can_be_next(said: &SaidToRun, run: &Run, aim: &Aim) -> bool {
    let is_return = request_in(said).is_some();
    match aim {
        Aim::GoOn => is_return || run.going_back().is_none(),
        Aim::BringInBase => !is_return,
        // What is there is judged first, so nothing is added to it.
        Aim::Publish | Aim::Retarget { .. } | Aim::GoOnFrom { .. } => false,
    }
}

/// What decides whether a run that is taken up works on the words of its person.
pub(super) struct Judge<'a> {
    pub takeovers: &'a Takeovers<'a>,
    pub trees: &'a Trees,
    pub progress: &'a Progress,
    /// The issues that its commits name.
    pub issues: &'a [u64],
    /// Whether the work it left here and what its pull request shows went apart.
    pub is_beside: bool,
    /// Whether it does nothing now but go back.
    pub only_goes_back: bool,
    pub aim: &'a Aim,
}

impl Judge<'_> {
    /// Whether the agent of the run, whose branch is in the tree at `place`, takes what was `said`.
    pub(super) fn takes(&self, said: &SaidToRun, place: &Workplace) -> Result<bool, LeftWaiting> {
        let Progress { run, sessions, .. } = self.progress;
        let is_return = request_in(said).is_some();
        if !can_be_next(said, run, self.aim) || (self.only_goes_back && !is_return) {
            return Ok(false);
        }
        if self.is_beside && is_return {
            return Err(Refused::branches_apart().leaves(&said.key));
        }
        let here = (self.trees, place);
        self.takeovers.takes_at(here, said, run, sessions.as_ref())
    }
}

/// Whether the agent of the run in `record` takes what was `said`, before its branch is in a tree.
pub(super) fn judged(
    said: &SaidToRun,
    record: &Record,
    pull: &OpenPull,
    takeovers: &Takeovers<'_>,
) -> Result<bool, LeftWaiting> {
    let Progress { run, sessions, .. } = &record.progress;
    let is_taken = takeovers.takes(said, run, sessions.as_ref())?;
    if request_in(said).is_some()
        && is_beside(left_here(record, &pull.target.branch).as_ref(), pull)
    {
        return Err(Refused::branches_apart().leaves(&said.key));
    }
    Ok(is_taken)
}

/// Whether the work that the run `left` here is not on what the `pull` request shows.
pub(super) fn is_beside(left: Option<&KeptWork>, pull: &OpenPull) -> bool {
    left.is_some_and(|kept| kept.on != pull.head)
}
