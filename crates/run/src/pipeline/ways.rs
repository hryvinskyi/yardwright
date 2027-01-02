//! The ways through a pipeline: which of its steps a run takes, by what its steps came to.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};

use yw_domain::run::pipeline::{PipelineName, StepOutcome};

use super::{Does, Judges, Pipeline, PipelineError, PipelineStep};

mod foreseen;

pub use foreseen::{Because, EndsWith, Foreseen, Passage, Supposed, SupposedError, WayThrough};

/// When a step is taken: each of the steps it names came to one of the outcomes beside it. A step that
/// names none is always taken.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Condition(BTreeMap<PipelineName, BTreeSet<StepOutcome>>);

/// What the steps of a run came to, each by its name.
pub(crate) type CameTo<'a> = BTreeMap<&'a PipelineName, &'a StepOutcome>;

/// Whether a run takes a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Taken {
    Yes,
    No,
    /// A step before it has to come to something first.
    NotKnown,
}

/// The steps of a pipeline that a run takes, as far as it is known.
#[derive(Debug)]
pub(crate) struct Way<'a> {
    steps: &'a [PipelineStep],
    taken: Vec<Taken>,
}

impl Condition {
    /// The condition that each step named here came to one of the outcomes beside it.
    pub const fn new(outcomes: BTreeMap<PipelineName, BTreeSet<StepOutcome>>) -> Self {
        Self(outcomes)
    }

    /// The steps it names, each with the outcomes that it may have come to.
    pub const fn all(&self) -> &BTreeMap<PipelineName, BTreeSet<StepOutcome>> {
        &self.0
    }

    /// Whether the step is always taken.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Pipeline {
    /// The most ways through a pipeline that are looked at, one for each choice among the outcomes of its
    /// steps.
    pub const MOST_WAYS: usize = 64;

    /// The way of a run whose steps came to `outcomes`. A step that was not taken came to nothing, whatever
    /// `outcomes` say of it.
    pub(crate) fn way(&self, outcomes: &CameTo<'_>) -> Way<'_> {
        let mut taken: Vec<Taken> = Vec::with_capacity(self.steps.len());
        for step in &self.steps {
            let mut is_taken = Taken::Yes;
            for (named, allowed) in step.when.all() {
                let before = self.steps.iter().zip(&taken);
                let one = by_one(before, outcomes, named, allowed);
                is_taken = match (is_taken, one) {
                    (Taken::No, _) | (_, Taken::No) => Taken::No,
                    (Taken::NotKnown, _) | (_, Taken::NotKnown) => Taken::NotKnown,
                    (Taken::Yes, Taken::Yes) => Taken::Yes,
                };
            }
            taken.push(is_taken);
        }
        Way {
            steps: &self.steps,
            taken,
        }
    }

    /// Refuses conditions that nobody can tell or that no run meets, and a way on which some of the work
    /// would go on unjudged or past an approval.
    pub(super) fn check_ways(&self) -> Result<(), PipelineError> {
        for (place, step) in self.steps.iter().enumerate() {
            self.check_condition(place, step)?;
        }
        let every = self.every_outcome()?;
        let mut is_reached = vec![false; self.steps.len()];
        let mut working: Vec<WorkingWay<'_>> = Vec::new();
        for outcomes in &every {
            let way = self.way(outcomes);
            way.check_order()
                .map_err(|refused| refused.where_it_came_to(told(outcomes)))?;
            for place in way.places() {
                if let Some(is_reached) = is_reached.get_mut(place) {
                    *is_reached = true;
                }
            }
            if way.may_work() {
                working.push(WorkingWay {
                    approvals: way.approvals(),
                    decided: way.decided(outcomes),
                    outcomes,
                });
            }
        }
        for one in &working {
            let passed_by = working.iter().find_map(|other| {
                let approval = one.approval_passed_on(other)?;
                Some((approval, other))
            });
            if let Some((approval, other)) = passed_by {
                return Err(PipelineError::PastApproval {
                    step: approval.clone(),
                    outcomes: told(other.outcomes),
                });
            }
        }
        let mut reached = self.steps.iter().zip(is_reached);
        match reached.find(|(_, is_reached)| !is_reached) {
            Some((step, _)) => Err(PipelineError::NeverTaken(step.name.clone())),
            None => Ok(()),
        }
    }

    /// Refuses a condition on what no step before `place` comes to.
    fn check_condition(&self, place: usize, step: &PipelineStep) -> Result<(), PipelineError> {
        for (named, allowed) in step.when.all() {
            let mut before = self.steps.iter().take(place);
            let Some(before) = before.find(|before| before.name == *named) else {
                return Err(PipelineError::NoSuchStepBefore {
                    step: step.name.clone(),
                    named: named.clone(),
                });
            };
            if allowed.is_empty() {
                return Err(PipelineError::NoOutcomeNamed {
                    step: step.name.clone(),
                    named: named.clone(),
                });
            }
            let outcomes = before.outcomes();
            if let Some(unknown) = allowed.iter().find(|outcome| !outcomes.contains(outcome)) {
                return Err(PipelineError::UnknownOutcome {
                    step: step.name.clone(),
                    named: named.clone(),
                    outcome: unknown.clone(),
                });
            }
        }
        Ok(())
    }

    /// Every choice of one outcome for each step that has some.
    fn every_outcome(&self) -> Result<Vec<CameTo<'_>>, PipelineError> {
        let mut every = vec![CameTo::new()];
        for step in self.steps.iter().filter(|step| !step.outcomes().is_empty()) {
            if every.len().saturating_mul(step.outcomes().len()) > Self::MOST_WAYS {
                return Err(PipelineError::ManyWays);
            }
            let mut further = Vec::with_capacity(every.len().saturating_mul(step.outcomes().len()));
            for before in &every {
                for outcome in step.outcomes() {
                    let mut came_to = before.clone();
                    came_to.insert(&step.name, outcome);
                    further.push(came_to);
                }
            }
            every = further;
        }
        Ok(every)
    }
}

/// Whether a step is taken as far as it depends on the step `named` alone, which has to come to one of
/// `allowed`. `before` are the steps before it, each with whether it is taken.
fn by_one<'s>(
    mut before: impl Iterator<Item = (&'s PipelineStep, &'s Taken)>,
    outcomes: &CameTo<'_>,
    named: &PipelineName,
    allowed: &BTreeSet<StepOutcome>,
) -> Taken {
    let before = before.find(|(before, _)| before.name == *named);
    match (before.map(|(_, taken)| *taken), outcomes.get(named)) {
        (None | Some(Taken::No), _) => Taken::No,
        (Some(_), Some(outcome)) if !allowed.contains(*outcome) => Taken::No,
        (Some(before), Some(_)) => before,
        (Some(Taken::Yes | Taken::NotKnown), None) => Taken::NotKnown,
    }
}

/// The outcomes as a refusal names them; empty when there are none.
fn told(outcomes: &CameTo<'_>) -> String {
    let mut told = String::new();
    for (step, outcome) in outcomes {
        let between = if told.is_empty() { "" } else { " and " };
        let _ = write!(told, "{between}'{step}' comes to '{outcome}'");
    }
    told
}

/// A way that leads to work, as it lies between its person and the agent.
struct WorkingWay<'a> {
    /// The steps on it in which the person approves something.
    approvals: BTreeSet<&'a PipelineName>,
    /// What the person decides on it.
    decided: CameTo<'a>,
    /// What leads along it.
    outcomes: &'a CameTo<'a>,
}

impl<'a> WorkingWay<'a> {
    /// The approval on this way that a run misses on the `other`, which asks for some of these approvals and
    /// for no other, when what the agent says is all that parts the two.
    fn approval_passed_on(&self, other: &Self) -> Option<&'a PipelineName> {
        let has_fewer = other.approvals.is_subset(&self.approvals);
        let mut missed = self.approvals.difference(&other.approvals);
        let missed = missed.next().filter(|_| has_fewer)?;
        (!self.is_parted_from(other)).then_some(*missed)
    }

    /// Whether its person has to decide something else for a run to go the `other` way.
    fn is_parted_from(&self, other: &Self) -> bool {
        self.decided.iter().any(|(step, outcome)| {
            let there = other.decided.get(step);
            there.is_some_and(|there| there != outcome)
        })
    }
}

impl<'a> Way<'a> {
    /// The places of the steps that are taken for sure, in order.
    fn places(&self) -> impl DoubleEndedIterator<Item = usize> {
        let taken = self.taken.iter().enumerate();
        taken.filter_map(|(place, taken)| (*taken == Taken::Yes).then_some(place))
    }

    /// The steps that are taken for sure, in order, each with its place.
    fn steps(&self) -> impl DoubleEndedIterator<Item = (usize, &'a PipelineStep)> {
        self.places()
            .filter_map(|place| Some((place, self.steps.get(place)?)))
    }

    /// The step at `place`; none where the run does not take it.
    fn step(&self, place: usize) -> Option<&'a PipelineStep> {
        (self.taken.get(place) == Some(&Taken::Yes))
            .then(|| self.steps.get(place))
            .flatten()
    }

    /// The end, which is the place behind the last step.
    const fn end(&self) -> usize {
        self.steps.len()
    }

    /// The place where a run stands once it leaves `place` behind; the end when no step is taken after it.
    /// Of steps that are done at the same time it stands on the last.
    pub(crate) fn after(&self, place: usize) -> usize {
        let mut next = self.places().find(|next| *next > place);
        while let Some(later) = next.map(|next| next + 1).filter(|at| self.joins(*at)) {
            next = Some(later);
        }
        next.unwrap_or_else(|| self.end())
    }

    /// The place of the last step that was done before the one at `place` and all beside it.
    pub(crate) fn before(&self, place: usize) -> Option<usize> {
        let first = self.first_beside(place);
        self.places().rfind(|before| *before < first)
    }

    /// The steps that are done at the same time as the last of them, which is at `place`, without that one.
    pub(crate) fn beside(&self, place: usize) -> Vec<&'a PipelineStep> {
        let places = self.first_beside(place)..place;
        places.filter_map(|place| self.step(place)).collect()
    }

    fn first_beside(&self, place: usize) -> usize {
        let mut first = place;
        while self.joins(first) {
            first -= 1;
        }
        first
    }

    /// Whether the step at `place` is done at the same time as the one before it: a run takes both.
    fn joins(&self, place: usize) -> bool {
        self.step(place).is_some_and(|step| step.beside)
            && place
                .checked_sub(1)
                .is_some_and(|before| self.step(before).is_some())
    }

    /// Whether the run does work that changes the files, or may yet.
    pub(crate) fn may_work(&self) -> bool {
        self.may(PipelineStep::does_work)
    }

    /// Whether another agent judges the work of the run, or may yet.
    pub(crate) fn may_be_reviewed(&self) -> bool {
        self.may(|step| matches!(step.does, Does::Review))
    }

    fn may(&self, is_it: impl Fn(&PipelineStep) -> bool) -> bool {
        let mut steps = self.steps.iter().zip(&self.taken);
        steps.any(|(step, taken)| *taken != Taken::No && is_it(step))
    }

    /// Whether a step before `place` does work.
    pub(crate) fn has_work_before(&self, place: usize) -> bool {
        self.steps()
            .any(|(at, step)| at < place && step.does_work())
    }

    /// The nearest step of the agent, at `place` or before it. After work that is always work, for no
    /// step answers then.
    pub(crate) fn agent_for(&self, place: usize) -> usize {
        self.steps()
            .rfind(|(at, step)| *at <= place && step.is_an_agents())
            .map(|(at, _)| at)
            .unwrap_or_default()
    }

    /// The first step that judges the last work; the end where none does any.
    pub(crate) fn judged_from(&self) -> usize {
        self.steps()
            .rfind(|(_, step)| step.does_work())
            .map_or_else(|| self.end(), |(last, _)| self.after(last))
    }

    /// What a person decides on it, of the `outcomes` that lead along it.
    fn decided(&self, outcomes: &CameTo<'a>) -> CameTo<'a> {
        let decisions = self.steps().map(|(_, step)| step);
        let decisions = decisions.filter(|step| matches!(step.does, Does::Decision { .. }));
        decisions
            .filter_map(|step| Some((&step.name, *outcomes.get(&step.name)?)))
            .collect()
    }

    /// The steps in which its person approves something.
    fn approvals(&self) -> BTreeSet<&'a PipelineName> {
        let steps = self.steps().map(|(_, step)| step);
        let approvals = steps.filter(|step| step.does == Does::Approval);
        approvals.map(|step| &step.name).collect()
    }

    /// The step taken right before `place`.
    fn step_before(&self, place: usize) -> Option<&'a PipelineStep> {
        let before = self.places().rfind(|before| *before < place);
        before.and_then(|before| self.step(before))
    }

    /// Refuses an order in which some of the work would go on unjudged.
    fn check_order(&self) -> Result<(), PipelineError> {
        let judged_from = self.judged_from();
        let works = self.steps().filter(|(_, step)| step.does_work()).count();
        for (place, step) in self.steps() {
            let next = self.step(self.after(place));
            let before = self.step_before(place);
            let is_work_done = self.has_work_before(place);
            let refused = match &step.does {
                Does::Answer { .. } if is_work_done => PipelineError::AnswerAfterWork,
                Does::Approval
                    if !before.is_some_and(|before| matches!(before.does, Does::Answer { .. })) =>
                {
                    PipelineError::ApprovalWithoutAnswer
                }
                Does::Decision { .. } if is_work_done => PipelineError::DecisionAfterWork,
                Does::Checks(_) | Does::Review if !is_work_done => PipelineError::NothingToJudge,
                Does::Work { .. }
                    if !next.is_some_and(|next| matches!(next.does, Does::Checks(_))) =>
                {
                    PipelineError::Unchecked
                }
                Does::Work { instructions: None } if works > 1 => PipelineError::NoInstructions,
                Does::Checks(Judges::Own { .. }) if place == judged_from => {
                    PipelineError::NotRequired
                }
                Does::Checks(Judges::Own { when_changed, .. })
                    if !when_changed.is_empty() && before.is_some_and(PipelineStep::does_work) =>
                {
                    PipelineError::FirstJudgeLeftOut
                }
                Does::Review if next.is_some() => PipelineError::ReviewNotLast,
                Does::Work { .. }
                | Does::Answer { .. }
                | Does::Approval
                | Does::Decision { .. }
                | Does::Checks(_)
                | Does::Review => continue,
            };
            return Err(refused(step.name.clone()));
        }
        Ok(())
    }
}
