//! How one configuration of a comparison does its tasks.

use std::collections::BTreeSet;
use std::path::PathBuf;

use thiserror::Error;
use toml::Table;

use yw_comparison::Name;
use yw_domain::run::pipeline::PipelineName;
use yw_run::{AgentKind, Does, Money, Pipeline};

use super::overlay::{differing, laid_over};
use super::sums::Sum;
use crate::settings::{ProjectCheck, RunFile, RunSettings, SettingsError};

/// Why nothing is compared with a configuration.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConfigurationFault {
    /// No run could work by its settings.
    #[error(transparent)]
    Settings(#[from] SettingsError),
    /// Something it uses works beside its agent, by no limit of the agent's own.
    #[error(
        "it uses the {what} '{name}', which can write outside the attempt. Name it in allow_outside when it may"
    )]
    Outside {
        /// What it is.
        what: &'static str,
        /// What it is called.
        name: String,
    },
    /// The budget holds nothing back where no price is told.
    #[error(
        "{program} does not tell what its work costs, so no budget stops it. Set unpriced = true, and tokens \
         in its run settings, when it may work all the same"
    )]
    NoPrice {
        /// The program.
        program: &'static str,
    },
    /// A model of one program means nothing to the next, and nobody says whose these are.
    #[error(
        "it names its {role}, and the shared settings have {role}_profile without a word of the program \
         that it is for. Name the {role} there too"
    )]
    Whose {
        /// The role that the program has.
        role: &'static str,
    },
    /// Nothing could be judged.
    #[error("its pipeline {0} changes no code, so there is nothing to compare")]
    NoWork(PipelineName),
    /// Nobody is there to approve.
    #[error("its pipeline {0} waits for a person to approve, and an attempt has none")]
    Approval(PipelineName),
    /// Nobody is there to decide.
    #[error("its pipeline {0} waits for a person to decide, and an attempt has none")]
    Decision(PipelineName),
}

/// Where a configuration is not like the one that the others are held against.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Difference(String);

impl Difference {
    /// The keys that say who does the work, and by which words.
    const OF_THE_AGENTS: [&'static str; 6] = [
        "files",
        "pipeline",
        "run.implementer",
        "run.implementer_profile",
        "run.reviewer",
        "run.reviewer_profile",
    ];

    /// The key, by its whole name.
    pub fn key(&self) -> &str {
        &self.0
    }

    /// Whether the attempts work under other conditions by it: another limit or other checks, say,
    /// and not another agent or other instructions.
    pub fn is_a_condition(&self) -> bool {
        !Self::OF_THE_AGENTS.iter().any(|of_the_agents| {
            let rest = self.0.strip_prefix(of_the_agents);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
    }
}

/// What the file says of a configuration. It is not to be printed: a variable of its settings can
/// hold a password.
pub(super) struct Said {
    pub(super) name: Name,
    pub(super) run: Table,
    pub(super) pipeline: Option<PipelineName>,
    pub(super) files: Option<PathBuf>,
    pub(super) allow_outside: BTreeSet<String>,
    pub(super) unpriced: bool,
}

/// A configuration whose settings are read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfiguredRun {
    /// What it is called.
    pub name: Name,
    /// How its attempts work.
    pub run: RunFile,
    /// The pipeline that they follow.
    pub pipeline: PipelineName,
    /// The folder with the instructions that only its attempts find in their tree.
    pub files: Option<PathBuf>,
    /// What it uses that can write outside an attempt, each by its name.
    pub outside: BTreeSet<String>,
    /// Where it is not like the first.
    pub differences: BTreeSet<Difference>,
    /// Whether its agents may work without telling what it costs.
    unpriced: bool,
    /// The sum of its settings, which can hold a password.
    settings: Sum,
}

impl ConfiguredRun {
    /// The digits of the sum of its settings.
    pub(super) fn settings_sum(&self) -> &str {
        self.settings.as_str()
    }

    /// The names of those of its `programs` that do not tell what their work costs.
    ///
    /// # Errors
    /// [`ConfigurationFault::NoPrice`] when there is one, and the file does not say that it may
    /// work so or sets no limit for its tokens.
    pub fn without_price(
        &self,
        programs: [&dyn AgentKind; 2],
    ) -> Result<BTreeSet<&'static str>, ConfigurationFault> {
        let silent = programs.iter().filter(|program| !program.tells_cost());
        let silent: BTreeSet<&'static str> = silent.map(|program| program.name()).collect();
        let is_agreed = self.unpriced && self.run.settings.limits.tokens().is_some();
        match silent.first() {
            Some(program) if !is_agreed => Err(ConfigurationFault::NoPrice { program }),
            Some(_) | None => Ok(silent),
        }
    }

    /// Whether its attempts can follow `pipeline`, with nobody there and with their work to be
    /// judged.
    ///
    /// # Errors
    /// [`ConfigurationFault`] when they cannot.
    pub fn follows(&self, pipeline: &Pipeline) -> Result<(), ConfigurationFault> {
        if !pipeline.has_work() {
            return Err(ConfigurationFault::NoWork(pipeline.name().clone()));
        }
        let waits = pipeline.steps().iter().find_map(|step| match step.does {
            Does::Approval => Some(ConfigurationFault::Approval(pipeline.name().clone())),
            Does::Decision { .. } => Some(ConfigurationFault::Decision(pipeline.name().clone())),
            Does::Work { .. } | Does::Answer { .. } | Does::Checks(_) | Does::Review => None,
        });
        waits.map_or(Ok(()), Err)
    }
}

/// A configuration laid over the settings that all share, and not yet held against the first.
pub(super) struct Laid {
    said: Said,
    run: RunFile,
    pipeline: PipelineName,
    outside: BTreeSet<String>,
    table: Table,
    sum: Sum,
}

impl Said {
    /// It, laid over the `[run]` table that all configurations share.
    pub(super) fn over(self, shared: &Table) -> Result<Laid, ConfigurationFault> {
        let shared = without_replaced(shared.clone(), &self.run)?;
        let table = laid_over(shared, self.run.clone());
        let whole = Table::from_iter([("run".to_owned(), table.clone().into())]);
        let text =
            toml::to_string(&whole).map_err(|error| SettingsError::Form(error.to_string()))?;
        let run = RunFile::parse(&text)?;
        let pipeline = match &self.pipeline {
            Some(named) => named.clone(),
            None => run.pipelines().map_err(Clone::clone)?.otherwise().clone(),
        };
        let outside = outside(&run.settings, &self.allow_outside)?;
        Ok(Laid {
            said: self,
            run,
            pipeline,
            outside,
            table,
            sum: Sum::of([text]),
        })
    }
}

impl Laid {
    /// What one of its attempts may cost; none where nothing limits it.
    pub(super) const fn limit(&self) -> Option<Money> {
        self.run.settings.limits.budget()
    }

    /// Its name.
    pub(super) const fn name(&self) -> &Name {
        &self.said.name
    }

    /// Where it is not like the `first`.
    pub(super) fn unlike(&self, first: &Self) -> BTreeSet<Difference> {
        let mut unlike = differing("run", &first.table, &self.table);
        if self.pipeline != first.pipeline {
            unlike.insert("pipeline".to_owned());
        }
        if self.said.files != first.said.files {
            unlike.insert("files".to_owned());
        }
        unlike.into_iter().map(Difference).collect()
    }

    /// It, with where it is not like the first.
    pub(super) fn with(self, differences: BTreeSet<Difference>) -> ConfiguredRun {
        ConfiguredRun {
            name: self.said.name,
            run: self.run,
            pipeline: self.pipeline,
            files: self.said.files,
            outside: self.outside,
            differences,
            unpriced: self.said.unpriced,
            settings: self.sum,
        }
    }
}

/// The `shared` table without the options of a role whose program `over` replaces: a model of one
/// program means nothing to the next.
fn without_replaced(mut shared: Table, over: &Table) -> Result<Table, ConfigurationFault> {
    for role in ["implementer", "reviewer"] {
        let Some(named) = over.get(role) else {
            continue;
        };
        let profile = format!("{role}_profile");
        match shared.get(role) {
            Some(program) if program == named => {}
            Some(_) => drop(shared.remove(&profile)),
            None if shared.contains_key(&profile) => {
                return Err(ConfigurationFault::Whose { role });
            }
            None => {}
        }
    }
    Ok(shared)
}

/// What the attempts of a configuration use that works beside its agent, all of which has to be
/// `allowed`.
fn outside(
    settings: &RunSettings,
    allowed: &BTreeSet<String>,
) -> Result<BTreeSet<String>, ConfigurationFault> {
    let servers = settings.implementer_profile.tool_servers.iter();
    let servers = servers.map(|server| ("tool server", server.name.to_string()));
    let judging = settings.checks.iter().filter_map(ProjectCheck::extension);
    let lending = settings.executors.iter().map(|one| &one.extension);
    let extensions = judging.map(|check| &check.extension).chain(lending);
    let extensions = extensions.map(|id| ("extension", id.to_string()));
    let mut outside = BTreeSet::new();
    for (what, name) in servers.chain(extensions) {
        if !allowed.contains(&name) {
            return Err(ConfigurationFault::Outside { what, name });
        }
        outside.insert(name);
    }
    Ok(outside)
}

#[cfg(test)]
#[path = "configured_tests.rs"]
mod tests;
