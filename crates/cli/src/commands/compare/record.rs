//! What is written down of a comparison. It names variables and never says what one holds.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_comparison::{Attempt, Configuration, Fitness, Money, Name, Plan, PlanError};
use yw_domain::commit::CommitSha;
use yw_domain::item::Title;
use yw_run_local::Stage;

use super::inputs::Inputs;
use super::journal::Key;
use super::reading::{Prepared, Way};

/// The version of the records that this yw writes.
pub(super) const VERSION: u32 = 1;

/// A comparison that was begun.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Begun {
    /// By which rules it is written.
    pub(super) version: u32,
    /// What it is known by.
    pub(super) key: Key,
    /// What it is about.
    pub(super) title: Title,
    /// Its file.
    pub(super) file: PathBuf,
    /// The checkout whose repository holds its tasks.
    pub(super) checkout: PathBuf,
    /// When it was begun.
    #[serde(with = "time::serde::rfc3339")]
    pub(super) began_at: OffsetDateTime,
    /// The configurations, the first of which the others are held against.
    pub(super) configurations: Vec<Compared>,
    /// The tasks.
    pub(super) tasks: Vec<Name>,
    /// How often each configuration does each task.
    pub(super) turns: u32,
    /// What all attempts together may cost, in millionths of a dollar.
    pub(super) budget: Money,
    /// What it is made from.
    pub(super) inputs: Inputs,
}

/// A configuration that is compared.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Compared {
    /// What it is called.
    pub(super) name: Name,
    /// What one of its attempts may cost, in millionths of a dollar.
    pub(super) limit: Money,
    /// The keys by which it has other agents or other instructions than the first.
    pub(super) differences: Vec<String>,
    /// The keys by which its attempts work under other conditions than those of the first.
    pub(super) conditions: Vec<String>,
    /// What it uses that can write outside an attempt.
    pub(super) outside: BTreeSet<String>,
    /// Its programs that do not tell what their work costs.
    pub(super) unpriced: BTreeSet<String>,
    /// The variables that its agents and commands are given, by their names.
    pub(super) variables: BTreeSet<String>,
    /// Its commands before a push, which no attempt runs.
    pub(super) not_run: Vec<String>,
}

/// What was found of the tasks before anything was spent on them.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct LookedAt {
    /// By which rules it is written.
    pub(super) version: u32,
    /// Each task.
    pub(super) tasks: BTreeMap<Name, Fitness>,
}

/// An attempt that was begun.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Made {
    /// By which rules it is written.
    pub(super) version: u32,
    /// Which one it is, and how it ended.
    #[serde(flatten)]
    pub(super) attempt: Attempt,
    /// When it was begun.
    #[serde(with = "time::serde::rfc3339")]
    pub(super) began_at: OffsetDateTime,
    /// The commit that its work went on from.
    pub(super) before: Option<CommitSha>,
    /// The commit that its work ended at.
    pub(super) done: Option<CommitSha>,
    /// The last thing that was done in it.
    pub(super) last: Option<Stage>,
    /// The files that it changed and that were judged as they were before.
    pub(super) put_back: Vec<String>,
    /// What went wrong after the work, and what did not go away.
    pub(super) left: Vec<String>,
}

impl Begun {
    /// `prepared`, begun now under the name `key`.
    pub(super) fn now(key: Key, prepared: &Prepared, inputs: Inputs) -> Self {
        let plan = &prepared.plan;
        let configurations = plan.configurations().iter().zip(&prepared.ways);
        Self {
            version: VERSION,
            key,
            title: prepared.title.clone(),
            file: prepared.file.clone(),
            checkout: prepared.checkout.clone(),
            began_at: OffsetDateTime::now_utc(),
            configurations: configurations
                .map(|(planned, way)| Compared::of(planned, way))
                .collect(),
            tasks: plan.tasks().to_vec(),
            turns: plan.turns(),
            budget: plan.budget(),
            inputs,
        }
    }

    /// What it does.
    ///
    /// # Errors
    /// [`PlanError`] when no yw would have written it so.
    pub(super) fn plan(&self) -> Result<Plan, PlanError> {
        let configurations = self.configurations.iter().map(|one| Configuration {
            name: one.name.clone(),
            limit: one.limit,
        });
        let tasks = self.tasks.clone();
        Plan::new(configurations.collect(), tasks, self.turns, self.budget)
    }
}

impl Compared {
    /// `way`, as it is `planned`.
    pub(super) fn of(planned: &Configuration, way: &Way) -> Self {
        let differences = way.configured.differences.iter();
        let (conditions, differences): (Vec<_>, Vec<_>) =
            differences.partition(|difference| difference.is_a_condition());
        let keys = |of: Vec<&yw_run_local::Difference>| {
            of.into_iter().map(|one| one.key().to_owned()).collect()
        };
        let not_run = way.settings.before_push.iter();
        Self {
            name: planned.name.clone(),
            limit: planned.limit,
            differences: keys(differences),
            conditions: keys(conditions),
            outside: way.configured.outside.clone(),
            unpriced: way.unpriced.iter().map(ToString::to_string).collect(),
            variables: way.variables(),
            not_run: not_run.map(|command| command.name.clone()).collect(),
        }
    }
}
