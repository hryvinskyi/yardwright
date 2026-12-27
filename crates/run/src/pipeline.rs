//! The order of the work of a run: which steps it has, what each does and who judges the work.
//!
//! The owner of a machine describes a pipeline in a file, and a run that began by one keeps a copy. A
//! description whose work nobody would judge is refused before any run follows it.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use yw_domain::run::pipeline::{PipelineName, PipelinePlace};

/// The steps of a run and what they are called. Its agent may answer in words first, and a person
/// approve that. From the first step that does work on, the checks judge the work of each step that does
/// any, and the required checks judge the last of it. Without such a step the run ends with an answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "PipelineFields", into = "PipelineFields")]
pub struct Pipeline {
    name: PipelineName,
    title: String,
    steps: Vec<PipelineStep>,
}

/// One step of a pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "StepFields", into = "StepFields")]
pub struct PipelineStep {
    /// What it is called, unlike every other step of its pipeline.
    pub name: PipelineName,
    /// What happens in it.
    pub does: Does,
}

/// What happens in a step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Does {
    /// The agent changes the files.
    Work {
        /// What it is to do in this step; none where the step is the whole of the work item.
        instructions: Option<String>,
    },
    /// The agent reads the files, changes none and answers in words.
    Answer {
        /// What it is to answer.
        instructions: String,
    },
    /// A person approves the answer right before it, or says what to change in it.
    Approval,
    /// Commands judge the work.
    Checks(Judges),
    /// Another agent judges the work.
    Review,
}

impl Does {
    const WORK: &str = "work";
    const ANSWER: &str = "answer";
    const APPROVAL: &str = "approval";
    const CHECKS: &str = "checks";
    const REVIEW: &str = "review";

    /// The word for it in a description.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Work { .. } => Self::WORK,
            Self::Answer { .. } => Self::ANSWER,
            Self::Approval => Self::APPROVAL,
            Self::Checks(_) => Self::CHECKS,
            Self::Review => Self::REVIEW,
        }
    }
}

/// Which commands judge the work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Judges {
    /// The checks that the settings of the machine require of every run.
    Required,
    /// The step's own.
    Own {
        /// What runs, in order.
        commands: Vec<StepCommand>,
        /// How each has to end for the work to pass.
        expect: Expect,
    },
}

/// A command of a step's own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StepCommand {
    /// What it is called, unlike every other command of its step.
    pub name: String,
    /// What runs.
    pub command: String,
}

/// How the commands of a step have to end for the work to pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Expect {
    /// Each succeeds.
    #[default]
    Pass,
    /// Each fails, as a new test does before the work that it is for.
    Fail,
}

impl Expect {
    /// Whether it is what is meant where nothing is said.
    pub(crate) fn is_usual(&self) -> bool {
        *self == Self::default()
    }
}

/// Why no run follows a description.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PipelineError {
    /// It takes the name of the pipeline that a run follows when none is chosen.
    #[error("'feature' is the name of the usual pipeline, so no other has it")]
    NameTaken,
    /// Its title is none.
    #[error(
        "the title of a pipeline is one line of 1 to {} characters",
        Pipeline::LONGEST_TITLE
    )]
    Title,
    /// It has no step.
    #[error("a pipeline has at least one step")]
    NoSteps,
    /// It has more steps than a place in it can tell.
    #[error("a pipeline has at most {} steps", PipelinePlace::MAX_STEPS)]
    ManySteps,
    /// Its first step judges what nobody did.
    #[error("step '{0}': a pipeline begins with a step that does work or answers")]
    BeginsWithoutWork(PipelineName),
    /// Two steps have one name.
    #[error("step '{0}': another step has that name")]
    SameStep(PipelineName),
    /// An answer would come when the work is done, which its pull request tells of.
    #[error("step '{0}': an answer stands before the first step that does work")]
    AnswerAfterWork(PipelineName),
    /// There is no answer for a person to approve.
    #[error("step '{0}': an approval comes right after an answer")]
    ApprovalWithoutAnswer(PipelineName),
    /// It judges work before any is done.
    #[error("step '{0}': checks and a review judge work, and no step before it does any")]
    NothingToJudge(PipelineName),
    /// Something else follows work, or nothing does.
    #[error("step '{0}': a step of checks comes right after each step that does work")]
    Unchecked(PipelineName),
    /// Commands of its own are the first to judge the last work.
    #[error(
        "step '{0}': the required checks come right after the last work, so this step has no run; \
         commands of its own go into a step after it"
    )]
    NotRequired(PipelineName),
    /// A step comes after the review.
    #[error("step '{0}': a review is the last step, and the only review")]
    ReviewNotLast(PipelineName),
    /// The agent would not know which part of the work the step is.
    #[error("step '{0}': where several steps do work, each of them has instructions")]
    NoInstructions(PipelineName),
    /// The agent would not know what to answer.
    #[error("step '{0}': a step that answers has instructions")]
    AnswerWithoutInstructions(PipelineName),
    /// The instructions say nothing or too much.
    #[error(
        "step '{0}': instructions are 1 to {longest} characters",
        longest = Pipeline::LONGEST_INSTRUCTIONS
    )]
    Instructions(PipelineName),
    /// It has a list of commands with nothing in it.
    #[error(
        "step '{0}': run names at least one command; a step without run has the required checks"
    )]
    NoCommands(PipelineName),
    /// A command cannot be told by its name.
    #[error(
        "step '{0}': the name of a command is one line of 1 to {longest} characters",
        longest = Pipeline::LONGEST_COMMAND_NAME
    )]
    CommandName(PipelineName),
    /// Two commands of a step have one name.
    #[error("step '{step}': two commands are named '{command}'")]
    SameCommand {
        /// The step.
        step: PipelineName,
        /// The name both have.
        command: String,
    },
    /// A command has a name and nothing to run.
    #[error("step '{step}': '{command}' has no command")]
    EmptyCommand {
        /// The step.
        step: PipelineName,
        /// What the command is called.
        command: String,
    },
    /// The required checks are expected to do something.
    #[error("step '{0}': expect stands beside run, for the required checks always have to pass")]
    ExpectWithoutRun(PipelineName),
    /// A step that judges is told what to do.
    #[error("step '{0}': only a step that does work has instructions, or one that answers")]
    InstructionsWithoutWork(PipelineName),
    /// An approval is told what to do.
    #[error("step '{0}': an approval says nothing of its own; it asks about the answer before it")]
    ApprovalSays(PipelineName),
    /// A step that is none of checks has commands.
    #[error("step '{0}': only a step of checks has run and expect")]
    RunWithoutChecks(PipelineName),
    /// No step does that.
    #[error(
        "step '{step}': a step does work, checks or review, not '{does}'; before the first work it \
         may also do answer or approval"
    )]
    UnknownKind {
        /// The step.
        step: PipelineName,
        /// What it is said to do.
        does: String,
    },
}

static USUAL: LazyLock<Pipeline> = LazyLock::new(|| {
    let step = |name, does| PipelineStep { name, does };
    Pipeline {
        name: PipelineName::feature(),
        title: "Work, the required checks and a review".to_owned(),
        steps: vec![
            step(PipelineName::work(), Does::Work { instructions: None }),
            step(PipelineName::checks(), Does::Checks(Judges::Required)),
            step(PipelineName::review(), Does::Review),
        ],
    }
});

impl Pipeline {
    /// The version of the rules that a description is written for. A run keeps its description for as
    /// long as it lasts, so the rules of a version never become stricter.
    pub const CONTRACT: u32 = 1;
    /// The longest title, in characters.
    pub const LONGEST_TITLE: usize = 80;
    /// The longest instructions of a step, in characters.
    pub const LONGEST_INSTRUCTIONS: usize = 4000;
    /// The longest name of a command, in characters.
    pub const LONGEST_COMMAND_NAME: usize = 100;

    /// The pipeline `name` with these `steps`, told to a person by its `title`.
    ///
    /// # Errors
    /// [`PipelineError`] names the rule it breaks, and the step where the rule is about one.
    pub fn new(
        name: PipelineName,
        title: String,
        steps: Vec<PipelineStep>,
    ) -> Result<Self, PipelineError> {
        if name == USUAL.name {
            return Err(PipelineError::NameTaken);
        }
        if !is_one_line(&title, Self::LONGEST_TITLE) {
            return Err(PipelineError::Title);
        }
        let Some(first) = steps.first() else {
            return Err(PipelineError::NoSteps);
        };
        if !u32::try_from(steps.len()).is_ok_and(|steps| steps <= PipelinePlace::MAX_STEPS) {
            return Err(PipelineError::ManySteps);
        }
        if !first.is_an_agents() {
            return Err(PipelineError::BeginsWithoutWork(first.name.clone()));
        }
        let mut names = BTreeSet::new();
        for step in &steps {
            if !names.insert(&step.name) {
                return Err(PipelineError::SameStep(step.name.clone()));
            }
            step.check()?;
        }
        let pipeline = Self { name, title, steps };
        pipeline.check_order()?;
        Ok(pipeline)
    }

    /// The order every run follows when no other is chosen.
    pub fn feature() -> &'static Self {
        &USUAL
    }

    /// Refuses an order in which some of the work would go on unjudged.
    fn check_order(&self) -> Result<(), PipelineError> {
        let judged_from = self.judged_from();
        let works = self.steps.iter().filter(|step| step.does_work()).count();
        for (place, step) in self.steps.iter().enumerate() {
            let next = self.steps.get(place + 1);
            let is_work_done = self.has_work_before(place);
            let refused = match &step.does {
                Does::Answer { .. } if is_work_done => PipelineError::AnswerAfterWork,
                Does::Approval if !self.answers_before(place) => {
                    PipelineError::ApprovalWithoutAnswer
                }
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
                Does::Review if next.is_some() => PipelineError::ReviewNotLast,
                Does::Work { .. }
                | Does::Answer { .. }
                | Does::Approval
                | Does::Checks(_)
                | Does::Review => continue,
            };
            return Err(refused(step.name.clone()));
        }
        Ok(())
    }

    /// What it is called.
    pub const fn name(&self) -> &PipelineName {
        &self.name
    }

    /// What a person reads it is for, as its description says it: it may hold characters that no
    /// reader sees.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Its steps, in order.
    pub fn steps(&self) -> &[PipelineStep] {
        &self.steps
    }

    /// Whether it is the order that a run follows when no other is chosen.
    pub fn is_feature(&self) -> bool {
        self.name == USUAL.name
    }

    /// Whether another agent judges the work before it is published.
    pub fn has_review(&self) -> bool {
        self.steps
            .iter()
            .any(|step| matches!(step.does, Does::Review))
    }

    /// Whether a step of it changes the files. A run without one ends with an answer, and has nothing
    /// to publish.
    pub fn has_work(&self) -> bool {
        self.has_work_before(self.steps.len())
    }

    /// Whether a step before `place` does work.
    pub(crate) fn has_work_before(&self, place: usize) -> bool {
        self.steps.iter().take(place).any(PipelineStep::does_work)
    }

    /// Whether the step right before `place` answers.
    fn answers_before(&self, place: usize) -> bool {
        place
            .checked_sub(1)
            .and_then(|before| self.steps.get(before))
            .is_some_and(|before| matches!(before.does, Does::Answer { .. }))
    }

    /// The commands of every step's own checks, in order.
    pub fn commands(&self) -> impl Iterator<Item = &str> {
        self.steps
            .iter()
            .flat_map(PipelineStep::commands)
            .map(|command| command.command.as_str())
    }

    /// The nearest step of the agent, at `place` or before it. After work that is always work, for no
    /// step answers then.
    pub(crate) fn agent_for(&self, place: usize) -> usize {
        self.steps
            .iter()
            .take(place.saturating_add(1))
            .rposition(PipelineStep::is_an_agents)
            .unwrap_or_default()
    }

    /// The first step that judges the last work; the end where none does any.
    pub(crate) fn judged_from(&self) -> usize {
        self.steps
            .iter()
            .rposition(PipelineStep::does_work)
            .map_or(self.steps.len(), |last| last + 1)
    }
}

impl PipelineStep {
    const fn does_work(&self) -> bool {
        matches!(self.does, Does::Work { .. })
    }

    /// Whether the agent of the run does it.
    const fn is_an_agents(&self) -> bool {
        matches!(self.does, Does::Work { .. } | Does::Answer { .. })
    }

    /// What the agent is to do in it; none in a step that others do, and where the work is the whole
    /// of the item.
    pub fn instructions(&self) -> Option<&str> {
        match &self.does {
            Does::Work { instructions } => instructions.as_deref(),
            Does::Answer { instructions } => Some(instructions),
            Does::Approval | Does::Checks(_) | Does::Review => None,
        }
    }

    /// The commands of its own.
    fn commands(&self) -> &[StepCommand] {
        match &self.does {
            Does::Checks(Judges::Own { commands, .. }) => commands,
            Does::Work { .. }
            | Does::Answer { .. }
            | Does::Approval
            | Does::Checks(Judges::Required)
            | Does::Review => &[],
        }
    }

    /// Refuses what no step says, wherever it stands.
    fn check(&self) -> Result<(), PipelineError> {
        match &self.does {
            Does::Work {
                instructions: Some(text),
            }
            | Does::Answer { instructions: text }
                if text.trim().is_empty()
                    || text.chars().count() > Pipeline::LONGEST_INSTRUCTIONS =>
            {
                Err(PipelineError::Instructions(self.name.clone()))
            }
            Does::Checks(Judges::Own { commands, .. }) => self.check_commands(commands),
            Does::Work { .. }
            | Does::Answer { .. }
            | Does::Approval
            | Does::Checks(Judges::Required)
            | Does::Review => Ok(()),
        }
    }

    fn check_commands(&self, commands: &[StepCommand]) -> Result<(), PipelineError> {
        if commands.is_empty() {
            return Err(PipelineError::NoCommands(self.name.clone()));
        }
        let mut names = BTreeSet::new();
        for StepCommand { name, command } in commands {
            if !is_one_line(name, Pipeline::LONGEST_COMMAND_NAME) {
                return Err(PipelineError::CommandName(self.name.clone()));
            }
            if !names.insert(name) {
                return Err(PipelineError::SameCommand {
                    step: self.name.clone(),
                    command: name.clone(),
                });
            }
            if command.trim().is_empty() {
                return Err(PipelineError::EmptyCommand {
                    step: self.name.clone(),
                    command: name.clone(),
                });
            }
        }
        Ok(())
    }
}

/// Whether `text` says something in one line of at most `longest` characters.
fn is_one_line(text: &str, longest: usize) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= longest
        && !text.chars().any(char::is_control)
}

/// A pipeline as it is written, read back through [`Pipeline::new`].
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PipelineFields {
    name: PipelineName,
    title: String,
    steps: Vec<PipelineStep>,
}

impl From<Pipeline> for PipelineFields {
    fn from(pipeline: Pipeline) -> Self {
        Self {
            name: pipeline.name,
            title: pipeline.title,
            steps: pipeline.steps,
        }
    }
}

impl TryFrom<PipelineFields> for Pipeline {
    type Error = PipelineError;

    fn try_from(fields: PipelineFields) -> Result<Self, Self::Error> {
        Self::new(fields.name, fields.title, fields.steps)
    }
}

/// A step as it is written.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StepFields {
    name: PipelineName,
    does: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    run: Option<Vec<StepCommand>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    expect: Option<Expect>,
}

impl From<PipelineStep> for StepFields {
    fn from(step: PipelineStep) -> Self {
        let does = step.does.kind().to_owned();
        let (instructions, run, expect) = match step.does {
            Does::Work { instructions } => (instructions, None, None),
            Does::Answer { instructions } => (Some(instructions), None, None),
            Does::Checks(Judges::Own { commands, expect }) => (None, Some(commands), Some(expect)),
            Does::Approval | Does::Checks(Judges::Required) | Does::Review => (None, None, None),
        };
        Self {
            name: step.name,
            does,
            instructions,
            run,
            expect,
        }
    }
}

impl TryFrom<StepFields> for PipelineStep {
    type Error = PipelineError;

    fn try_from(fields: StepFields) -> Result<Self, Self::Error> {
        let StepFields {
            name,
            does,
            instructions,
            run,
            expect,
        } = fields;
        let does = match (does.as_str(), instructions, run, expect) {
            (Does::WORK, instructions, None, None) => Does::Work { instructions },
            (Does::ANSWER, Some(instructions), None, None) => Does::Answer { instructions },
            (Does::APPROVAL, None, None, None) => Does::Approval,
            (Does::CHECKS, None, None, None) => Does::Checks(Judges::Required),
            (Does::CHECKS, None, Some(commands), expect) => Does::Checks(Judges::Own {
                commands,
                expect: expect.unwrap_or_default(),
            }),
            (Does::REVIEW, None, None, None) => Does::Review,
            (Does::CHECKS, None, None, Some(_)) => {
                return Err(PipelineError::ExpectWithoutRun(name));
            }
            (Does::CHECKS | Does::REVIEW, Some(_), ..) => {
                return Err(PipelineError::InstructionsWithoutWork(name));
            }
            (Does::ANSWER, None, None, None) => {
                return Err(PipelineError::AnswerWithoutInstructions(name));
            }
            (Does::APPROVAL, ..) => return Err(PipelineError::ApprovalSays(name)),
            (Does::WORK | Does::ANSWER | Does::REVIEW, ..) => {
                return Err(PipelineError::RunWithoutChecks(name));
            }
            _ => return Err(PipelineError::UnknownKind { step: name, does }),
        };
        Ok(Self { name, does })
    }
}

#[cfg(test)]
#[path = "pipeline_tests.rs"]
mod tests;
