//! A run and the steps it goes through.

mod answers;
mod place;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use yw_domain::commit::CommitSha;
use yw_domain::ids::ItemId;
use yw_domain::item::SendingKey;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_domain::run::RunKey;
use yw_domain::run::questions::Questions;
use yw_domain::run::words::SaidToRun;

use crate::limits::{Limit, Limits, Spent};
use crate::outcome::{Checks, Decision, Review};
use crate::pipeline::PipelineStep;
use crate::prompts::{AskedFor, Given};
use crate::state::{Assignment, Failure, State, Unfinished};

pub use answers::{StepAnswer, Verdict};
use place::{Following, OwnChecks};

/// Where a run's work is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workplace {
    /// The directory of its tree.
    pub tree: PathBuf,
    /// The branch the work is on.
    pub branch: BranchName,
    /// The commit the work starts from.
    pub base: CommitSha,
}

/// Work that comes into a run's branch from beside it, such as what its base got meanwhile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bringing {
    /// The commit that comes in.
    pub commit: CommitSha,
    /// The commit of the base the work goes from once that is in.
    pub base: CommitSha,
    /// The files git could not bring together, which the agent has to settle.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<Conflict>,
    /// What comes in once this is in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub then: Option<Box<Bringing>>,
}

impl Bringing {
    /// What the base got until `commit`.
    pub fn of_base(commit: CommitSha) -> Self {
        Self {
            base: commit.clone(),
            commit,
            conflicts: Vec::new(),
            then: None,
        }
    }

    /// Whether it is the base that comes in, and not what the pull request holds beside the work.
    pub fn is_of_base(&self) -> bool {
        self.commit == self.base
    }

    /// Whether the base comes in, with it or once it is in.
    pub fn leads_to_the_base(&self) -> bool {
        self.is_of_base() || self.then.as_deref().is_some_and(Self::leads_to_the_base)
    }

    /// The first line of the commit that brings it into `branch`.
    pub fn subject(&self, branch: &BranchName) -> String {
        let brought = if self.is_of_base() {
            "the base"
        } else {
            "what the pull request holds"
        };
        format!("Merge {brought} into {branch}")
    }
}

/// A file git could not bring together with what comes into the branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    /// Its path in the repository.
    pub file: String,
    /// What the merge left there, where git put no marks into the file: one side removed or replaced
    /// it. A file nobody has touched since is known by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_as: Option<String>,
}

/// What happened to a run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Its tree and claim are recorded, before its setup commands run.
    Assigned(Workplace),
    /// Its tree and its claim are ready.
    Prepared(Workplace),
    /// The agent finished its work on the files.
    Implemented,
    /// The agent of a step that answers gave its answer.
    Explained {
        /// The answer. One that says nothing is that of an agent which ended before its answer.
        text: String,
        /// What the person who runs it said meanwhile.
        said: Option<SaidToRun>,
    },
    /// The agent did what the person who runs it said and changed nothing its pull request shows:
    /// they only asked.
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
    /// What was to come into the branch is in it.
    BroughtIn,
    /// What was to come into the branch conflicts with the work in these files, and the conflicts
    /// are in them.
    Conflicts(Vec<Conflict>),
    /// The checks ran.
    Checked(Checks),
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
}

impl Step {
    /// What happened, as a refusal names it.
    pub(crate) const fn name(&self) -> &'static str {
        match self {
            Self::Assigned(_) => "assigned",
            Self::Prepared(_) => "prepared",
            Self::Implemented => "implemented",
            Self::Explained { .. } => "explained",
            Self::LeftAsItWas => "left_as_it_was",
            Self::CutOff => "cut_off",
            Self::Asked(_) => "asked",
            Self::Answered(_) => "answered",
            Self::Told(_) => "told",
            Self::TakenUp(_) => "taken_up",
            Self::BroughtIn => "brought_in",
            Self::Conflicts(_) => "conflicts",
            Self::Checked(_) => "checked",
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
pub struct Run {
    key: RunKey,
    item: ItemId,
    limits: Limits,
    spent: Spent,
    fixes: u32,
    workplace: Option<Workplace>,
    checks: Option<Checks>,
    #[serde(default)]
    checked_head: Option<CommitSha>,
    /// What the commands of a step's own said of the work since the required checks did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    own_checks: Option<OwnChecks>,
    review: Option<Review>,
    /// The latest answer of each step whose answer a person reads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    step_answers: Vec<StepAnswer>,
    /// How many times the run asked its person: a question of the agent, or an approval.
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
    /// What comes into its branch, until it is in or the work ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bringing: Option<Bringing>,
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
            checks: None,
            checked_head: None,
            own_checks: None,
            review: None,
            step_answers: Vec::new(),
            asked: 0,
            exchange: None,
            clarifications: Vec::new(),
            told: Vec::new(),
            heard: Vec::new(),
            unshown: 0,
            by_word: false,
            bringing: None,
            agent_in_flight: false,
            agent_head: None,
            cuts: 0,
            published: None,
            unfinished: None,
            held_up: None,
            follows: None,
            state: State::Preparing,
        }
    }

    /// The run after `step`, which took `spent`.
    ///
    /// Its pipeline says what comes next. Work that fails its checks or its review goes back to the
    /// agent while a fix round is left, and ends the run when none is. Whatever sends work back, it
    /// goes to the nearest step of the agent, where the run stands or before it, and every judge
    /// after that step judges it again. Passing to the next step of the agent uses no fix round.
    ///
    /// In a step that answers, the agent changes no file and its answer is its work. A person reads the
    /// answer when they are to approve it or when the run ends with it. What they said while the agent
    /// was at it is worked on before that, as long as a limit does not forbid it. Consent leads to the
    /// next step; any other words go back to the answer with no fix round used, and approval of the new
    /// answer is asked anew. A run whose pipeline has no work is [`State::Answered`] after its last step.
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
    /// Work is also taken up to bring in what its base got meanwhile. Where git brings the two
    /// together, the checks and the review run on what it made. Where it cannot, the agent settles the
    /// conflicts: a person asked for it, so it uses no fix round until the agent leaves some of them.
    /// It hears what the person said along with them, since that may say how, so what it made of them
    /// is checked, reviewed and published as any change of its own, also when they only asked something.
    ///
    /// A command held up by something other than the work leaves the run in its state, with
    /// [`Run::held_up`] saying why, so the same work is done again once a person has it go on.
    ///
    /// # Errors
    /// [`StepRefused`] when a run in this state cannot take the step; the run is as it was.
    pub fn after(&self, step: Step, spent: Spent) -> Result<Self, StepRefused> {
        let mut next = self.clone();
        next.held_up = None;
        next.spent = self.spent().plus(spent);
        next.agent_in_flight = false;
        next.state = match (&self.state, step) {
            (State::Preparing, Step::Assigned(workplace)) if self.workplace.is_none() => {
                next.workplace = Some(workplace);
                State::Preparing
            }
            (State::Preparing, Step::Prepared(workplace)) if self.bringing.is_none() => {
                next.workplace = Some(workplace);
                State::Implementing(if self.published.is_some() {
                    Assignment::Words
                } else {
                    Assignment::Item
                })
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
                } else if is_settled {
                    next.pass_on()
                } else if next.told.is_empty() {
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
                if *state == State::Preparing {
                    State::Implementing(Assignment::Conflicts)
                } else {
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
            (State::Implementing(_), Step::Explained { text, said }) if self.answers_in_words() => {
                next.explained(text, said)
            }
            (state @ State::Implementing(assignment), Step::LeftAsItWas)
                if *assignment != Assignment::Conflicts =>
            {
                let Some(pr) = self.published.clone().filter(|_| self.by_word) else {
                    return Err(StepRefused {
                        state: state.name(),
                        step: Step::LeftAsItWas.name(),
                    });
                };
                next.by_word = false;
                next.record_what_was_heard();
                next.unshown = 0;
                State::WaitingForPerson(pr)
            }
            (State::Implementing(_), Step::Asked(questions)) => {
                next.record_what_was_heard();
                next.asked += 1;
                State::WaitingForAnswer(questions)
            }
            (State::WaitingForAnswer(approval), Step::Answered(words))
                if self.waits_for_approval() =>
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
            (state @ (State::Preparing | State::Implementing(_)), Step::Told(said)) => {
                next.told.push(said);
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
            (State::WaitingForPerson(_), Step::TakenUp(up))
                if up.said.is_some() || up.brings.is_some() || !self.told.is_empty() =>
            {
                next.workplace = Some(up.place);
                next.bringing = up.brings;
                next.agent_head = None;
                next.back_to_the_nearest_agent();
                next.work_on(up.said);
                State::Preparing
            }
            (State::Checking | State::Rechecking, Step::Checked(checks)) => {
                let passed = checks.passed();
                next.keep_what_was_checked(checks);
                if passed {
                    next.pass_on()
                } else {
                    next.back_to_the_agent(Assignment::FailedChecks)
                }
            }
            (State::Reviewing, Step::Reviewed(review)) => {
                let decision = review.decision();
                next.review = Some(review);
                match decision {
                    Decision::Approve => next.pass_on(),
                    Decision::Revise => next.back_to_the_agent(Assignment::Findings),
                }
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
                next.unshown = 0;
                State::WaitingForPerson(pr)
            }
            (State::WaitingForPerson(pr), Step::AwaitsCi) => {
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
            (state, Step::HeldUp(why)) if state.is_working() && !state.is_an_agents() => {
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
                _ => None,
            };
            if let Some(why) = unfinished {
                next.state = State::WaitingForPerson(pr.clone());
                next.bringing = None;
                next.leave_what_was_said(&why);
                if !next.tree_changed() {
                    next.unfinished = Some(why);
                }
            }
        }
        if !next.state.is_working() {
            next.held_up = None;
        }
        if !next.state.is_open() {
            next.leave_the_steps();
        }
        Ok(next)
    }

    /// Counts an agent that ended before its answer: its work begins again where the run stands, or the
    /// run ends when that happened too often in a row.
    fn cut_off(&mut self) -> State {
        self.cuts += 1;
        if self.cuts > Self::MOST_CUTS {
            State::Failed(Failure::AgentFailed)
        } else {
            self.state.clone()
        }
    }

    /// Forgets what the checks and the review said, for the work is another now: on top of `base`,
    /// when that is another one too.
    fn work_changed_from(&mut self, base: Option<CommitSha>) {
        if let (Some(place), Some(base)) = (&mut self.workplace, base) {
            place.base = base;
        }
        self.checks = None;
        self.checked_head = None;
        self.own_checks = None;
        self.review = None;
    }

    /// Makes what a person said the next work. Why the work before it was left to them counts no
    /// longer.
    fn work_on(&mut self, said: Option<SaidToRun>) {
        self.told.extend(said);
        self.by_word = true;
        self.unfinished = None;
    }

    /// Has what the pull request does not show of what a person said worked on again, unless the work
    /// on it was sent back as often as it may be: how it goes on from there is for them to say.
    fn leave_what_was_said(&mut self, why: &Unfinished) {
        let unshown = std::mem::take(&mut self.unshown);
        if *why != Unfinished::Failed(Failure::NoRoundsLeft) {
            let shown = self.heard.len().saturating_sub(unshown);
            let mut again = self.heard.split_off(shown);
            again.append(&mut self.told);
            self.told = again;
        }
    }

    /// Whether the agent's work is done when it leaves the published work as it is: its person said
    /// what to do, and may only have asked.
    pub const fn may_leave_as_it_is(&self) -> bool {
        self.by_word && self.published.is_some()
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

    /// The limit that prevents doing the current stage.
    pub fn limit_before_work(&self) -> Option<Limit> {
        if self.state.is_working() && self.limits.out_of_time(self.spent) {
            Some(Limit::Time)
        } else if self.state.is_an_agents() {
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
        match (&self.state, &self.unfinished) {
            (State::Failed(failure), _)
            | (
                State::WaitingForPerson(_) | State::WaitingForCi(_),
                Some(Unfinished::Failed(failure)),
            ) => Some(failure),
            _ => None,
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

    /// The questions the agent asked last and their answer, until it worked on them.
    pub const fn exchange(&self) -> Option<&Exchange> {
        self.exchange.as_ref()
    }

    /// What its agent is given for the work of its state.
    pub fn given(&self) -> Given<'_> {
        Given {
            instructions: self.step_now().and_then(PipelineStep::instructions),
            in_words: self.answers_in_words(),
            answers: self.step_answers(),
            unreviewed: !self.pipeline().has_review(),
            checks: self.last_checks(),
            expect: self.expected(),
            review: self.review(),
            exchange: self.exchange(),
            said: self.told(),
            bringing: self.bringing(),
            template: None,
            views: &[],
            pictures: None,
        }
    }

    /// What its reviewer judges the work by, beside the item.
    pub fn asked_for(&self) -> AskedFor<'_> {
        AskedFor {
            answers: self.step_answers(),
            clarifications: self.clarifications(),
            said: self.heard(),
        }
    }

    /// What comes into its branch now, with the conflicts its agent has to settle.
    pub const fn bringing(&self) -> Option<&Bringing> {
        self.bringing.as_ref()
    }

    /// What the person who runs it said and the agent has to work on, in order.
    pub fn told(&self) -> &[SaidToRun] {
        &self.told
    }

    /// What they said and the agent worked on, in order, for each independent review.
    pub fn heard(&self) -> &[SaidToRun] {
        &self.heard
    }

    /// Whether the words sent under `key` are the run's already.
    pub fn knows(&self, key: &SendingKey) -> bool {
        self.told
            .iter()
            .chain(&self.heard)
            .any(|said| said.key == *key)
    }

    fn record_what_was_heard(&mut self) {
        self.clarifications.extend(self.exchange.take());
        self.unshown += self.told.len();
        self.heard.append(&mut self.told);
    }

    /// Questions answered during implementation, in order, for each independent review.
    pub fn clarifications(&self) -> &[Exchange] {
        &self.clarifications
    }

    /// Where it stands.
    pub const fn state(&self) -> &State {
        &self.state
    }
}
