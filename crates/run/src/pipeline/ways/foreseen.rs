//! What can be said of a run before it begins: every way through its pipeline, and the one that it goes when
//! its steps come to what somebody supposes.

use std::collections::BTreeMap;

use thiserror::Error;

use yw_domain::run::pipeline::{PipelineName, StepOutcome};

use super::super::{Does, Pipeline, PipelineStep};
use super::{CameTo, Taken, Way, by_one};

/// One way through a pipeline.
#[derive(Debug, PartialEq, Eq)]
pub struct WayThrough<'a> {
    /// What leads along it: the outcome of each step on it that has some.
    pub outcomes: BTreeMap<&'a PipelineName, &'a StepOutcome>,
    /// The steps on it, in order.
    pub steps: Vec<&'a PipelineStep>,
    /// What a run has come to at its end.
    pub ends: EndsWith,
}

/// What a run that came to the end of its pipeline leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndsWith {
    /// Work that is published.
    PullRequest,
    /// An answer alone.
    Answer,
}

/// What is supposed of a run that has not begun.
#[derive(Debug, Default)]
pub struct Supposed {
    /// What its steps come to.
    pub outcomes: BTreeMap<PipelineName, StepOutcome>,
    /// The files that its work changes; `None` where nothing is supposed of them.
    pub changed: Option<Vec<String>>,
}

/// The way of a run as far as what is supposed of it tells.
#[derive(Debug, PartialEq, Eq)]
pub struct Foreseen<'a> {
    /// Every step of the pipeline, in order.
    pub steps: Vec<(&'a PipelineStep, Passage<'a>)>,
    /// What the run has come to at its end; `None` where a step is not known to be taken that decides it.
    pub ends: Option<EndsWith>,
}

/// Whether a run takes a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Passage<'a> {
    /// It does.
    Taken,
    /// It does not.
    LeftOut(Because<'a>),
    /// Nobody can tell before more is supposed.
    NotKnown(Because<'a>),
}

/// What keeps a step from being taken for sure.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Because<'a> {
    /// What this step before it comes to, or that the run does not take that one.
    Step(&'a PipelineName),
    /// The files that it is for.
    Files,
}

/// Why nothing can be foreseen from what is supposed.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum SupposedError {
    /// The pipeline has no such step.
    #[error("the pipeline has no step '{0}'")]
    NoSuchStep(PipelineName),
    /// The step comes to nothing that leads anywhere.
    #[error("step '{0}' has no outcomes")]
    NoOutcomes(PipelineName),
    /// The step cannot come to that.
    #[error("step '{step}' comes to {known}, and not to '{outcome}'")]
    UnknownOutcome {
        /// The step.
        step: PipelineName,
        /// What was supposed.
        outcome: StepOutcome,
        /// What it can come to, as a sentence names them.
        known: String,
    },
}

impl Pipeline {
    /// Every way through the pipeline, in the order in which its steps name their outcomes.
    pub fn ways(&self) -> Vec<WayThrough<'_>> {
        let mut ways: Vec<WayThrough<'_>> = Vec::new();
        for outcomes in self.every_outcome().unwrap_or_default() {
            let way = self.way(&outcomes);
            let steps: Vec<_> = way.steps().map(|(_, step)| step).collect();
            let along = steps
                .iter()
                .filter_map(|step| outcomes.get_key_value(&step.name))
                .map(|(step, outcome)| (*step, *outcome))
                .collect();
            let way = WayThrough {
                outcomes: along,
                steps,
                ends: if way.may_work() {
                    EndsWith::PullRequest
                } else {
                    EndsWith::Answer
                },
            };
            if !ways.contains(&way) {
                ways.push(way);
            }
        }
        ways
    }

    /// The way of a run of which that is `supposed`.
    ///
    /// # Errors
    /// [`SupposedError`] when a step cannot come to what is supposed of it.
    pub fn foreseen(&self, supposed: &Supposed) -> Result<Foreseen<'_>, SupposedError> {
        let mut outcomes = CameTo::new();
        for (named, outcome) in &supposed.outcomes {
            let (step, outcome) = self.supposed_of(named, outcome)?;
            outcomes.insert(step, outcome);
        }
        let way = self.way(&outcomes);
        let steps = self.steps.iter().zip(&way.taken).map(|(step, taken)| {
            let changed = supposed.changed.as_deref();
            (step, way.passage(step, *taken, &outcomes, changed))
        });
        let steps = steps.collect();
        let works = way.steps().any(|(_, step)| step.does_work());
        let ends = match (works, way.may_work()) {
            (true, _) => Some(EndsWith::PullRequest),
            (false, false) => Some(EndsWith::Answer),
            (false, true) => None,
        };
        Ok(Foreseen { steps, ends })
    }

    /// The step called `named` and its outcome that is supposed of it.
    fn supposed_of(
        &self,
        named: &PipelineName,
        outcome: &StepOutcome,
    ) -> Result<(&PipelineName, &StepOutcome), SupposedError> {
        let step = self.steps.iter().find(|step| step.name == *named);
        let step = step.ok_or_else(|| SupposedError::NoSuchStep(named.clone()))?;
        if step.outcomes().is_empty() {
            return Err(SupposedError::NoOutcomes(named.clone()));
        }
        let known = step.outcomes().iter().find(|known| *known == outcome);
        let known = known.ok_or_else(|| {
            let known: Vec<_> = step.outcomes().iter().map(StepOutcome::as_str).collect();
            SupposedError::UnknownOutcome {
                step: named.clone(),
                outcome: outcome.clone(),
                known: known.join(" or "),
            }
        })?;
        Ok((&step.name, known))
    }
}

impl<'a> Way<'a> {
    /// Whether the run takes `step`, whose condition says `taken`, when its work changes the files `changed`.
    fn passage(
        &self,
        step: &'a PipelineStep,
        taken: Taken,
        outcomes: &CameTo<'a>,
        changed: Option<&[String]>,
    ) -> Passage<'a> {
        let because = || {
            let mut named = step.when.all().iter();
            let settles = named.find(|(named, allowed)| {
                let steps = self.steps.iter().zip(&self.taken);
                by_one(steps, outcomes, named, allowed) == taken
            });
            settles.map_or(Because::Files, |(named, _)| Because::Step(named))
        };
        match taken {
            Taken::No => Passage::LeftOut(because()),
            Taken::NotKnown => Passage::NotKnown(because()),
            Taken::Yes if step.when_changed().is_empty() => Passage::Taken,
            Taken::Yes => match changed {
                None => Passage::NotKnown(Because::Files),
                Some(changed) if step.is_for(changed) => Passage::Taken,
                Some(_) => Passage::LeftOut(Because::Files),
            },
        }
    }
}

impl EndsWith {
    /// The word for it in what yw writes for programs.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PullRequest => "pull_request",
            Self::Answer => "answer",
        }
    }
}

impl Does {
    /// Whether a run waits for its person in such a step.
    pub const fn waits_for_its_person(&self) -> bool {
        match self {
            Self::Approval | Self::Decision { .. } => true,
            Self::Work { .. } | Self::Answer { .. } | Self::Checks(_) | Self::Review => false,
        }
    }
}
