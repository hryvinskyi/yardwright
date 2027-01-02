//! Where a run stands among the steps of its pipeline: the order of work that the owner of its
//! machine described, in place of the one every run follows otherwise.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::text::{has_control, hides_or_breaks, is_slug, one_line, string_value, without_hidden};

/// The name of a pipeline or of one of its steps.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PipelineName(String);

/// Why a text names neither a pipeline nor a step of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "the name of a pipeline or of its step is 1 to 40 lowercase letters, digits and '-', and begins \
     with a letter or a digit"
)]
pub struct PipelineNameError;

impl PipelineName {
    /// The longest name, in characters.
    pub const MAX_CHARS: usize = 40;

    /// Parses a name.
    ///
    /// # Errors
    /// [`PipelineNameError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, PipelineNameError> {
        if is_slug(text, Self::MAX_CHARS, &['-']) {
            Ok(Self(text.to_owned()))
        } else {
            Err(PipelineNameError)
        }
    }

    /// The pipeline that a run follows when none is chosen.
    pub fn feature() -> Self {
        Self("feature".to_owned())
    }

    /// The pipeline whose work begins when a person approved the plan of it.
    pub fn plan_first() -> Self {
        Self("plan-first".to_owned())
    }

    /// The step of it where the agent says how it will do the work.
    pub fn plan() -> Self {
        Self("plan".to_owned())
    }

    /// The step of it where a person approves that.
    pub fn agreed() -> Self {
        Self("agreed".to_owned())
    }

    /// The step of it where the agent does the work.
    pub fn build() -> Self {
        Self("build".to_owned())
    }

    /// The step of the usual pipeline where the agent does the work.
    pub fn work() -> Self {
        Self("work".to_owned())
    }

    /// The step of either where the required checks judge the work.
    pub fn checks() -> Self {
        Self("checks".to_owned())
    }

    /// The step of either where another agent judges the work.
    pub fn review() -> Self {
        Self("review".to_owned())
    }
}

string_value!(PipelineName, PipelineNameError);

/// What a step that answers came to, in a word that the description of its pipeline names.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct StepOutcome(String);

/// Why a text names no outcome of a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "an outcome of a step is 1 to {} lowercase letters, digits and '-', and begins with a letter or a \
     digit",
    StepOutcome::MAX_CHARS
)]
pub struct StepOutcomeError;

impl StepOutcome {
    /// The longest outcome, in characters.
    pub const MAX_CHARS: usize = 40;

    /// Parses an outcome.
    ///
    /// # Errors
    /// [`StepOutcomeError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, StepOutcomeError> {
        if is_slug(text, Self::MAX_CHARS, &['-']) {
            Ok(Self(text.to_owned()))
        } else {
            Err(StepOutcomeError)
        }
    }
}

string_value!(StepOutcome, StepOutcomeError);

/// What a pipeline is for, as a person reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PipelineTitle(String);

/// Why a text is no title of a pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "the title of a pipeline is one line of 1 to {} characters",
    PipelineTitle::MAX_CHARS
)]
pub struct PipelineTitleError;

impl PipelineTitle {
    /// The longest title, in characters.
    pub const MAX_CHARS: usize = 80;

    /// Parses a title, trimming whitespace at both ends.
    ///
    /// # Errors
    /// [`PipelineTitleError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, PipelineTitleError> {
        let text = text.trim();
        let shown = !has_control(text) && !text.chars().any(hides_or_breaks);
        if !text.is_empty() && shown && text.chars().count() <= Self::MAX_CHARS {
            Ok(Self(text.to_owned()))
        } else {
            Err(PipelineTitleError)
        }
    }

    /// The title that others read of the pipeline `name`, whose description says `written`: that on
    /// one line and without the characters that hide or break, or the name when nothing is left.
    pub fn shown(name: &PipelineName, written: &str) -> Self {
        let line = one_line(&without_hidden(written), Self::MAX_CHARS);
        Self(line.unwrap_or_else(|| name.to_string()))
    }
}

string_value!(PipelineTitle, PipelineTitleError);

/// What a machine says of a pipeline of yw or of its owner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelineChoice {
    /// A run can follow it, and this is its title.
    Fit(PipelineTitle),
    /// None can: its description breaks a rule. Which one is told on the machine alone, for the
    /// reason may repeat a line of the file.
    Unfit,
}

/// The pipelines a machine names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "BTreeMap<PipelineName, PipelineChoice>",
    into = "BTreeMap<PipelineName, PipelineChoice>"
)]
pub struct MachinePipelines(BTreeMap<PipelineName, PipelineChoice>);

/// Why a list is not the pipelines of a machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a machine names {} pipelines at most", MachinePipelines::MAX)]
pub struct MachinePipelinesError;

impl MachinePipelines {
    /// The most pipelines a machine names.
    pub const MAX: usize = 20;

    /// The pipelines of these names.
    ///
    /// # Errors
    /// [`MachinePipelinesError`] for more than [`Self::MAX`].
    pub fn new(
        pipelines: BTreeMap<PipelineName, PipelineChoice>,
    ) -> Result<Self, MachinePipelinesError> {
        if pipelines.len() > Self::MAX {
            return Err(MachinePipelinesError);
        }
        Ok(Self(pipelines))
    }

    /// Every pipeline, by its name.
    pub const fn all(&self) -> &BTreeMap<PipelineName, PipelineChoice> {
        &self.0
    }
}

impl TryFrom<BTreeMap<PipelineName, PipelineChoice>> for MachinePipelines {
    type Error = MachinePipelinesError;

    fn try_from(pipelines: BTreeMap<PipelineName, PipelineChoice>) -> Result<Self, Self::Error> {
        Self::new(pipelines)
    }
}

impl From<MachinePipelines> for BTreeMap<PipelineName, PipelineChoice> {
    fn from(pipelines: MachinePipelines) -> Self {
        pipelines.0
    }
}

/// The pipelines of a machine that change no code: a run by one ends with an answer and opens no pull
/// request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "BTreeSet<PipelineName>", into = "BTreeSet<PipelineName>")]
pub struct AnswerOnly(BTreeSet<PipelineName>);

impl AnswerOnly {
    /// The pipelines of these names.
    ///
    /// # Errors
    /// [`MachinePipelinesError`] for more than [`MachinePipelines::MAX`].
    pub fn new(names: BTreeSet<PipelineName>) -> Result<Self, MachinePipelinesError> {
        if names.len() > MachinePipelines::MAX {
            return Err(MachinePipelinesError);
        }
        Ok(Self(names))
    }

    /// Whether the pipeline of this name is one of them.
    pub fn has(&self, name: &PipelineName) -> bool {
        self.0.contains(name)
    }

    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl TryFrom<BTreeSet<PipelineName>> for AnswerOnly {
    type Error = MachinePipelinesError;

    fn try_from(names: BTreeSet<PipelineName>) -> Result<Self, Self::Error> {
        Self::new(names)
    }
}

impl From<AnswerOnly> for BTreeSet<PipelineName> {
    fn from(names: AnswerOnly) -> Self {
        names.0
    }
}

/// The step of a pipeline that a run stands on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "PlaceFields", into = "PlaceFields")]
pub struct PipelinePlace {
    name: PipelineName,
    step: PipelineName,
    number: u32,
    of: u32,
}

/// Why numbers are not those of a step of a pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error(
    "a pipeline has at most {} steps, and its steps are counted from 1",
    PipelinePlace::MAX_STEPS
)]
pub struct PipelinePlaceError;

impl PipelinePlace {
    /// The most steps a pipeline has.
    pub const MAX_STEPS: u32 = 12;

    /// The step called `step`, the one with this `number`, counted from 1, `of` those the pipeline
    /// `name` has.
    ///
    /// # Errors
    /// [`PipelinePlaceError`] when no pipeline has a step with that number.
    pub fn new(
        name: PipelineName,
        step: PipelineName,
        number: u32,
        of: u32,
    ) -> Result<Self, PipelinePlaceError> {
        if (1..=of).contains(&number) && of <= Self::MAX_STEPS {
            Ok(Self {
                name,
                step,
                number,
                of,
            })
        } else {
            Err(PipelinePlaceError)
        }
    }

    /// What the pipeline is called.
    pub const fn name(&self) -> &PipelineName {
        &self.name
    }

    /// What the step is called.
    pub const fn step(&self) -> &PipelineName {
        &self.step
    }

    /// Which of the steps it is, counted from 1.
    pub const fn number(&self) -> u32 {
        self.number
    }

    /// How many steps the pipeline has.
    pub const fn of(&self) -> u32 {
        self.of
    }
}

/// A place as it is stored and sent, read back through [`PipelinePlace::new`].
#[derive(Serialize, Deserialize)]
struct PlaceFields {
    name: PipelineName,
    step: PipelineName,
    number: u32,
    of: u32,
}

impl From<PipelinePlace> for PlaceFields {
    fn from(place: PipelinePlace) -> Self {
        Self {
            name: place.name,
            step: place.step,
            number: place.number,
            of: place.of,
        }
    }
}

impl TryFrom<PlaceFields> for PipelinePlace {
    type Error = PipelinePlaceError;

    fn try_from(fields: PlaceFields) -> Result<Self, Self::Error> {
        Self::new(fields.name, fields.step, fields.number, fields.of)
    }
}
