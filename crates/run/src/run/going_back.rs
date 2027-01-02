//! How the person of a run has it go back to an earlier turn, and what of the run holds then.

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::run::turns::GoBack;
use yw_domain::run::wishes::WordsWish;
use yw_domain::run::words::SaidToRun;

use super::{Run, StartCommit, Step, StepRefused, TakenUp, Workplace};
use crate::state::{Assignment, State};

/// What the person of a run said for the agent to do once it went back: words that ask for that, never
/// any other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SaidToRun", into = "SaidToRun")]
pub struct BackRequest {
    said: SaidToRun,
    back: GoBack,
}

/// The words do not ask to go back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("these words do not ask to go back")]
pub struct NoBackRequest;

/// A run that is to go back, with all it takes to do that again after a crash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoingBack {
    /// What its person asked for.
    pub request: BackRequest,
    /// The commit its branch stands on until then, which holds everything that was in the tree.
    pub from: CommitSha,
    /// How the files become what they were there; `None` when they stay as they are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub put_back: Option<PutBack>,
}

/// A commit that brings files back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PutBack {
    /// The commit whose files it holds.
    pub to: CommitSha,
    /// Its message.
    pub message: String,
}

impl BackRequest {
    /// The words as they were said.
    pub const fn said(&self) -> &SaidToRun {
        &self.said
    }

    /// Where the run is to go back to.
    pub const fn back(&self) -> GoBack {
        self.back
    }
}

impl TryFrom<SaidToRun> for BackRequest {
    type Error = NoBackRequest;

    fn try_from(said: SaidToRun) -> Result<Self, Self::Error> {
        let back = said.wish.as_ref().and_then(WordsWish::back);
        back.map(|back| Self { said, back }).ok_or(NoBackRequest)
    }
}

impl From<BackRequest> for SaidToRun {
    fn from(request: BackRequest) -> Self {
        request.said
    }
}

impl Run {
    /// The return that its person asked for and that is not done yet. Until then the run hears no words.
    /// One that ends before that with its pull request open keeps it: the words were meant for that place,
    /// and would mean something else at any other.
    pub const fn going_back(&self) -> Option<&GoingBack> {
        self.turns.intent()
    }

    /// Whether it can go back as `going` says from work that is under way: any of its own that nothing
    /// comes into, or another return that is not done yet, which this one takes the place of. A tree that
    /// changed under it is looked at by a person first.
    pub(super) fn can_go_back(&self, going: &GoingBack) -> bool {
        let is_its_own_work = match &self.state {
            State::Preparing => self.going_back().is_some(),
            State::Implementing(assignment) => *assignment != Assignment::Conflicts,
            State::Checking
            | State::Reviewing
            | State::Publishing
            | State::Rechecking
            | State::WaitingForCi(_) => true,
            State::WaitingForAnswer(_)
            | State::WaitingForPerson(_)
            | State::LookingOver
            | State::Merged(_)
            | State::Rejected(_)
            | State::Answered
            | State::Failed(_)
            | State::Stopped => false,
        };
        is_its_own_work && !self.tree_changed() && self.turns.lead(going)
    }

    /// Whether a pull request that waits for its person has something to be taken up for. Nothing goes with
    /// a return, whether it is asked for now or was not done before. One that brings files back would undo
    /// the work of others that the branch got meanwhile.
    pub(super) fn is_worth_taking_up(&self, up: &TakenUp) -> bool {
        let is_alone = up.said.is_none() && up.brings.is_none();
        let can_go =
            |going: &GoingBack| going.put_back.is_none() || !self.gets_work_of_others(&up.place);
        match (&up.goes_back, self.going_back()) {
            (Some(going), _) => is_alone && can_go(going) && self.turns.lead(going),
            (None, Some(going)) => is_alone && can_go(going),
            (None, None) => !is_alone || self.has_work_left() || up.as_it_is.is_some(),
        }
    }

    /// Whether the branch stands at `place` on another base than the run left it on, as it does once the
    /// forge brought the base in, or goes on from a commit of others that the run did not begin from.
    fn gets_work_of_others(&self, place: &Workplace) -> bool {
        let from = place.from.as_ref().map(StartCommit::commit);
        let is_from_others = |before: &Workplace| {
            from.is_some() && from != before.from.as_ref().map(StartCommit::commit)
        };
        let before = self.workplace.as_ref();
        before.is_some_and(|before| before.base != place.base || is_from_others(before))
    }

    /// Goes on at `place`, where the branch of its open pull request is checked out again, and notes the work
    /// of others that the branch got meanwhile: to go back with the files would undo it.
    pub(super) fn take_up_at(&mut self, place: Workplace) {
        if self.gets_work_of_others(&place) {
            self.turns.others_came_in();
            self.turns.files_changed();
        }
        self.go_on_at(place);
    }

    /// Has the run go back as `going` says once its tree allows it.
    pub(super) fn is_to_go_back(&mut self, going: GoingBack) -> State {
        self.turns.intend(going);
        self.agent_head = None;
        self.back_to_the_nearest_agent();
        State::Preparing
    }

    /// Leaves of the run what holds where it went back to, `at` this moment. The words that were said and
    /// the questions that were answered are those of the work in the files, and the answers of its steps are
    /// those of the talk, with what was said of them before that turn ended. What the person said with the
    /// return is the next work: words that nobody worked on, and other wishes, were for the place it left.
    ///
    /// # Errors
    /// [`StepRefused`] when nobody asked for a return.
    pub(super) fn went_back(&mut self, at: OffsetDateTime) -> Result<State, StepRefused> {
        let to = self.going_back().map(|going| going.request.back().to);
        let goes_on = to.and_then(|to| self.session_after(to)).is_some();
        let Some((place, going)) = self.turns.go_back(at) else {
            return Err(StepRefused {
                state: self.state.name(),
                step: Step::WentBack { at }.name(),
            });
        };
        self.turns.let_go_of(self.heard.iter().chain(&self.told));
        let work = self.turns.work();
        self.heard = self.turns.heard_in(&work).into_iter().cloned().collect();
        self.clarifications = self
            .turns
            .clarified_in(&work)
            .into_iter()
            .cloned()
            .collect();
        self.unshown = self.turns.unshown();
        let answers = self.turns.answers_in(&self.turns.talk());
        self.step_answers = answers.read;
        self.unread_answers = answers.unread;
        self.decisions = self.turns.decided().to_vec();
        self.exchange = None;
        self.wish = None;
        self.told = vec![going.request.into()];
        self.by_word = true;
        self.untold = !goes_on;
        self.cuts = 0;
        self.work_changed_from(None);
        self.stand_at(place);
        Ok(State::Preparing)
    }
}
