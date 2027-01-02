//! What is compared: the file `comparison.toml`.
//!
//! It names commands that run as the person, and it says what the agents may not see: how each task
//! was solved and what judges it. It lies where no branch can carry it.

use std::collections::BTreeSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use thiserror::Error;
use toml::Table;
use toml::de::{DeTable, Deserializer, ValueDeserializer};

use yw_comparison::{Configuration, Money, Name, Plan, PlanError};
use yw_domain::commit::{CommitSha, CommitShaError};
use yw_domain::item::Title;
use yw_domain::run::copied::CopiedPaths;
use yw_domain::run::pipeline::PipelineName;
use yw_domain::settings::parse_duration;

use super::configured::{ConfigurationFault, ConfiguredRun, Laid, Said};
use crate::settings::{CheckCommand, RunFile, RunSettings, SettingsError};

/// Why nothing is compared by a file.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ComparisonError {
    /// A command around the checks would not run where they do.
    #[error(
        "the shared settings have '{0}' run on an executor, and the work of a comparison is judged on this machine \
         alone. Name a file of settings in which it runs here"
    )]
    Elsewhere(String),
    /// It does not say which rules it is written for.
    #[error(
        "contract is required: 'contract = {}' says which rules the file is written for",
        ComparisonFile::CONTRACT
    )]
    NoContract,
    /// It is written for rules that this yw does not know.
    #[error(
        "it is written for contract {0}, and this yw knows contract {known}",
        known = ComparisonFile::CONTRACT
    )]
    Contract(i64),
    /// It is not the table it should be. The text says in which line, when it is one of them.
    #[error("{0}")]
    Form(String),
    /// It leaves nothing to spend.
    #[error("budget_usd is an amount of dollars above zero")]
    Budget,
    /// Nothing would say whether a task is done.
    #[error(
        "the task `{0}` names no check: tasks.accept.checks holds a name and a command for each thing that \
         says whether it is done"
    )]
    NoCheck(Name),
    /// A check of a task has no name or no command.
    #[error("the task `{0}`: every check has a name and a command")]
    EmptyCheck(Name),
    /// Two checks of a task have one name.
    #[error("the task `{task}`: two checks are called `{check}`")]
    CheckTwice {
        /// The task.
        task: Name,
        /// The name.
        check: String,
    },
    /// The settings that all configurations share are no run settings.
    #[error("the settings that all configurations share: {0}")]
    Shared(SettingsError),
    /// Something is wrong with one configuration.
    #[error("the configuration `{name}`: {fault}")]
    Configuration {
        /// What it is called.
        name: Name,
        /// What is wrong.
        fault: ConfigurationFault,
    },
    /// There is nothing to compare, or too much.
    #[error(transparent)]
    Plan(#[from] PlanError),
}

/// What is compared, how often and for how much.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    /// What the comparison is about, in one line.
    title: Title,
    /// The run settings that all configurations share: the path of a file like `run.toml`, from the
    /// folder of this one.
    settings: Place,
    /// How often each configuration does each task, 10 times at most.
    attempts: u32,
    /// What all attempts together may spend in dollars. An attempt begins only when all it may
    /// spend is left.
    budget_usd: f64,
    /// The ways to do the tasks, 2 to 6. The others are held against the first.
    #[serde(default)]
    configurations: Vec<ConfigurationTable>,
    /// The tasks, 50 at most.
    #[serde(default)]
    tasks: Vec<TaskTable>,
}

/// One of the ways to do the tasks.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigurationTable {
    /// What it is called: 1 to 60 letters, digits, `-`, `_` and `.`, beginning with a letter or a
    /// digit.
    name: Name,
    /// What it says otherwise than the shared settings, by the keys of `[run]`. A table is joined
    /// with the shared one, a value or a list takes the place of the shared one, and another
    /// `implementer` or `reviewer` begins without the options of the shared one.
    #[serde(default)]
    run: Table,
    /// The name of the pipeline that its attempts follow. The usual one of its settings when not
    /// set.
    pipeline: Option<PipelineName>,
    /// A folder whose files, instructions or skills for example, are laid into the tree of its
    /// attempts before they begin. Its path goes from the folder of this file.
    files: Option<Place>,
    /// The tool servers and extensions it uses that may write outside an attempt, each by its name.
    #[serde(default)]
    allow_outside: BTreeSet<String>,
    /// Whether an agent may work in it whose program does not tell what that costs. No budget stops
    /// such an agent, so its settings have to say `tokens`.
    #[serde(default)]
    unpriced: bool,
}

/// A task whose outcome is known.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TaskTable {
    /// What it is called, by the rules for the name of a configuration.
    name: Name,
    /// The commit that the work begins from, by all of its digits.
    at: Whole,
    /// The title of the work item.
    title: Title,
    /// The file with the text of the work item as it was at that time. Its path goes from the
    /// folder of this file.
    text: Place,
    /// A folder with what the team knew at that time. Every attempt finds it in its tree.
    known: Option<Place>,
    /// The commit that solved it, by all of its digits. It proves that the checks can pass. No
    /// agent is told of it.
    solved_by: Option<Whole>,
    /// What says whether it is done. No agent is told of it.
    accept: AcceptTable,
}

/// What says whether a task is done.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AcceptTable {
    /// A folder whose files are laid over the finished work before it is judged, like hidden tests.
    files: Option<Place>,
    /// The files and folders that are judged as they were before the work, whatever the agent made
    /// of them, by their paths from the top of the project. What it added there is taken out. 50 at
    /// most, and no patterns.
    #[serde(default)]
    keep: CopiedPaths,
    /// How long all checks of the task may take together. `10m` when not set.
    #[serde(default)]
    time: Patience,
    /// The commands that judge it. All of them have to pass. One at least.
    #[serde(default)]
    checks: Vec<AcceptCheckTable>,
}

/// A command that judges a task.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AcceptCheckTable {
    /// What a person calls it. No two checks of a task have the same name.
    name: String,
    /// The command, run by `sh` at the top of the tree. The work passes when it exits with status
    /// 0. Status 75 says that something other than the work made it fail.
    command: String,
}

/// A path that says something.
#[derive(Deserialize)]
#[serde(try_from = "String")]
struct Place(PathBuf);

impl Place {
    /// The path, which goes from `folder`.
    fn within(&self, folder: &Path) -> PathBuf {
        folder.join(&self.0)
    }
}

impl TryFrom<String> for Place {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text.trim().is_empty() {
            return Err("a path cannot be empty");
        }
        Ok(Self(text.into()))
    }
}

/// A commit named by all of its digits.
#[derive(Deserialize)]
#[serde(try_from = "String")]
struct Whole(CommitSha);

impl TryFrom<String> for Whole {
    type Error = CommitShaError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        CommitSha::parse_full(&text).map(Self)
    }
}

/// How long something may take.
#[derive(Deserialize)]
#[serde(try_from = "String")]
struct Patience(Duration);

impl Default for Patience {
    fn default() -> Self {
        Self(Duration::from_secs(10 * 60))
    }
}

impl TryFrom<String> for Patience {
    type Error = &'static str;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let time = parse_duration(&text).ok();
        let time = time.and_then(|time| Duration::try_from(time).ok());
        let time = time.filter(|time| !time.is_zero());
        time.map(Self).ok_or("a time is above zero, like 10m")
    }
}

/// A task whose outcome is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KnownTask {
    /// What it is called.
    pub name: Name,
    /// The commit that the work begins from.
    pub at: CommitSha,
    /// The title of the work item.
    pub title: Title,
    /// The file with its text.
    pub text: PathBuf,
    /// The folder with what was known then.
    pub known: Option<PathBuf>,
    /// The commit that solved it.
    pub solved_by: Option<CommitSha>,
    /// What says whether it is done.
    pub accept: Acceptance,
}

/// What says whether a task is done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Acceptance {
    /// The folder whose files are laid over the finished work.
    pub files: Option<PathBuf>,
    /// What is judged as it was before the work.
    pub keep: CopiedPaths,
    /// How long all checks may take together.
    pub time: Duration,
    /// The commands, one at least.
    pub checks: Vec<CheckCommand>,
}

/// The file, whose configurations are laid over the settings they share by [`Self::over`].
pub struct ComparisonFile {
    title: Title,
    settings: PathBuf,
    turns: u32,
    budget: Money,
    configurations: Vec<Said>,
    tasks: Vec<KnownTask>,
}

/// What is compared, with the settings of every configuration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Compared {
    /// What the comparison is about.
    pub title: Title,
    /// What is done, how often and for how much.
    pub plan: Plan,
    /// The run settings that all configurations share.
    pub shared: RunSettings,
    /// The configurations, in the order of the plan.
    pub configurations: Vec<ConfiguredRun>,
    /// The tasks, in the order of the plan.
    pub tasks: Vec<KnownTask>,
}

impl ComparisonFile {
    /// What it is called.
    pub const NAME: &'static str = "comparison.toml";

    /// The rules by which it is written.
    pub const CONTRACT: i64 = 1;

    /// Reads the text of the file that lies in `folder`. The paths that it names go from there.
    ///
    /// # Errors
    /// [`ComparisonError`] naming the first rule broken. That a file is written for other rules
    /// comes before everything else that is wrong with it.
    pub fn parse(text: &str, folder: &Path) -> Result<Self, ComparisonError> {
        let mut file = DeTable::parse(text).map_err(|error| placed(text, None, &error))?;
        let whole = file.span();
        let contract = file.get_mut().remove("contract");
        let contract = contract.and_then(|it| i64::deserialize(ValueDeserializer::from(it)).ok());
        match contract {
            None => return Err(ComparisonError::NoContract),
            Some(Self::CONTRACT) => {}
            Some(other) => return Err(ComparisonError::Contract(other)),
        }
        let file = File::deserialize(Deserializer::from(file))
            .map_err(|error| placed(text, Some(whole), &error))?;
        let budget = yw_run::Money::from_dollars(file.budget_usd);
        if !file.budget_usd.is_finite() || budget.micros() == 0 {
            return Err(ComparisonError::Budget);
        }
        let configurations = file.configurations.into_iter();
        let configurations = configurations.map(|table| table.read(folder));
        let tasks = file.tasks.into_iter().map(|table| table.read(folder));
        Ok(Self {
            title: file.title,
            settings: file.settings.within(folder),
            turns: file.attempts,
            budget: Money::from_micros(budget.micros()),
            configurations: configurations.collect(),
            tasks: tasks.collect::<Result<_, _>>()?,
        })
    }

    /// The path of the run settings that all configurations share.
    pub fn settings(&self) -> &Path {
        &self.settings
    }

    /// What is compared when the `shared` run settings, the text of the file at [`Self::settings`],
    /// are under every configuration.
    ///
    /// # Errors
    /// [`ComparisonError`] naming the first configuration that cannot work so, or what is wrong
    /// with the whole.
    pub fn over(self, shared: &str) -> Result<Compared, ComparisonError> {
        let settings = RunFile::parse(shared)
            .map_err(ComparisonError::Shared)?
            .settings;
        let mut around = settings.prepare.iter().chain(&settings.clean_up);
        if let Some(elsewhere) = around.find(|command| command.on.is_some()) {
            return Err(ComparisonError::Elsewhere(elsewhere.name.clone()));
        }
        let form = |error: toml::de::Error| {
            ComparisonError::Shared(SettingsError::Form(error.message().to_owned()))
        };
        let shared: Shared = toml::from_str(shared).map_err(form)?;
        let laid = self.configurations.into_iter().map(|said| {
            let name = said.name.clone();
            said.over(&shared.run)
                .map_err(|fault| ComparisonError::Configuration { name, fault })
        });
        let laid = laid.collect::<Result<Vec<_>, _>>()?;
        let configurations = laid.iter().map(|one| Configuration {
            name: one.name().clone(),
            limit: one
                .limit()
                .map_or(self.budget, |limit| Money::from_micros(limit.micros())),
        });
        let tasks = self.tasks.iter().map(|task| task.name.clone());
        let plan = Plan::new(
            configurations.collect(),
            tasks.collect(),
            self.turns,
            self.budget,
        )?;
        let unlike = |one: &Laid| laid.first().map(|first| one.unlike(first));
        let differences: Vec<_> = laid
            .iter()
            .map(|one| unlike(one).unwrap_or_default())
            .collect();
        let configurations = laid.into_iter().zip(differences);
        Ok(Compared {
            title: self.title,
            plan,
            shared: settings,
            configurations: configurations
                .map(|(one, unlike)| one.with(unlike))
                .collect(),
            tasks: self.tasks,
        })
    }
}

/// The part of the run settings that a configuration is laid over.
#[derive(Deserialize)]
struct Shared {
    run: Table,
}

impl ConfigurationTable {
    /// What it says, with its paths going from `folder`.
    fn read(self, folder: &Path) -> Said {
        Said {
            name: self.name,
            run: self.run,
            pipeline: self.pipeline,
            files: self.files.map(|files| files.within(folder)),
            allow_outside: self.allow_outside,
            unpriced: self.unpriced,
        }
    }
}

impl From<AcceptCheckTable> for CheckCommand {
    fn from(AcceptCheckTable { name, command }: AcceptCheckTable) -> Self {
        Self {
            name,
            command,
            on: None,
        }
    }
}

impl TaskTable {
    /// The task, with its paths going from `folder`.
    fn read(self, folder: &Path) -> Result<KnownTask, ComparisonError> {
        let Self { name, accept, .. } = self;
        if accept.checks.is_empty() {
            return Err(ComparisonError::NoCheck(name));
        }
        let mut names = BTreeSet::new();
        for check in &accept.checks {
            if check.name.trim().is_empty() || check.command.trim().is_empty() {
                return Err(ComparisonError::EmptyCheck(name));
            }
            if !names.insert(&check.name) {
                let check = check.name.clone();
                return Err(ComparisonError::CheckTwice { task: name, check });
            }
        }
        Ok(KnownTask {
            name,
            at: self.at.0,
            title: self.title,
            text: self.text.within(folder),
            known: self.known.map(|known| known.within(folder)),
            solved_by: self.solved_by.map(|commit| commit.0),
            accept: Acceptance {
                files: accept.files.map(|files| files.within(folder)),
                keep: accept.keep,
                time: accept.time.0,
                checks: accept.checks.into_iter().map(CheckCommand::from).collect(),
            },
        })
    }
}

/// The `error` in a file with this `text`, with the line that it is about. One about the `whole` of
/// it, such as a key that is missing, is in no line.
fn placed(text: &str, whole: Option<Range<usize>>, error: &toml::de::Error) -> ComparisonError {
    let why = error.message();
    let span = error.span().filter(|span| Some(span) != whole.as_ref());
    ComparisonError::Form(span.map_or_else(
        || why.to_owned(),
        |span| {
            let before = text.bytes().take(span.start);
            let line = before.filter(|byte| *byte == b'\n').count() + 1;
            format!("line {line}: {why}")
        },
    ))
}

#[cfg(test)]
#[path = "file_tests.rs"]
mod tests;
