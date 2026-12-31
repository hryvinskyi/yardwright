//! What is compared, on what, and how often.

use std::collections::BTreeSet;
use std::fmt;
use std::ops::RangeInclusive;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::attempt::Slot;
use crate::money::Money;

/// What a configuration or a task is called.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Name(String);

/// Why a text is no name.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error(
    "a name is 1 to {} of the characters a-z, A-Z, 0-9, `-`, `_` and `.`, and begins with a letter or a digit",
    Name::MAX_CHARS
)]
pub struct NotAName;

impl Name {
    /// How long a name may be.
    pub const MAX_CHARS: usize = 60;

    /// `text` as a name.
    ///
    /// # Errors
    /// [`NotAName`] when it is empty, too long, or holds what a name may not.
    pub fn parse(text: impl Into<String>) -> Result<Self, NotAName> {
        let text = text.into();
        let is_name = text.len() <= Self::MAX_CHARS
            && text.starts_with(|first: char| first.is_ascii_alphanumeric())
            && text
                .bytes()
                .all(|one| one.is_ascii_alphanumeric() || matches!(one, b'-' | b'_' | b'.'));
        if is_name {
            Ok(Self(text))
        } else {
            Err(NotAName)
        }
    }

    /// The name.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for Name {
    type Error = NotAName;

    fn try_from(text: String) -> Result<Self, NotAName> {
        Self::parse(text)
    }
}

impl From<Name> for String {
    fn from(name: Name) -> Self {
        name.0
    }
}

impl fmt::Display for Name {
    fn fmt(&self, to: &mut fmt::Formatter<'_>) -> fmt::Result {
        to.write_str(&self.0)
    }
}

/// One of the ways to do the tasks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Configuration {
    /// What it is called.
    pub name: Name,
    /// What one of its attempts may cost.
    pub limit: Money,
}

/// What is compared, on what, and how often.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    configurations: Vec<Configuration>,
    tasks: Vec<Name>,
    turns: u32,
    budget: Money,
}

/// Why a plan compares nothing, or more than can be looked over.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum PlanError {
    /// One configuration has nothing beside it, and too many make no table.
    #[error(
        "a comparison has {least} to {most} configurations, and this one has {0}",
        least = Plan::CONFIGURATIONS.start(),
        most = Plan::CONFIGURATIONS.end()
    )]
    Configurations(usize),
    /// There is nothing to do, or too much.
    #[error(
        "a comparison has {least} to {most} tasks, and this one has {0}",
        least = Plan::TASKS.start(),
        most = Plan::TASKS.end()
    )]
    Tasks(usize),
    /// A task is never done, or too often.
    #[error(
        "each configuration does a task {least} to {most} times, and not {0}",
        least = Plan::TURNS.start(),
        most = Plan::TURNS.end()
    )]
    Turns(u32),
    /// Two configurations have one name.
    #[error("two configurations are called `{0}`")]
    ConfigurationTwice(Name),
    /// Two tasks have one name.
    #[error("two tasks are called `{0}`")]
    TaskTwice(Name),
    /// Not one attempt could begin.
    #[error("an attempt of `{0}` may cost more than the whole comparison")]
    NoMoneyFor(Name),
}

impl Plan {
    /// How many configurations there may be.
    pub const CONFIGURATIONS: RangeInclusive<usize> = 2..=6;
    /// How many tasks there may be.
    pub const TASKS: RangeInclusive<usize> = 1..=50;
    /// How often a configuration may do one task.
    pub const TURNS: RangeInclusive<u32> = 1..=10;

    /// Each of `tasks` done `turns` times by each of `configurations`, for `budget` at most.
    ///
    /// # Errors
    /// [`PlanError`] for a number that is out of its bounds, a name that stands twice, and a
    /// configuration whose attempt the budget does not reach for.
    pub fn new(
        configurations: Vec<Configuration>,
        tasks: Vec<Name>,
        turns: u32,
        budget: Money,
    ) -> Result<Self, PlanError> {
        if !Self::CONFIGURATIONS.contains(&configurations.len()) {
            return Err(PlanError::Configurations(configurations.len()));
        }
        if !Self::TASKS.contains(&tasks.len()) {
            return Err(PlanError::Tasks(tasks.len()));
        }
        if !Self::TURNS.contains(&turns) {
            return Err(PlanError::Turns(turns));
        }
        if let Some(name) = twice(configurations.iter().map(|one| &one.name)) {
            return Err(PlanError::ConfigurationTwice(name));
        }
        if let Some(name) = twice(tasks.iter()) {
            return Err(PlanError::TaskTwice(name));
        }
        if let Some(one) = configurations.iter().find(|one| one.limit > budget) {
            return Err(PlanError::NoMoneyFor(one.name.clone()));
        }
        Ok(Self {
            configurations,
            tasks,
            turns,
            budget,
        })
    }

    /// The configurations; the others are held against the first.
    pub fn configurations(&self) -> &[Configuration] {
        &self.configurations
    }

    /// The tasks.
    pub fn tasks(&self) -> &[Name] {
        &self.tasks
    }

    /// How often each configuration does each task.
    pub const fn turns(&self) -> u32 {
        self.turns
    }

    /// What all attempts together may cost.
    pub const fn budget(&self) -> Money {
        self.budget
    }

    /// What an attempt of `configuration` may cost, where the plan has it.
    pub(crate) fn limit_of(&self, configuration: &Name) -> Option<Money> {
        self.configurations
            .iter()
            .find(|one| one.name == *configuration)
            .map(|one| one.limit)
    }

    /// Whether the plan asks for the attempt that `slot` names.
    pub(crate) fn has(&self, slot: &Slot) -> bool {
        (1..=self.turns).contains(&slot.turn)
            && self.tasks.contains(&slot.task)
            && self.limit_of(&slot.configuration).is_some()
    }

    /// All attempts in the order in which they are made. The configurations take turns at a task,
    /// so that money that runs out takes from each of them alike, and another one begins each time,
    /// so that none has what another one left warm more often than the rest.
    pub fn slots(&self) -> impl Iterator<Item = Slot> + '_ {
        let rows =
            (1..=self.turns).flat_map(|turn| self.tasks.iter().map(move |task| (turn, task)));
        rows.enumerate().flat_map(move |(row, (turn, task))| {
            let first = row % self.configurations.len();
            let from_first = self.configurations.iter().cycle().skip(first);
            from_first
                .take(self.configurations.len())
                .map(move |configuration| Slot {
                    task: task.clone(),
                    configuration: configuration.name.clone(),
                    turn,
                })
        })
    }
}

fn twice<'a>(mut names: impl Iterator<Item = &'a Name>) -> Option<Name> {
    let mut seen = BTreeSet::new();
    names.find(|name| !seen.insert(*name)).cloned()
}

#[cfg(test)]
#[path = "plan_tests.rs"]
mod tests;
