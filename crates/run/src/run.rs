//! A run and the steps it goes through.

mod answers;
mod as_it_is;
mod begun;
mod beside;
mod given;
mod going_back;
mod looking_over;
mod place;
mod turns;
mod words;
mod workplace;
mod written;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::review::PrRef;
use yw_domain::run::RunKey;
use yw_domain::run::pipeline::{PipelineName, StepOutcome};
use yw_domain::run::questions::Questions;
use yw_domain::run::wishes::WordsWish;
use yw_domain::run::words::SaidToRun;

use crate::limits::{Limit, Limits, Spent};
use crate::outcome::{Checks, Decision, Review};
use crate::state::{Assignment, Failure, State, Unfinished};

pub use answers::{Decided, StepAnswer, UnreadAnswer, Verdict};
pub use as_it_is::AsItIs;
use as_it_is::refused_by;
pub use beside::JudgedBeside;
use beside::KeptReview;
pub use going_back::{BackRequest, GoingBack, NoBackRequest, PutBack};
use looking_over::Looks;
pub use looking_over::{LookOver, LookedOver, NoReviewRequest, ReviewRequest};
use place::{Following, OwnChecks};
use turns::Turns;
pub use turns::{FilesOf, FilesSince, Worked};
pub use words::GoesOnIn;
pub use workplace::{Bringing, Conflict, StartCommit, Workplace};

/// What happened to a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Its tree and claim are recorded, before its setup commands run.
    Assigned(Workplace),
    /// The same of a run that goes on in a pull request which is open already.
    AssignedIn {
        /// Its tree, on the branch of the pull request.
        place: Box<Workplace>,
        /// The pull request, which is the run's from here on.
        pull: PrRef,
    },
    /// Its tree and its claim are ready.
    Prepared(Workplace),
    /// The agent finished its work on the files.
    Implemented,
    /// The agent of a step that answers gave its answer.
    Explained {
        /// The answer. One that says nothing is that of an agent which ended before its answer.
        text: String,
        /// What it came to, as the agent named it. In a step that has outcomes, an answer that came to
        /// none of them is taken as one that says nothing.
        outcome: Option<StepOutcome>,
        /// What the person who runs it said meanwhile.
        said: Option<Box<SaidToRun>>,
    },
    /// The agent ended its work and changed nothing of what was there: the person who runs it only asked,
    /// or there was nothing to add to the work that the run began from.
    LeftAsItWas,
    /// The agent ended before its answer: its provider broke off, or the machine slept.
    CutOff,
    /// The agent asks these before it can go on.
    Asked(Questions),
    /// The person who runs it answered the questions, in these words.
    Answered(String),
    /// The person who runs it said this to the agent, unasked.
    Told(SaidToRun),
    /// The pull request was theirs already, and its branch is checked out here again for what they
    /// want of it.
    TakenUp(Box<TakenUp>),
    /// The pull request was theirs already, and they ask a reviewer to look at it.
    LookOver(Box<LookOver>),
    /// They want the run to go back to an earlier turn, and what that takes is known.
    GoesBack(Box<GoingBack>),
    /// The run went back: its files are what they are to be there.
    WentBack {
        /// When.
        at: OffsetDateTime,
    },
    /// What was to come into the branch is in it.
    BroughtIn,
    /// What was to come into the branch conflicts with the work in these files, and the conflicts
    /// are in them.
    Conflicts(Vec<Conflict>),
    /// The checks ran.
    Checked(Checks),
    /// The commands of the step are for files of which the work changed none, so they did not run.
    NothingToCheck,
    /// The reviewer answered, and left the work as it was.
    Reviewed(Review),
    /// The work has no check and review evidence for its current commit.
    Recheck,
    /// A rebase onto this commit changed the work, so its checks no longer say anything.
    Rebased(CommitSha),
    /// The pull request is open.
    Published(PrRef),
    /// The forge's checks judge the published commit before a person does.
    AwaitsCi,
    /// The wait for the forge's checks ended without an answer the run can act on.
    Unanswered,
    /// The pull request was merged.
    Merged,
    /// The pull request was closed without a merge.
    Closed,
    /// Something other than the work kept a command from judging it; the sentence says which.
    HeldUp(String),
    /// The work cannot go on.
    Failed(Failure),
    /// A person stopped the run.
    Stopped,
}

/// A published run's branch, checked out here again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakenUp {
    /// Where the work goes on.
    pub place: Workplace,
    /// What the person who runs it said, beside what the run had written down and not worked on.
    pub said: Option<SaidToRun>,
    /// What comes into the branch before anything else.
    pub brings: Option<Bringing>,
    /// Where the run goes back to, which nothing else goes with.
    pub goes_back: Option<GoingBack>,
    /// Whether the work on the branch is judged as it is, before an agent has it. An item that is owed still
    /// goes first.
    pub as_it_is: Option<AsItIs>,
}

impl Step {
    /// What happened, as a refusal names it.
    pub(crate) const fn name(&self) -> &'static str {
        match self {
            Self::Assigned(_) => "assigned",
            Self::AssignedIn { .. } => "assigned_in",
            Self::Prepared(_) => "prepared",
            Self::Implemented => "implemented",
            Self::Explained { .. } => "explained",
            Self::LeftAsItWas => "left_as_it_was",
            Self::CutOff => "cut_off",
            Self::Asked(_) => "asked",
            Self::Answered(_) => "answered",
            Self::Told(_) => "told",
            Self::TakenUp(_) => "taken_up",
            Self::LookOver(_) => "look_over",
            Self::GoesBack(_) => "goes_back",
            Self::WentBack { .. } => "went_back",
            Self::BroughtIn => "brought_in",
            Self::Conflicts(_) => "conflicts",
            Self::Checked(_) => "checked",
            Self::NothingToCheck => "nothing_to_check",
            Self::Reviewed(_) => "reviewed",
            Self::Recheck => "recheck",
            Self::Rebased(_) => "rebased",
            Self::Published(_) => "published",
            Self::AwaitsCi => "awaits_ci",
            Self::Unanswered => "unanswered",
            Self::Merged => "merged",
            Self::Closed => "closed",
            Self::HeldUp(_) => "held_up",
            Self::Failed(_) => "failed",
            Self::Stopped => "stopped",
        }
    }
}

/// A step that a run in this state cannot take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a run that is {state} cannot be {step}")]
pub struct StepRefused {
    /// Where the run stands.
    pub state: &'static str,
    /// What was said to have happened.
    pub step: &'static str,
}

/// Questions an agent asked and the answer of the person who runs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exchange {
    /// What it asked.
    pub questions: Questions,
    /// What it was told.
    pub answer: String,
}

/// One attempt to take an item to a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "Self")]
pub struct Run {
    key: RunKey,
    item: ItemId,
    limits: Limits,
    spent: Spent,
    fixes: u32,
    workplace: Option<Workplace>,
    /// The commit its branch stood at when the run began, where that is not the base.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    began_from: Option<CommitSha>,
    checks: Option<Checks>,
    #[serde(default)]
    checked_head: Option<CommitSha>,
    /// What the commands of a step's own said of the work since the required checks did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    own_checks: Option<OwnChecks>,
    /// What the steps said that judge the work beside the one it stands on, and after one refused it what
    /// the agent is told of that.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    beside: Vec<JudgedBeside>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kept_review: Option<KeptReview>,
    review: Option<Review>,
    /// The latest answer of each step whose answer a person reads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    step_answers: Vec<StepAnswer>,
    /// The latest answer of each step that no person was given to read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    unread_answers: Vec<UnreadAnswer>,
    /// What its person decided, in the order of the steps that asked them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    decisions: Vec<Decided>,
    /// How many times each step refused the work, of those that may not do so for ever.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    refusals: BTreeMap<PipelineName, u32>,
    /// How many times the run asked its person: a question of the agent, an approval or a decision.
    #[serde(default)]
    asked: u32,
    /// The questions it asked last and their answer, until it worked on them.
    #[serde(default)]
    exchange: Option<Exchange>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    clarifications: Vec<Exchange>,
    /// What the person who runs it said, until the agent worked on it, and again when that work was
    /// cut short.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    told: Vec<SaidToRun>,
    /// What they said and the agent worked on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    heard: Vec<SaidToRun>,
    /// How many of the last of those the work is for that its pull request does not show yet.
    #[serde(default)]
    unshown: usize,
    /// Whether the agent works because of what they said, and not of what a check or a review found.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    by_word: bool,
    /// What they asked for together with their words, until it is done.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wish: Option<WordsWish>,
    /// Whether the session its agent goes on in was told nothing yet.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    untold: bool,
    /// What comes into its branch, until it is in or the work ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bringing: Option<Bringing>,
    /// The reviews of its open pull request that its person asked for.
    #[serde(default, skip_serializing_if = "Looks::is_empty")]
    looks: Looks,
    /// The turns of its agent, and how its person had it go back to them.
    #[serde(default, skip_serializing_if = "Turns::is_empty")]
    turns: Turns,
    /// An agent started and its answer has not been accounted for.
    #[serde(default)]
    agent_in_flight: bool,
    #[serde(default)]
    agent_head: Option<CommitSha>,
    /// How many times in a row an agent ended before its answer.
    #[serde(default)]
    cuts: u32,
    /// Its pull request, once one is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    published: Option<PrRef>,
    /// Whether that was open before the run and the item is still to be done in it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    owes_its_item: bool,
    /// Whether the work on its branch is judged as it is, until a judge refused it or it is over.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    as_it_is: Option<AsItIs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unfinished: Option<Unfinished>,
    /// What keeps it from the work of its state, until a person has it go on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    held_up: Option<String>,
    /// The pipeline it was told to follow and its place there; none for the usual one, where its state
    /// tells the place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    follows: Option<Following>,
    state: State,
}

impl Run {
    /// How many times in a row an agent that ended before its answer is started again.
    pub const MOST_CUTS: u32 = 3;

    /// A run of `item` that has done nothing yet.
    pub fn new(key: RunKey, item: ItemId, limits: Limits) -> Self {
        Self {
            key,
            item,
            limits,
            spent: Spent::default(),
            fixes: 0,
            workplace: None,
            began_from: None,
            checks: None,
            checked_head: None,
            own_checks: None,
            beside: Vec::new(),
            kept_review: None,
            review: None,
            step_answers: Vec::new(),
            unread_answers: Vec::new(),
            decisions: Vec::new(),
            refusals: BTreeMap::new(),
            asked: 0,
            exchange: None,
            clarifications: Vec::new(),
            told: Vec::new(),
            heard: Vec::new(),
            unshown: 0,
            by_word: false,
            wish: None,
            untold: false,
            bringing: None,
            looks: Looks::default(),
            turns: Turns::default(),
            agent_in_flight: false,
            agent_head: None,
            cuts: 0,
            published: None,
            owes_its_item: false,
            as_it_is: None,
            unfinished: None,
            held_up: None,
            follows: None,
            state: State::Preparing,
        }
    }

    /// The run after `step`, which took `spent`.
    ///
    /// Its pipeline says what comes next. Work that fails its checks or its review goes back to the
    /// agent while a fix round is left, and ends the run when none is, or when the judge has no attempt of
    /// its own left. Whatever sends work back, it
    /// goes to the nearest step of the agent, where the run stands or before it, and every judge
    /// after that step judges it again. Passing to the next step of the agent uses no fix round.
    ///
    /// In a step that answers, the agent changes no file and its answer is its work. A person reads the
    /// answer when they are to approve it or when the run ends with it. What they said while the agent
    /// was at it is worked on before that, as long as a limit does not forbid it. Consent leads to the
    /// next step; any other words go back to the answer with no fix round used, and approval of the new
    /// answer is asked anew. What an answer came to can decide which steps follow it, and so can its person,
    /// whom a step asks for one of several outcomes as it asks for consent. A run that takes no
    /// step of work is [`State::Answered`] after its last step.
    ///
    /// An agent that ends before its answer is started again, [`Run::MOST_CUTS`] times in a row at
    /// most. That uses no fix round, and what the agent took counts.
    ///
    /// A run that still works after the step ends there when its time is up, or when its money is
    /// and its next work is an agent's: checking and publishing cost none, so work already paid for
    /// is still checked, and approved work published. A step that ends the work stands, whatever it
    /// took, so an open pull request is never lost to a limit.
    ///
    /// The forge's checks on an open pull request send work back as the project's own do, out of the
    /// same fix rounds. Once a pull request is open the run never ends without it: work that cannot
    /// go on leaves it to a person, with [`Run::unfinished`] saying why.
    ///
    /// What the person who runs it says goes to the agent with its next work, or is that work when it
    /// would have none: a person asked for it, so it uses no fix round. Once the agent changed the
    /// work, the checks and the review of it as it was no longer count. Where it changed nothing of
    /// what the open pull request shows, they stand, and the pull request is its person's again. Once
    /// the pull request is a person's, the run has no tree any more, or one that changed under it: its
    /// work is taken up in a tree brought back to what the pull request shows and made ready there as
    /// the first one was. What the person said is worked on again then when the work on it was cut
    /// short before the pull request showed it, and not when that work used up its fix rounds.
    ///
    /// A run can also begin in a pull request that is open already, by [`Step::AssignedIn`]. That one shows
    /// the work of others, and the item stays owed ([`Run::owes_its_item`]) until the run published there,
    /// its agent found nothing to add, or no fix round was left: work that is taken up before that begins
    /// with the item again, whatever its person says beside it.
    ///
    /// Work is also taken up to bring in what its base got meanwhile. Where git brings the two
    /// together, the checks and the review run on what it made. Where it cannot, the agent settles the
    /// conflicts: a person asked for it, so it uses no fix round until the agent leaves some of them.
    /// It hears what the person said along with them, since that may say how, so what it made of them
    /// is checked, reviewed and published as any change of its own, also when they only asked something.
    ///
    /// A person can also have the work on the branch judged [as it is](AsItIs), once what comes in is in. No
    /// agent has it before the judges then, but for an item that is owed, and what the person says waits
    /// meanwhile. What a judge refuses goes back to the agent, or ends the work where they asked for this
    /// work alone.
    ///
    /// What they ask for together with their words waits as [`Run::wish`] until the machine did it. A
    /// session that begins then was told nothing, and [`Run::given`] holds what it has to be told until
    /// its agent came to an answer: one that ended before that is told all of it again.
    ///
    /// Once the pull request waits for its person, they can also ask a reviewer to look at it. The tree is
    /// made ready for that as for any work, and whatever comes of the review, the pull request waits for
    /// them again and nothing else of the run is another: [`Run::looked_over`] says how it ended. Until
    /// then the run hears no words ([`Run::hears_words`]).
    ///
    /// What the agent did from an assignment to its finished answer is a turn, which [`Run::after_agent`]
    /// writes down, and the person can have the run go back to any of them, also while it works. The talk
    /// of the run ends there then, and the files become what they were, or stay as they are. Going back is
    /// asked for first and done after that, so that a run that ends in between knows what it was at. Nothing
    /// is removed: the turns after that place stay, and so does the way back to them. The checks, the review
    /// and each approval that came after it are asked for again, while what the run spent, its fix rounds
    /// and its pull request stay.
    ///
    /// A command held up by something other than the work leaves the run in its state, with
    /// [`Run::held_up`] saying why, so the same work is done again once a person has it go on.
    ///
    /// # Errors
    /// [`StepRefused`] when a run in this state cannot take the step, or when the step has the agent hear
    /// a request for a review or to go back; the run is as it was.
    pub fn after(&self, step: Step, spent: Spent) -> Result<Self, StepRefused> {
        if step.has_the_agent_hear_a_request() {
            return Err(StepRefused {
                state: self.state.name(),
                step: step.name(),
            });
        }
        let mut next = self.clone();
        next.held_up = None;
        next.spent = self.spent().plus(spent);
        next.agent_in_flight = false;
        if let Step::LookOver(look) = step {
            return next.asked_to_look(*look);
        }
        if self.review_request().is_some() {
            return next.looked_on(step);
        }
        next.state = match (&self.state, step) {
            (State::Preparing, Step::Assigned(workplace)) if self.workplace.is_none() => {
                next.begin_at(workplace);
                State::Preparing
            }
            (State::Preparing, Step::AssignedIn { place, pull }) if self.workplace.is_none() => {
                next.begin_in(*place, pull);
                State::Preparing
            }
            (State::Preparing, Step::Prepared(workplace))
                if self.bringing.is_none() && self.going_back().is_none() =>
            {
                next.go_on_at(workplace);
                let begins = self.published.is_none() && self.turns.since().is_none();
                if self.owes_its_item || begins {
                    State::Implementing(Assignment::Item)
                } else if self.as_it_is.is_some() {
                    next.by_word = false;
                    next.judge_again()
                } else {
                    State::Implementing(Assignment::Words)
                }
            }
            (State::Implementing(_) | State::Reviewing, Step::CutOff) => next.cut_off(),
            (
                state @ (State::Preparing | State::Implementing(Assignment::Conflicts)),
                Step::BroughtIn,
            ) => {
                let Some(bringing) = next.bringing.take() else {
                    return Err(StepRefused {
                        state: state.name(),
                        step: Step::BroughtIn.name(),
                    });
                };
                next.work_changed_from(Some(bringing.base));
                let is_settled = *state != State::Preparing;
                if is_settled {
                    next.by_word = false;
                    next.record_what_was_heard();
                }
                if let Some(then) = bringing.then {
                    next.bringing = Some(*then);
                    State::Preparing
                } else if self.owes_its_item {
                    State::Implementing(Assignment::Item)
                } else if is_settled && next.stands_on_work() {
                    next.pass_on()
                } else if is_settled || next.told.is_empty() || next.as_it_is.is_some() {
                    next.by_word = false;
                    next.judge_again()
                } else {
                    State::Implementing(Assignment::Words)
                }
            }
            (
                state @ (State::Preparing | State::Implementing(Assignment::Conflicts)),
                Step::Conflicts(files),
            ) => {
                let Some(bringing) = &mut next.bringing else {
                    return Err(StepRefused {
                        state: state.name(),
                        step: "conflicts",
                    });
                };
                bringing.conflicts = files;
                next.turns.files_changed();
                if *state == State::Preparing {
                    State::Implementing(Assignment::Conflicts)
                } else {
                    // The agent left some of them, and goes on with those in the session it told so in.
                    next.agent_was_told();
                    next.back_to_the_agent(Assignment::Conflicts)
                }
            }
            (State::Implementing(assignment), Step::Implemented)
                if *assignment != Assignment::Conflicts && !self.answers_in_words() =>
            {
                next.work_changed_from(None);
                next.by_word = false;
                next.record_what_was_heard();
                next.pass_on()
            }
            (
                State::Implementing(_),
                Step::Explained {
                    text,
                    outcome,
                    said,
                },
            ) if self.answers_in_words() => next.explained(text, outcome, said.map(|said| *said)),
            (State::Implementing(assignment), Step::LeftAsItWas)
                if *assignment != Assignment::Conflicts && self.may_leave_as_it_is() =>
            {
                next.by_word = false;
                next.record_what_was_heard();
                next.end_without_a_change()
            }
            (State::Implementing(_), Step::Asked(questions)) => {
                next.record_what_was_heard();
                next.asked += 1;
                State::WaitingForAnswer(questions)
            }
            (State::WaitingForAnswer(approval), Step::Answered(words))
                if self.asks_about_its_answer() =>
            {
                next.judged(approval, words)
            }
            (State::WaitingForAnswer(questions), Step::Answered(answer)) => {
                next.exchange = Some(Exchange {
                    questions: questions.clone(),
                    answer,
                });
                State::Implementing(if self.bringing.is_some() {
                    Assignment::Conflicts
                } else {
                    Assignment::Answers
                })
            }
            (state @ (State::Preparing | State::Implementing(_)), Step::Told(said))
                if self.going_back().is_none() =>
            {
                next.hear(Some(said));
                state.clone()
            }
            (
                State::Checking
                | State::Rechecking
                | State::Reviewing
                | State::Publishing
                | State::WaitingForCi(_),
                Step::Told(said),
            ) if !self.tree_changed() => {
                next.back_to_the_nearest_agent();
                next.work_on(Some(said));
                State::Implementing(Assignment::Words)
            }
            (State::WaitingForPerson(_), Step::TakenUp(up)) if self.is_worth_taking_up(&up) => {
                next.take_up_at(up.place);
                next.bringing = up.brings;
                next.as_it_is = up.as_it_is;
                next.agent_head = None;
                next.back_to_the_work_left();
                next.work_on(up.said);
                if let Some(going) = up.goes_back {
                    next.turns.intend(going);
                }
                State::Preparing
            }
            (_, Step::GoesBack(going)) if self.can_go_back(&going) => next.is_to_go_back(*going),
            (State::Preparing, Step::WentBack { at }) => next.went_back(at)?,
            (State::Checking | State::Rechecking, Step::Checked(checks)) => {
                next.keep_what_was_checked(checks.clone());
                next.all_judged(checks.passed(), Assignment::FailedChecks, || {
                    refused_by(&checks)
                })
            }
            (State::Checking, Step::NothingToCheck) if self.may_have_nothing_to_check() => {
                next.all_judged(true, Assignment::FailedChecks, String::new)
            }
            (State::Reviewing, Step::Reviewed(review)) => {
                let approves = review.decision() == Decision::Approve;
                next.review = Some(review);
                next.all_judged(approves, Assignment::Findings, || {
                    "the review sent the work back as it is".to_owned()
                })
            }
            (State::Publishing, Step::Rebased(base)) => {
                next.work_changed_from(Some(base));
                next.judge_again()
            }
            (State::Checking | State::Reviewing | State::Publishing, Step::Recheck)
                if self.stands_on_proven_work() =>
            {
                next.work_changed_from(None);
                next.judge_again()
            }
            (State::Publishing, Step::Published(pr)) => {
                next.published = Some(pr.clone());
                next.owes_its_item = false;
                next.unshown = 0;
                next.turns.are_shown();
                State::WaitingForPerson(pr)
            }
            (State::WaitingForPerson(pr), Step::AwaitsCi) if self.going_back().is_none() => {
                if !self.tree_changed() {
                    next.unfinished = None;
                }
                State::WaitingForCi(pr.clone())
            }
            (State::WaitingForCi(pr), Step::Checked(checks)) => {
                if checks.passed() {
                    State::WaitingForPerson(pr.clone())
                } else {
                    next.keep_what_was_checked(checks);
                    next.back_to_the_agent(Assignment::RefusedOnForge)
                }
            }
            (State::WaitingForCi(pr), Step::Unanswered) => State::WaitingForPerson(pr.clone()),
            (State::WaitingForCi(pr) | State::WaitingForPerson(pr), Step::Merged) => {
                State::Merged(pr.clone())
            }
            (State::WaitingForCi(pr) | State::WaitingForPerson(pr), Step::Closed) => {
                State::Rejected(pr.clone())
            }
            (state, Step::HeldUp(why))
                if state.is_working()
                    && (!state.is_an_agents()
                        || self.awaits_agents().is_some()
                        || !self.steps_beside().is_empty()) =>
            {
                next.held_up = Some(why);
                state.clone()
            }
            (state, Step::Failed(failure)) if state.is_open() => State::Failed(failure),
            (state, Step::Stopped) if state.is_open() => State::Stopped,
            (state, step) => {
                return Err(StepRefused {
                    state: state.name(),
                    step: step.name(),
                });
            }
        };
        if next.state != self.state {
            next.cuts = 0;
        }
        if let Some(limit) = next.limit_before_work() {
            next.state = State::Failed(Failure::Limit(limit));
        }
        if let Some(pr) = &next.published {
            let unfinished = match &next.state {
                State::Failed(failure) => Some(Unfinished::Failed(failure.clone())),
                State::Stopped => Some(Unfinished::Stopped),
                State::Preparing
                | State::Implementing(_)
                | State::Checking
                | State::Reviewing
                | State::Publishing
                | State::Rechecking
                | State::LookingOver
                | State::WaitingForAnswer(_)
                | State::WaitingForCi(_)
                | State::WaitingForPerson(_)
                | State::Merged(_)
                | State::Rejected(_)
                | State::Answered => None,
            };
            if let Some(why) = unfinished {
                next.state = State::WaitingForPerson(pr.clone());
                next.bringing = None;
                if self.state.is_an_agents() {
                    next.turns.files_changed();
                }
                next.leave_what_was_said(&why);
                if !next.tree_changed() {
                    next.unfinished = Some(why);
                }
            }
        }
        next.is_judged();
        if !next.state.is_working() {
            next.held_up = None;
        }
        if !next.state.is_open() {
            next.leave_the_steps();
            if !matches!(next.state, State::WaitingForPerson(_)) {
                next.turns.forget_the_intent();
            }
        }
        Ok(next)
    }

    /// Counts an agent that ended before its answer: its work begins again where the run stands, or the
    /// run ends when that happened too often in a row.
    fn cut_off(&mut self) -> State {
        self.turns.files_changed();
        self.cuts += 1;
        if self.cuts > Self::MOST_CUTS {
            State::Failed(Failure::AgentFailed)
        } else {
            self.state.clone()
        }
    }

    /// Forgets what the checks and the review said, for the work is another now: on top of `base`,
    /// when that is another one too, as it is once work of others came in.
    fn work_changed_from(&mut self, base: Option<CommitSha>) {
        if let Some(base) = base {
            if let Some(place) = &mut self.workplace {
                place.base = base;
            }
            self.turns.others_came_in();
            self.turns.files_changed();
        }
        self.checks = None;
        self.checked_head = None;
        self.own_checks = None;
        self.review = None;
        self.forget_what_was_beside();
        self.looks.forget_the_end();
    }

    /// Whether the work of its state can be done now: it still works, and nothing holds it up.
    pub const fn goes_on(&self) -> bool {
        self.state.is_working() && self.held_up.is_none()
    }

    /// What keeps the run from the work of its state; none while it goes on.
    pub fn held_up(&self) -> Option<&str> {
        self.held_up.as_deref()
    }

    /// Lets the run do the work of its state again, because a person says that what held it up is
    /// settled.
    pub fn go_on(&mut self) {
        self.held_up = None;
    }

    /// Whether an agent is to begin the work of its state: a review that was kept needs none.
    pub fn begins_an_agent(&self) -> bool {
        let is_reviewed = self.state == State::Reviewing
            && self
                .checked_head
                .as_ref()
                .is_some_and(|head| self.kept_review(head).is_some());
        self.state.is_an_agents() && !is_reviewed
    }

    /// The limit that prevents doing the current stage.
    pub fn limit_before_work(&self) -> Option<Limit> {
        if self.state.is_working() && self.limits.out_of_time(self.spent) {
            Some(Limit::Time)
        } else if self.begins_an_agent() {
            self.limit_before_agent()
        } else {
            None
        }
    }

    /// The limit that prevents starting an agent, including after a human answer.
    pub fn limit_before_agent(&self) -> Option<Limit> {
        let spent = self.spent();
        if self.limits.out_of_time(spent) {
            Some(Limit::Time)
        } else if self.limits.out_of_budget(spent) {
            Some(Limit::Budget)
        } else {
            self.limits.token_limit(spent)
        }
    }

    /// Marks an agent in flight. Save the run before starting the process.
    pub fn mark_agent_in_flight(&mut self) {
        // An earlier in-flight turn was interrupted before its usage was saved.
        self.spent = self.spent();
        self.agent_in_flight = true;
    }

    /// Clears the marker in memory when the command outcome is available. Save this change with
    /// the outcome so an interrupted journal cannot lose track of unrecorded usage.
    pub fn mark_agent_returned(&mut self) {
        self.agent_in_flight = false;
        self.agent_head = None;
    }

    /// The original branch head when an agent was last started.
    pub const fn agent_head(&self) -> Option<&CommitSha> {
        self.agent_head.as_ref()
    }

    /// Saves the branch head before an agent can make changes.
    pub fn record_agent_head(&mut self, head: CommitSha) {
        self.agent_head = Some(head);
    }

    /// The run's key.
    pub const fn key(&self) -> &RunKey {
        &self.key
    }

    /// The item it is an attempt at.
    pub const fn item(&self) -> ItemId {
        self.item
    }

    /// What it may take.
    pub const fn limits(&self) -> Limits {
        self.limits
    }

    /// What it took, with an agent at work now counted as one whose usage is not known.
    pub fn spent(&self) -> Spent {
        if self.agent_in_flight {
            self.spent
                .plus(Spent::agent(time::Duration::ZERO, None, None))
        } else {
            self.spent
        }
    }

    /// What it took without the agent at work now, whose usage nobody knows before it ends.
    pub const fn accounted(&self) -> Spent {
        self.spent
    }

    /// Accounts for a completed stage before a checkpointed external effect, without changing
    /// the work state.
    pub fn record_stage_spent(&mut self, spent: Spent) {
        self.spent = self.spent.plus(spent);
    }

    /// Whether the last agent of the current work ended before its answer.
    pub const fn was_cut_off(&self) -> bool {
        self.cuts > 0
    }

    /// How many agents in a row ended before their answer, since the run came to stand where it does.
    pub const fn cuts(&self) -> u32 {
        self.cuts
    }

    /// How many fix rounds it used.
    pub const fn fixes(&self) -> u32 {
        self.fixes
    }

    /// Where its work is; none until it is prepared.
    pub const fn workplace(&self) -> Option<&Workplace> {
        self.workplace.as_ref()
    }

    /// What the required checks said of the work as it is; none while the work is newer than they are.
    /// While the agent fixes the work, what they said of the work it fixes. The commands of a step's own
    /// never change it.
    pub const fn checks(&self) -> Option<&Checks> {
        self.checks.as_ref()
    }

    /// The commit that passed the current checks, if those checks were scoped to a commit.
    pub const fn checked_head(&self) -> Option<&CommitSha> {
        self.checked_head.as_ref()
    }

    /// What the reviewer said of the work as checked.
    pub const fn review(&self) -> Option<&Review> {
        self.review.as_ref()
    }

    /// Its pull request, once one is open. A later round updates it.
    pub const fn published(&self) -> Option<&PrRef> {
        self.published.as_ref()
    }

    /// Why work on its open pull request ended before the forge's checks accepted it; none while it
    /// goes on or when they did, except that a tree which changed under the run stays told.
    pub const fn unfinished(&self) -> Option<&Unfinished> {
        self.unfinished.as_ref()
    }

    /// Why its work could not go on, whether or not a pull request is open; none once that is
    /// merged or closed.
    pub const fn failure(&self) -> Option<&Failure> {
        match &self.state {
            State::Failed(failure) => Some(failure),
            State::WaitingForPerson(_) | State::WaitingForCi(_) => match &self.unfinished {
                Some(Unfinished::Failed(failure)) => Some(failure),
                Some(Unfinished::Stopped) | None => None,
            },
            State::Preparing
            | State::Implementing(_)
            | State::Checking
            | State::Reviewing
            | State::Publishing
            | State::Rechecking
            | State::LookingOver
            | State::WaitingForAnswer(_)
            | State::Merged(_)
            | State::Rejected(_)
            | State::Answered
            | State::Stopped => None,
        }
    }

    /// Whether its tree changed under it: a person has to look at that tree before it goes,
    /// whatever becomes of the pull request.
    pub const fn tree_changed(&self) -> bool {
        matches!(&self.state, State::Failed(Failure::WorkChanged(_)))
            || matches!(
                &self.unfinished,
                Some(Unfinished::Failed(Failure::WorkChanged(_)))
            )
    }

    /// How many times it asked the person who runs it: a question of its agent, or an approval of its
    /// answer. It tells one of them from another.
    pub const fn asked(&self) -> u32 {
        self.asked
    }

    /// What comes into its branch now, with the conflicts its agent has to settle.
    pub const fn bringing(&self) -> Option<&Bringing> {
        self.bringing.as_ref()
    }

    /// Where it stands.
    pub const fn state(&self) -> &State {
        &self.state
    }
}
