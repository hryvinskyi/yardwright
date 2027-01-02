//! The order of the work of a run: which steps it has, what each does and who judges the work.
//!
//! The owner of a machine describes a pipeline in a file, and a run that began by one keeps a copy. A
//! description whose work nobody would judge is refused before any run follows it.

use std::collections::BTreeSet;
use std::iter;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use yw_domain::paths::{PathGlob, PathGlobError, RelPath};
use yw_domain::run::pipeline::{PipelineName, PipelinePlace, StepOutcome};
use yw_domain::run::questions::{Question, Questions};

use crate::executor_name::ExecutorName;

mod built_in;
mod ways;

pub use ways::{
    Because, Condition, EndsWith, Foreseen, Passage, Supposed, SupposedError, WayThrough,
};
pub(crate) use ways::{CameTo, Way};

/// The steps of a run and what they are called. Its agent may answer in words first, and a person
/// approve that. From the first step that does work on, the checks judge the work of each step that does
/// any, and the required checks judge the last of it. Without such a step the run ends with an answer.
///
/// An answer can come to one of several outcomes, or a person decide on one after they read it, and a later
/// step be taken only after some of them. All that is said here holds on every way through the steps.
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
    /// What the steps before it have to come to for it to be taken.
    pub when: Condition,
    /// How many times it judges the work in one run when it refuses it each time: the run ends with the last
    /// of them. `None` where the fix rounds of the run alone are the limit.
    pub attempts: Option<u32>,
    /// Whether it judges the work at the same time as the step before it, where a run takes that one.
    pub beside: bool,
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
        /// What the answer can come to, of which the agent names one; none where nothing depends on it.
        outcomes: Vec<StepOutcome>,
    },
    /// A person approves the answer right before it, or says what to change in it.
    Approval,
    /// A person who read the answer before it decides what follows, or says what to change in that answer.
    Decision {
        /// What they are asked.
        question: String,
        /// What they choose from.
        outcomes: Vec<StepOutcome>,
    },
    /// Commands judge the work.
    Checks(Judges),
    /// Another agent judges the work.
    Review,
}

impl Does {
    const WORK: &str = "work";
    const ANSWER: &str = "answer";
    const APPROVAL: &str = "approval";
    const DECISION: &str = "decision";
    const CHECKS: &str = "checks";
    const REVIEW: &str = "review";

    /// The word for it in a description.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Work { .. } => Self::WORK,
            Self::Answer { .. } => Self::ANSWER,
            Self::Approval => Self::APPROVAL,
            Self::Decision { .. } => Self::DECISION,
            Self::Checks(_) => Self::CHECKS,
            Self::Review => Self::REVIEW,
        }
    }

    /// Whether it judges the work.
    const fn judges(&self) -> bool {
        matches!(self, Self::Checks(_) | Self::Review)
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
        /// The files that they are for: without a change to one of these they do not run. Empty where they
        /// always do.
        when_changed: Vec<PathGlob>,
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
    /// The executor of the run settings that it runs on; this machine when none is named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<ExecutorName>,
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
    /// Its answer cannot come to any of several things.
    #[error(
        "step '{0}': outcomes are 2 to {most}, each unlike the others",
        most = Pipeline::MOST_OUTCOMES
    )]
    Outcomes(PipelineName),
    /// Nothing but an answer or a decision comes to something.
    #[error("step '{0}': only a step that answers has outcomes, or a decision")]
    OutcomesWithoutAnswer(PipelineName),
    /// A person could not choose one of them by its word.
    #[error(
        "step '{0}': a decision has 2 to {most} outcomes, each unlike the others, and none of them is the \
         letter that another is chosen by",
        most = Question::MOST_CHOICES
    )]
    DecisionOutcomes(PipelineName),
    /// The person would not know what they decide.
    #[error(
        "step '{0}': a decision has a question, one line of 1 to {longest} characters",
        longest = Pipeline::LONGEST_QUESTION
    )]
    Question(PipelineName),
    /// Nobody is asked it.
    #[error("step '{0}': only a decision has a question")]
    QuestionWithoutDecision(PipelineName),
    /// There is nothing to read before the decision, or the work is done by then.
    #[error(
        "step '{0}': a decision stands after an answer and before the first step that does work"
    )]
    DecisionAfterWork(PipelineName),
    /// It judges nothing that could be tried again.
    #[error("step '{0}': only a step of checks or a review has attempts")]
    AttemptsWithoutJudge(PipelineName),
    /// The number of its attempts is out of bounds.
    #[error("step '{0}': attempts are 1 to {most}", most = Pipeline::MOST_ATTEMPTS)]
    Attempts(PipelineName),
    /// A judge that always has to judge would be passed over.
    #[error(
        "step '{0}': when_changed stands beside run, for the required checks and a review are never left out"
    )]
    WhenChangedWithoutRun(PipelineName),
    /// It is for no files, or for more than anybody lists.
    #[error(
        "step '{0}': when_changed names 1 to {most} patterns of files",
        most = Pipeline::MOST_PATTERNS
    )]
    WhenChanged(PipelineName),
    /// A pattern matches no file.
    #[error("step '{step}': when_changed '{pattern}': {why}")]
    Pattern {
        /// The step.
        step: PipelineName,
        /// The pattern as it is written.
        pattern: String,
        /// What is wrong with it.
        why: PathGlobError,
    },
    /// Work could go on without any judge.
    #[error(
        "step '{0}': the first checks after work always run; those with when_changed come after others"
    )]
    FirstJudgeLeftOut(PipelineName),
    /// It is taken after something that nobody did by then.
    #[error("step '{step}': when names '{named}', and no step before it has that name")]
    NoSuchStepBefore {
        /// The step with the condition.
        step: PipelineName,
        /// The step it names.
        named: PipelineName,
    },
    /// It is taken after none of the outcomes of a step.
    #[error("step '{step}': when names no outcome of '{named}'")]
    NoOutcomeNamed {
        /// The step with the condition.
        step: PipelineName,
        /// The step it names.
        named: PipelineName,
    },
    /// It is taken after what the step never comes to.
    #[error("step '{step}': when names '{outcome}', which is no outcome of '{named}'")]
    UnknownOutcome {
        /// The step with the condition.
        step: PipelineName,
        /// The step it names.
        named: PipelineName,
        /// What that step does not come to.
        outcome: StepOutcome,
    },
    /// No run takes it.
    #[error("step '{0}': no outcomes lead to it, so no run takes this step")]
    NeverTaken(PipelineName),
    /// The agent could lead its own work past a person.
    #[error(
        "step '{step}': the agent could pass this approval by, as the run does not come to it when {outcomes}; \
         and no approval of that way alone takes its place; only a decision of yours may lead to work so"
    )]
    PastApproval {
        /// The approval.
        step: PipelineName,
        /// What leads past it.
        outcomes: String,
    },
    /// There are more ways through it than anybody looks at.
    #[error(
        "the outcomes of the steps make more than {} ways through the pipeline",
        Pipeline::MOST_WAYS
    )]
    ManyWays,
    /// On one of the ways through it a rule is broken.
    #[error("{rule}, when {outcomes}")]
    OnAWay {
        /// What leads there.
        outcomes: String,
        /// The rule.
        rule: Box<PipelineError>,
    },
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
    /// It stands beside what it cannot wait for, or is none that judges.
    #[error(
        "step '{0}': beside is for a review or for checks with run, right after a step of checks with run"
    )]
    Beside(PipelineName),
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
         may also do answer, approval or decision"
    )]
    UnknownKind {
        /// The step.
        step: PipelineName,
        /// What it is said to do.
        does: String,
    },
}

impl PipelineError {
    /// This, of the way that `outcomes` lead to; as it is where there is one way alone.
    fn where_it_came_to(self, outcomes: String) -> Self {
        if outcomes.is_empty() {
            return self;
        }
        Self::OnAWay {
            outcomes,
            rule: Box::new(self),
        }
    }
}

impl Pipeline {
    /// The version of the rules that a description is written for, the latest this yw knows. It knows all
    /// up to it. A run keeps its description for as long as it lasts, so the rules of a version never
    /// become stricter.
    pub const CONTRACT: u32 = 2;
    /// The first version whose answers come to outcomes, whose steps are taken after some of them, whose
    /// person decides, and whose judges have attempts of their own, files that they are for or others beside them.
    const WAYS_SINCE: u32 = 2;
    /// The most outcomes of a step.
    pub const MOST_OUTCOMES: usize = 6;
    /// The longest title, in characters.
    pub const LONGEST_TITLE: usize = 80;
    /// The longest instructions of a step, in characters.
    pub const LONGEST_INSTRUCTIONS: usize = 4000;
    /// The longest name of a command, in characters.
    pub const LONGEST_COMMAND_NAME: usize = 100;
    /// The longest question of a decision, in characters. What is asked says also where the answer is.
    pub const LONGEST_QUESTION: usize = 200;
    /// The most attempts of a step that judges.
    pub const MOST_ATTEMPTS: u32 = 10;
    /// The most patterns of files that a step is for.
    pub const MOST_PATTERNS: usize = 20;

    /// The pipeline `name` with these `steps`, told to a person by its `title`.
    ///
    /// # Errors
    /// [`PipelineError`] names the rule it breaks, and the step where the rule is about one.
    pub fn new(
        name: PipelineName,
        title: String,
        steps: Vec<PipelineStep>,
    ) -> Result<Self, PipelineError> {
        if name == Self::feature().name {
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
        let before = iter::once(None).chain(steps.iter().map(Some));
        for (step, before) in steps.iter().zip(before) {
            if step.beside && !(step.may_join() && before.is_some_and(PipelineStep::may_be_joined))
            {
                return Err(PipelineError::Beside(step.name.clone()));
            }
        }
        let pipeline = Self { name, title, steps };
        pipeline.check_ways()?;
        Ok(pipeline)
    }

    /// The earliest version of the rules that knows all it says.
    pub fn contract(&self) -> u32 {
        if self.says_what_is_newer().is_some() {
            Self::WAYS_SINCE
        } else {
            1
        }
    }

    /// The first of its steps that says what the first version of the rules does not know, and the word for
    /// that in a description.
    pub fn says_what_is_newer(&self) -> Option<(&PipelineName, &'static str)> {
        let mut steps = self.steps.iter();
        steps.find_map(|step| Some((&step.name, step.newer_word()?)))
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
        self.name == Self::feature().name
    }

    /// Whether on some way through it another agent judges the work before it is published.
    pub fn has_review(&self) -> bool {
        self.steps
            .iter()
            .any(|step| matches!(step.does, Does::Review))
    }

    /// Whether on some way through it a step changes the files. A run without one ends with an answer, and
    /// has nothing to publish.
    pub fn has_work(&self) -> bool {
        self.steps.iter().any(PipelineStep::does_work)
    }

    /// The commands of every step's own checks, in order.
    pub fn commands(&self) -> impl Iterator<Item = &StepCommand> {
        self.steps.iter().flat_map(PipelineStep::commands)
    }
}

impl PipelineStep {
    /// The step called `name`, which every run takes.
    pub fn new(name: PipelineName, does: Does) -> Self {
        Self {
            name,
            does,
            when: Condition::default(),
            attempts: None,
            beside: false,
        }
    }

    /// What it says that the first version of the rules does not know.
    fn newer_word(&self) -> Option<&'static str> {
        if matches!(self.does, Does::Decision { .. }) {
            Some(Does::DECISION)
        } else if !self.outcomes().is_empty() {
            Some("outcomes")
        } else if !self.when.is_empty() {
            Some("when")
        } else if !self.when_changed().is_empty() {
            Some("when_changed")
        } else if self.attempts.is_some() {
            Some("attempts")
        } else if self.beside {
            Some("beside")
        } else if self.commands().iter().any(|command| command.on.is_some()) {
            Some("on")
        } else {
            None
        }
    }

    pub(crate) const fn does_work(&self) -> bool {
        matches!(self.does, Does::Work { .. })
    }

    /// Whether it can judge the work while another step does.
    const fn may_join(&self) -> bool {
        self.may_be_joined() || matches!(self.does, Does::Review)
    }

    /// Whether another step can judge the work while it does: what the required checks say has to be known
    /// before anything else is done with the work.
    const fn may_be_joined(&self) -> bool {
        matches!(self.does, Does::Checks(Judges::Own { .. }))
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
            Does::Answer { instructions, .. } => Some(instructions),
            Does::Approval | Does::Decision { .. } | Does::Checks(_) | Does::Review => None,
        }
    }

    /// What its answer can come to, or the decision of its person; empty where nothing depends on it.
    pub fn outcomes(&self) -> &[StepOutcome] {
        match &self.does {
            Does::Answer { outcomes, .. } | Does::Decision { outcomes, .. } => outcomes,
            Does::Work { .. } | Does::Approval | Does::Checks(_) | Does::Review => &[],
        }
    }

    /// The commands of its own.
    fn commands(&self) -> &[StepCommand] {
        match &self.does {
            Does::Checks(Judges::Own { commands, .. }) => commands,
            Does::Work { .. }
            | Does::Answer { .. }
            | Does::Approval
            | Does::Decision { .. }
            | Does::Checks(Judges::Required)
            | Does::Review => &[],
        }
    }

    /// The patterns of the files that its commands are for; empty where it is for any.
    pub fn when_changed(&self) -> &[PathGlob] {
        match &self.does {
            Does::Checks(Judges::Own { when_changed, .. }) => when_changed,
            Does::Work { .. }
            | Does::Answer { .. }
            | Does::Approval
            | Does::Decision { .. }
            | Does::Checks(Judges::Required)
            | Does::Review => &[],
        }
    }

    /// Whether it has something to judge where the files at these paths are `changed`. A path that is none
    /// of a repository could be any of its files.
    pub fn is_for(&self, changed: &[String]) -> bool {
        let patterns = self.when_changed();
        patterns.is_empty()
            || changed.iter().any(|path| {
                RelPath::parse(path).map_or(true, |path| {
                    patterns.iter().any(|pattern| pattern.is_match(&path))
                })
            })
    }

    /// Refuses what no step says, wherever it stands.
    fn check(&self) -> Result<(), PipelineError> {
        if let Some(attempts) = self.attempts {
            if !self.does.judges() {
                return Err(PipelineError::AttemptsWithoutJudge(self.name.clone()));
            }
            if !(1..=Pipeline::MOST_ATTEMPTS).contains(&attempts) {
                return Err(PipelineError::Attempts(self.name.clone()));
            }
        }
        match &self.does {
            Does::Work {
                instructions: Some(text),
            }
            | Does::Answer {
                instructions: text, ..
            } if text.trim().is_empty()
                || text.chars().count() > Pipeline::LONGEST_INSTRUCTIONS =>
            {
                Err(PipelineError::Instructions(self.name.clone()))
            }
            Does::Answer { outcomes, .. } if !outcomes.is_empty() => {
                let distinct: BTreeSet<_> = outcomes.iter().collect();
                if (2..=Pipeline::MOST_OUTCOMES).contains(&outcomes.len())
                    && distinct.len() == outcomes.len()
                {
                    Ok(())
                } else {
                    Err(PipelineError::Outcomes(self.name.clone()))
                }
            }
            Does::Decision { question, outcomes } => self.check_decision(question, outcomes),
            Does::Checks(Judges::Own {
                commands,
                when_changed,
                ..
            }) => {
                if when_changed.len() > Pipeline::MOST_PATTERNS {
                    return Err(PipelineError::WhenChanged(self.name.clone()));
                }
                self.check_commands(commands)
            }
            Does::Work { .. }
            | Does::Answer { .. }
            | Does::Approval
            | Does::Checks(Judges::Required)
            | Does::Review => Ok(()),
        }
    }

    /// Refuses a decision that a person could not make: each outcome is chosen by its word alone.
    fn check_decision(
        &self,
        question: &str,
        outcomes: &[StepOutcome],
    ) -> Result<(), PipelineError> {
        let breaks_a_line = question.contains(['\u{2028}', '\u{2029}']);
        if breaks_a_line || !is_one_line(question, Pipeline::LONGEST_QUESTION) {
            return Err(PipelineError::Question(self.name.clone()));
        }
        let asked = Questions::decision(&self.name, question, outcomes);
        let is_told_apart =
            |outcome: &StepOutcome| asked.taken_alone(outcome.as_str()) == Some(outcome.as_str());
        if (2..=Question::MOST_CHOICES).contains(&outcomes.len())
            && outcomes.iter().all(is_told_apart)
        {
            Ok(())
        } else {
            Err(PipelineError::DecisionOutcomes(self.name.clone()))
        }
    }

    fn check_commands(&self, commands: &[StepCommand]) -> Result<(), PipelineError> {
        if commands.is_empty() {
            return Err(PipelineError::NoCommands(self.name.clone()));
        }
        let mut names = BTreeSet::new();
        for StepCommand { name, command, .. } in commands {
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    outcomes: Option<Vec<StepOutcome>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    question: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    when_changed: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    attempts: Option<u32>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    beside: bool,
    #[serde(default, skip_serializing_if = "Condition::is_empty")]
    when: Condition,
}

impl From<PipelineStep> for StepFields {
    fn from(step: PipelineStep) -> Self {
        let does = step.does.kind().to_owned();
        let outcomes = step.outcomes();
        let outcomes = (!outcomes.is_empty()).then(|| outcomes.to_vec());
        let patterns = step.when_changed().iter();
        let patterns: Vec<_> = patterns.map(ToString::to_string).collect();
        let fields = Self {
            name: step.name,
            does,
            instructions: None,
            run: None,
            expect: None,
            outcomes,
            question: None,
            when_changed: (!patterns.is_empty()).then_some(patterns),
            attempts: step.attempts,
            beside: step.beside,
            when: step.when,
        };
        match step.does {
            Does::Work { instructions } => Self {
                instructions,
                ..fields
            },
            Does::Answer { instructions, .. } => Self {
                instructions: Some(instructions),
                ..fields
            },
            Does::Decision { question, .. } => Self {
                question: Some(question),
                ..fields
            },
            Does::Checks(Judges::Own {
                commands, expect, ..
            }) => Self {
                run: Some(commands),
                expect: Some(expect),
                ..fields
            },
            Does::Approval | Does::Checks(Judges::Required) | Does::Review => fields,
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
            outcomes,
            question,
            when_changed,
            attempts,
            beside,
            when,
        } = fields;
        if outcomes.is_some() && !matches!(does.as_str(), Does::ANSWER | Does::DECISION) {
            return Err(PipelineError::OutcomesWithoutAnswer(name));
        }
        // An empty list says that there are some, and names none.
        if outcomes.as_ref().is_some_and(Vec::is_empty) && does == Does::ANSWER {
            return Err(PipelineError::Outcomes(name));
        }
        if question.is_some() && does != Does::DECISION {
            return Err(PipelineError::QuestionWithoutDecision(name));
        }
        if when_changed.is_some() && (does != Does::CHECKS || run.is_none()) {
            return Err(PipelineError::WhenChangedWithoutRun(name));
        }
        if when_changed.as_ref().is_some_and(Vec::is_empty) {
            return Err(PipelineError::WhenChanged(name));
        }
        let does = match (does.as_str(), instructions, run, expect) {
            (Does::WORK, instructions, None, None) => Does::Work { instructions },
            (Does::ANSWER, Some(instructions), None, None) => Does::Answer {
                instructions,
                outcomes: outcomes.unwrap_or_default(),
            },
            (Does::APPROVAL, None, None, None) => Does::Approval,
            (Does::DECISION, None, None, None) => Does::Decision {
                question: question.unwrap_or_default(),
                outcomes: outcomes.unwrap_or_default(),
            },
            (Does::CHECKS, None, None, None) => Does::Checks(Judges::Required),
            (Does::CHECKS, None, Some(commands), expect) => Does::Checks(Judges::Own {
                commands,
                expect: expect.unwrap_or_default(),
                when_changed: read_patterns(&name, when_changed.unwrap_or_default())?,
            }),
            (Does::REVIEW, None, None, None) => Does::Review,
            (Does::CHECKS, None, None, Some(_)) => {
                return Err(PipelineError::ExpectWithoutRun(name));
            }
            (Does::CHECKS | Does::REVIEW | Does::DECISION, Some(_), ..) => {
                return Err(PipelineError::InstructionsWithoutWork(name));
            }
            (Does::ANSWER, None, None, None) => {
                return Err(PipelineError::AnswerWithoutInstructions(name));
            }
            (Does::APPROVAL, ..) => return Err(PipelineError::ApprovalSays(name)),
            (Does::WORK | Does::ANSWER | Does::REVIEW | Does::DECISION, ..) => {
                return Err(PipelineError::RunWithoutChecks(name));
            }
            _ => return Err(PipelineError::UnknownKind { step: name, does }),
        };
        Ok(Self {
            name,
            does,
            when,
            attempts,
            beside,
        })
    }
}

/// The `patterns` of the files that `step` is for.
fn read_patterns(
    step: &PipelineName,
    patterns: Vec<String>,
) -> Result<Vec<PathGlob>, PipelineError> {
    let read = |pattern: String| {
        PathGlob::parse(&pattern).map_err(|why| PipelineError::Pattern {
            step: step.clone(),
            pattern,
            why,
        })
    };
    patterns.into_iter().map(read).collect()
}

#[cfg(test)]
#[path = "pipeline_tests.rs"]
mod tests;
