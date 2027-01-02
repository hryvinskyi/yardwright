//! Where a run stands in its pipeline, and where its work goes from there.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use yw_domain::commit::CommitSha;
use yw_domain::run::pipeline::{PipelineName, PipelinePlace};
use yw_domain::run::questions::Questions;

use super::Run;
use crate::outcome::Checks;
use crate::pipeline::{CameTo, Does, Expect, Judges, Pipeline, PipelineStep, Way};
use crate::state::{Assignment, Failure, State};

/// The pipeline that a run was told to follow, as it was described when the run began, and the place
/// of the run in it: how many of its steps are behind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "FollowingFields", into = "FollowingFields")]
pub(super) struct Following {
    pipeline: Pipeline,
    place: usize,
}

/// What the commands of a step's own said of the work, and how that step has them end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct OwnChecks {
    checks: Checks,
    expect: Expect,
}

/// A place that a pipeline does not have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the place of a run is a step of its pipeline or the end of it")]
struct PlaceError;

/// A followed pipeline as it is stored.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct FollowingFields {
    pipeline: Pipeline,
    place: usize,
}

impl From<Following> for FollowingFields {
    fn from(following: Following) -> Self {
        Self {
            pipeline: following.pipeline,
            place: following.place,
        }
    }
}

impl TryFrom<FollowingFields> for Following {
    type Error = PlaceError;

    fn try_from(fields: FollowingFields) -> Result<Self, Self::Error> {
        if fields.place > fields.pipeline.steps().len() {
            return Err(PlaceError);
        }
        Ok(Self {
            pipeline: fields.pipeline,
            place: fields.place,
        })
    }
}

/// The place of a run whose pipeline has one step of each kind: its state tells it. A review that its
/// person asks for is no step of any pipeline.
fn place_in_state(pipeline: &Pipeline, state: &State) -> usize {
    let is_here: fn(&Does) -> bool = match state {
        State::Preparing | State::Implementing(_) | State::WaitingForAnswer(_) => {
            |does| matches!(does, Does::Work { .. })
        }
        State::Checking | State::Rechecking => |does| matches!(does, Does::Checks(_)),
        State::Reviewing => |does| matches!(does, Does::Review),
        State::Publishing
        | State::WaitingForCi(_)
        | State::WaitingForPerson(_)
        | State::LookingOver
        | State::Merged(_)
        | State::Rejected(_)
        | State::Answered
        | State::Failed(_)
        | State::Stopped => |_| false,
    };
    let steps = pipeline.steps();
    steps
        .iter()
        .position(|step| is_here(&step.does))
        .unwrap_or(steps.len())
}

impl Run {
    /// The run with `pipeline` as the order of its work. Only a run that has done nothing is told one.
    #[must_use]
    pub fn following(self, pipeline: Pipeline) -> Self {
        // The usual pipeline is not written down, so that a yw which knows no other reads the journal.
        let follows = (!pipeline.is_feature()).then_some(Following { pipeline, place: 0 });
        Self { follows, ..self }
    }

    /// The order of its work.
    pub fn pipeline(&self) -> &Pipeline {
        self.follows
            .as_ref()
            .map_or_else(|| Pipeline::feature(), |follows| &follows.pipeline)
    }

    /// What its steps that answer came to so far, and what its person decided.
    pub(super) fn came_to(&self) -> CameTo<'_> {
        let read = self.step_answers.iter();
        let read = read.map(|answer| (&answer.step, answer.outcome.as_ref()));
        let unread = self.unread_answers.iter();
        let unread = unread.map(|answer| (&answer.step, answer.outcome.as_ref()));
        let decided = self.decisions.iter();
        let decided = decided.map(|decided| (&decided.step, Some(&decided.outcome)));
        read.chain(unread)
            .chain(decided)
            .filter_map(|(step, outcome)| Some((step, outcome?)))
            .collect()
    }

    /// The way it takes through its pipeline, by what its steps came to so far.
    pub(super) fn way(&self) -> Way<'_> {
        self.pipeline().way(&self.came_to())
    }

    /// The way as far as it is settled: what the step it stands on, or one after that, came to before it went
    /// back to where it is can be another thing this time.
    fn way_from_here(&self) -> Way<'_> {
        let mut came_to = self.came_to();
        for step in self.pipeline().steps().iter().skip(self.place()) {
            came_to.remove(&step.name);
        }
        self.pipeline().way(&came_to)
    }

    /// Whether it changes the files, or may yet: that can depend on what a step of it comes to. A run that
    /// does not ends with an answer, and has nothing to publish. One whose pull request is open has a branch
    /// with work, whatever it comes to this time.
    pub fn may_work(&self) -> bool {
        self.published.is_some() || self.way_from_here().may_work()
    }

    /// Whether no step on its way does work, so that it ends with an answer also where a pull request is open.
    /// What was cut short came to none, whatever an answer before it said.
    pub fn comes_to_an_answer(&self) -> bool {
        self.unfinished().is_none() && !self.way().may_work()
    }

    /// Whether another agent judges its work before it is published, or may yet.
    pub fn may_be_reviewed(&self) -> bool {
        self.way_from_here().may_be_reviewed()
    }

    /// The step it stands on; none once the last is behind it, and when it is over.
    pub fn step_now(&self) -> Option<&PipelineStep> {
        self.pipeline().steps().get(self.place())
    }

    /// The step it stands on, as others are told of it; none in the usual pipeline, whose steps its
    /// state names already.
    pub fn place_in_pipeline(&self) -> Option<PipelinePlace> {
        let follows = self.follows.as_ref()?;
        let steps = follows.pipeline.steps();
        let step = steps.get(follows.place)?;
        PipelinePlace::new(
            follows.pipeline.name().clone(),
            step.name.clone(),
            u32::try_from(follows.place + 1).ok()?,
            u32::try_from(steps.len()).ok()?,
        )
        .ok()
    }

    /// How many steps of its pipeline are behind it: all of them while its tree is made ready for a review
    /// that its person asked for, which its state does not tell.
    pub(super) fn place(&self) -> usize {
        if self.review_request().is_some() {
            return self.pipeline().steps().len();
        }
        self.follows.as_ref().map_or_else(
            || place_in_state(Pipeline::feature(), &self.state),
            |follows| follows.place,
        )
    }

    /// Moves it to `place`. In the usual pipeline the state it comes to says the same. What its person
    /// decided at that step or after it was about an answer that is given anew, so they are asked again.
    pub(super) fn stand_at(&mut self, place: usize) {
        let behind = self.pipeline().steps().iter().take(place);
        let behind: BTreeSet<PipelineName> = behind.map(|step| step.name.clone()).collect();
        self.decisions
            .retain(|decided| behind.contains(&decided.step));
        if let Some(follows) = &mut self.follows {
            follows.place = place;
        }
    }

    /// Leaves the step it stands on behind, and says what the next one makes of the run. The first work
    /// is told of the whole item, also after answers: they needed less of what it says.
    pub(super) fn pass_on(&mut self) -> State {
        let way = self.way();
        // Behind all steps it stands only to have work proven that is there already.
        let proves_work = self.step_now().is_none();
        let place = way.after(self.place());
        let is_first_work = !way.has_work_before(place);
        let (may_work, answered) = (way.may_work(), way.agent_for(place));
        self.forget_what_was_beside();
        self.stand_at(place);
        let pipeline = self.pipeline();
        let Some(step) = pipeline.steps().get(place) else {
            return if may_work || proves_work {
                State::Publishing
            } else {
                self.end_with_an_answer()
            };
        };
        match &step.does {
            Does::Work { .. } if is_first_work => State::Implementing(Assignment::Item),
            Does::Work { .. } | Does::Answer { .. } => State::Implementing(Assignment::NextStep),
            Does::Approval => {
                let answer = pipeline.steps().get(answered);
                let approval = Questions::approval(&answer.unwrap_or(step).name);
                self.asked += 1;
                State::WaitingForAnswer(approval)
            }
            Does::Decision { question, outcomes } => {
                let answer = pipeline.steps().get(answered);
                let decision =
                    Questions::decision(&answer.unwrap_or(step).name, question, outcomes);
                self.asked += 1;
                State::WaitingForAnswer(decision)
            }
            Does::Checks(_) => State::Checking,
            Does::Review => State::Reviewing,
        }
    }

    /// Moves it back to the nearest step of its agent, and everything after that step follows again.
    pub(super) fn back_to_the_nearest_agent(&mut self) {
        let place = self.way().agent_for(self.place());
        self.stand_at(place);
    }

    /// The state of work that goes back with `assignment`: one fix round used, or the run's end
    /// when none is left.
    pub(super) fn back_to_the_agent(&mut self, assignment: Assignment) -> State {
        if self.fixes == self.limits.fix_rounds() {
            return State::Failed(Failure::NoRoundsLeft);
        }
        self.back_to_the_nearest_agent();
        self.by_word = false;
        self.fixes += 1;
        State::Implementing(assignment)
    }

    /// The state of work that the judges of the steps `by` refused: as of any work that goes back with
    /// `assignment`, unless one of them refused it as many times as it may.
    pub(super) fn refused_by_steps(
        &mut self,
        by: &[PipelineName],
        assignment: Assignment,
    ) -> State {
        for refuser in by {
            let mut steps = self.pipeline().steps().iter();
            let attempts = steps
                .find(|step| step.name == *refuser)
                .and_then(|step| step.attempts);
            if let Some(attempts) = attempts {
                let refusals = self.refusals.entry(refuser.clone()).or_default();
                *refusals += 1;
                if *refusals >= attempts {
                    return State::Failed(Failure::NoAttemptsLeft(refuser.clone()));
                }
            }
        }
        self.back_to_the_agent(assignment)
    }

    /// Whether the step it stands on judges nothing where no file that it is for is changed.
    pub(super) fn may_have_nothing_to_check(&self) -> bool {
        self.step_now()
            .is_some_and(|step| !step.when_changed().is_empty())
    }

    /// Has the finished work proven once more, by every judge of the last of it.
    pub(super) fn judge_again(&mut self) -> State {
        let place = self.way().judged_from();
        self.stand_at(place);
        State::Rechecking
    }

    /// Leaves every step behind, as a run does whose work is over or with its person.
    pub(super) fn leave_the_steps(&mut self) {
        self.stand_at(self.pipeline().steps().len());
    }

    /// Keeps what the judges of its step said. Only the required checks prove the work: what they say
    /// takes the place of what the commands of a step said before.
    pub(super) fn keep_what_was_checked(&mut self, checks: Checks) {
        if let Some(step) = self.step_now().map(|step| step.name.clone()) {
            // They may have waited there for a step beside them; from now on they are told as its own.
            self.beside.retain(|judged| judged.step != step);
        }
        let judge = self.step_now().map(|step| &step.does);
        if let Some(&Does::Checks(Judges::Own { expect, .. })) = judge {
            self.own_checks = Some(OwnChecks { checks, expect });
        } else {
            self.checks = Some(checks);
            self.own_checks = None;
        }
    }

    /// Whether the step it stands on does work, which the steps after it judge.
    pub(super) fn stands_on_work(&self) -> bool {
        self.step_now().is_some_and(PipelineStep::does_work)
    }

    /// Whether the checks it stands on now are the required ones that judge its last work, and not
    /// checks between two steps of work or after those.
    pub fn judges_last_work(&self) -> bool {
        matches!(self.state, State::Checking | State::Rechecking)
            && self.place() == self.way().judged_from()
    }

    /// Whether the required checks passed in the step right behind it.
    fn has_just_passed_the_required_checks(&self) -> bool {
        let behind = self.way().before(self.place());
        let judge = behind.and_then(|place| self.pipeline().steps().get(place));
        judge.is_some_and(|step| step.does == Does::Checks(Judges::Required))
            && self.checks.as_ref().is_some_and(Checks::passed)
    }

    /// Records the commit proven by the required checks that just passed, whichever step comes next.
    /// What the commands of a step's own say proves no commit.
    pub fn record_checked_head(&mut self, head: CommitSha) {
        if self.has_just_passed_the_required_checks() {
            self.checked_head = Some(head);
        }
    }

    /// Whether what it does next is about the commit that the required checks proved: the judges that
    /// come after them, and publishing. When the work is at another commit then, every judge of the
    /// last work begins again. Work before the last has no such proof, and its judges take it as it is.
    pub fn stands_on_proven_work(&self) -> bool {
        match self.state {
            State::Reviewing | State::Publishing => true,
            State::Checking => self.place() > self.way().judged_from(),
            State::Preparing
            | State::Implementing(_)
            | State::Rechecking
            | State::WaitingForAnswer(_)
            | State::WaitingForCi(_)
            | State::WaitingForPerson(_)
            | State::LookingOver
            | State::Merged(_)
            | State::Rejected(_)
            | State::Answered
            | State::Failed(_)
            | State::Stopped => false,
        }
    }

    /// What was checked last: the required checks, or the commands of a step of its own after them.
    /// The agent is given this, and [`Run::checks`] is the proof.
    pub const fn last_checks(&self) -> Option<&Checks> {
        match &self.own_checks {
            Some(own) => Some(&own.checks),
            None => self.checks.as_ref(),
        }
    }

    /// How the commands had to end that [`Run::last_checks`] tells of: the required checks always have
    /// to pass.
    pub(super) const fn expected(&self) -> Expect {
        match &self.own_checks {
            Some(own) => own.expect,
            None => Expect::Pass,
        }
    }
}
