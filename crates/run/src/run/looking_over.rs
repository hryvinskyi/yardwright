//! A review of a run's open pull request that its person asks for. It changes nothing of the run: it
//! uses no fix round, takes nobody's place in the pipeline, and leads back to the person who asked.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use yw_domain::item::SendingKey;
use yw_domain::review::PrRef;
use yw_domain::run::wishes::{ChosenAgents, ReviewWish, WordsWish};
use yw_domain::run::words::SaidToRun;

use super::{Run, Step, StepRefused, Workplace};
use crate::outcome::Review;
use crate::state::{Failure, State, Unfinished};

/// What the person of a run said to a reviewer: words that ask for a review, never any other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "SaidToRun", into = "SaidToRun")]
pub struct ReviewRequest(SaidToRun);

/// The words ask for no review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("these words ask for no review")]
pub struct NoReviewRequest;

/// A published run's branch, checked out here again for a reviewer to look at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookOver {
    /// Where the reviewer finds the work.
    pub place: Workplace,
    /// What the person asked for.
    pub request: ReviewRequest,
}

/// How a review ended that the person of a run asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LookedOver {
    /// The reviewer answered this. It is for the person alone, whatever it decides.
    Judged(Review),
    /// It could not be done.
    Failed(Failure),
    /// A person stopped it.
    Stopped,
}

/// The reviews that the person of a run asked for.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Looks {
    /// The one that is under way.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    now: Option<UnderWay>,
    /// The keys of all of them, the one under way included: the same words ask for no second one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    asked: Vec<SendingKey>,
    /// How the last of them ended, until another begins or the work it judged is another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    ended: Option<LookedOver>,
}

/// A review under way.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct UnderWay {
    request: ReviewRequest,
    /// The pull request that waits for the person again once it ends.
    pull_request: PrRef,
}

impl ReviewRequest {
    /// The words as they were said.
    pub const fn said(&self) -> &SaidToRun {
        &self.0
    }

    /// The agents whose reviewer looks at the work; `None` when nobody was chosen.
    pub fn agents(&self) -> Option<&ChosenAgents> {
        let ReviewWish { agents } = self.0.wish.as_ref().and_then(WordsWish::review)?;
        agents.as_ref()
    }
}

impl TryFrom<SaidToRun> for ReviewRequest {
    type Error = NoReviewRequest;

    fn try_from(said: SaidToRun) -> Result<Self, Self::Error> {
        if asks_for_a_review(&said) {
            Ok(Self(said))
        } else {
            Err(NoReviewRequest)
        }
    }
}

impl From<ReviewRequest> for SaidToRun {
    fn from(request: ReviewRequest) -> Self {
        request.0
    }
}

fn asks_for_a_review(said: &SaidToRun) -> bool {
    said.wish.as_ref().and_then(WordsWish::review).is_some()
}

fn asks_to_go_back(said: &SaidToRun) -> bool {
    said.wish.as_ref().and_then(WordsWish::back).is_some()
}

impl Looks {
    pub(super) fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Forgets how the last review ended: the work is another now.
    pub(super) fn forget_the_end(&mut self) {
        self.ended = None;
    }

    pub(super) fn know(&self, key: &SendingKey) -> bool {
        self.asked.contains(key)
    }

    /// Whether a run in `state` can have these. A reviewer looks at nothing that nobody asked for, and
    /// no other work goes on beside a request.
    pub(super) const fn fit(&self, state: &State) -> bool {
        match state {
            State::LookingOver => self.now.is_some(),
            State::Preparing => true,
            State::Implementing(_)
            | State::Checking
            | State::Reviewing
            | State::Publishing
            | State::Rechecking
            | State::WaitingForAnswer(_)
            | State::WaitingForCi(_)
            | State::WaitingForPerson(_)
            | State::Merged(_)
            | State::Rejected(_)
            | State::Answered
            | State::Failed(_)
            | State::Stopped => self.now.is_none(),
        }
    }
}

impl Step {
    /// Whether it brings the agent words that ask for a review or to go back. The agent at work would take
    /// a request for a review, which goes in by [`Step::LookOver`] alone, for its own, and do what is meant
    /// for an earlier place where the run stands.
    pub(super) fn has_the_agent_hear_a_request(&self) -> bool {
        let said = match self {
            Self::Told(said) => Some(said),
            Self::Explained { said, .. } => said.as_deref(),
            Self::TakenUp(up) => up.said.as_ref(),
            Self::Assigned(_)
            | Self::AssignedIn { .. }
            | Self::Prepared(_)
            | Self::Implemented
            | Self::LeftAsItWas
            | Self::CutOff
            | Self::Asked(_)
            | Self::Answered(_)
            | Self::LookOver(_)
            | Self::GoesBack(_)
            | Self::WentBack { .. }
            | Self::BroughtIn
            | Self::Conflicts(_)
            | Self::Checked(_)
            | Self::NothingToCheck
            | Self::Reviewed(_)
            | Self::Recheck
            | Self::Rebased(_)
            | Self::Published(_)
            | Self::AwaitsCi
            | Self::Unanswered
            | Self::Merged
            | Self::Closed
            | Self::HeldUp(_)
            | Self::Failed(_)
            | Self::Stopped => None,
        };
        said.is_some_and(|said| asks_for_a_review(said) || asks_to_go_back(said))
    }
}

impl Run {
    /// The review under way that the person who runs it asked for: its tree is made ready for the
    /// reviewer, or the reviewer is at it.
    pub fn review_request(&self) -> Option<&ReviewRequest> {
        self.looks.now.as_ref().map(|now| &now.request)
    }

    /// How many reviews that person asked for, the one under way included.
    pub const fn reviews_requested(&self) -> usize {
        self.looks.asked.len()
    }

    /// How the last review ended that they asked for; none while one is under way, and once the work is
    /// another than it was then.
    pub const fn looked_over(&self) -> Option<&LookedOver> {
        self.looks.ended.as_ref()
    }

    /// Whether the run takes what is said to its agent now. While a reviewer looks at the work for the
    /// person, no agent works that could hear it, so it waits. Before the run went back it waits too: only
    /// the words that asked for that go with it. And it waits until work that is judged as it is was judged.
    pub const fn hears_words(&self) -> bool {
        self.looks.now.is_none() && self.going_back().is_none() && self.as_it_is.is_none()
    }

    /// The run once its person asked for a review, which it takes while its pull request waits for them
    /// and it is not to go back.
    pub(super) fn asked_to_look(mut self, look: LookOver) -> Result<Self, StepRefused> {
        let (State::WaitingForPerson(pull_request), None) = (&self.state, self.going_back()) else {
            return Err(StepRefused {
                state: self.state.name(),
                step: Step::LookOver(Box::new(look)).name(),
            });
        };
        self.looks.asked.push(look.request.0.key.clone());
        self.looks.ended = None;
        self.looks.now = Some(UnderWay {
            request: look.request,
            pull_request: pull_request.clone(),
        });
        self.take_up_at(look.place);
        self.agent_head = None;
        self.state = State::Preparing;
        Ok(self.unless_it_ended(None))
    }

    /// The run after `step`, taken while a review is under way that its person asked for.
    pub(super) fn looked_on(mut self, step: Step) -> Result<Self, StepRefused> {
        let state = self.state.clone();
        let ended = match (&state, step) {
            (State::Preparing, Step::Prepared(workplace)) => {
                self.go_on_at(workplace);
                self.state = State::LookingOver;
                None
            }
            (State::Preparing, Step::HeldUp(why)) => {
                self.held_up = Some(why);
                None
            }
            (State::LookingOver, Step::CutOff) => {
                self.cuts += 1;
                (self.cuts > Self::MOST_CUTS).then_some(LookedOver::Failed(Failure::AgentFailed))
            }
            (State::LookingOver, Step::Reviewed(review)) => Some(LookedOver::Judged(review)),
            (_, Step::Failed(failure)) => Some(LookedOver::Failed(failure)),
            (_, Step::Stopped) => Some(LookedOver::Stopped),
            (state, step) => {
                return Err(StepRefused {
                    state: state.name(),
                    step: step.name(),
                });
            }
        };
        Ok(self.unless_it_ended(ended))
    }

    /// The run as it stands, or with its person again when the review `ended` or a limit forbids what is
    /// next of it. Why earlier work on the pull request ended stays told, unless somebody changed the
    /// tree: that has to be looked at before the tree goes.
    fn unless_it_ended(mut self, ended: Option<LookedOver>) -> Self {
        let forbidden = || self.limit_before_work().map(Failure::Limit);
        let Some(ended) = ended.or_else(|| forbidden().map(LookedOver::Failed)) else {
            return self;
        };
        let Some(over) = self.looks.now.take() else {
            return self;
        };
        if let LookedOver::Failed(failure @ Failure::WorkChanged(_)) = &ended
            && !self.tree_changed()
        {
            self.unfinished = Some(Unfinished::Failed(failure.clone()));
        }
        self.looks.ended = Some(ended);
        self.cuts = 0;
        self.held_up = None;
        self.state = State::WaitingForPerson(over.pull_request);
        self
    }
}
