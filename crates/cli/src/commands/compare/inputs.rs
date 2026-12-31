//! What a comparison is made from. Two of them can be held against each other, and one that was
//! broken off can go on, only when that is one and the same.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use yw_comparison::Name;
use yw_run_local::Sum;

use crate::failure::Failure;

/// The rules by which attempts are classed and counted.
pub(super) const RULES: u32 = 1;

/// What stands for the version of a program that does not say it.
pub(super) const UNKNOWN: &str = "unknown";

/// What a comparison is made from. No value of a variable stands in it, only sums.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Inputs {
    /// The text of the file.
    pub(super) file: Sum,
    /// The text of the settings that all configurations share.
    pub(super) shared: Sum,
    /// All tasks together, which are one set by this whatever the configurations are.
    pub(super) set: Sum,
    /// Each task, with the files that belong to it.
    pub(super) tasks: BTreeMap<Name, Sum>,
    /// Each configuration, with its settings, its pipeline and its files.
    pub(super) configurations: BTreeMap<Name, Sum>,
    /// The version of the rules by which attempts are classed and counted.
    pub(super) rules: u32,
    /// The version of yw.
    pub(super) yw: String,
    /// The version of git.
    pub(super) git: String,
    /// The system and its processor.
    pub(super) system: String,
    /// The programs of the agents, each with what it says of its version.
    pub(super) programs: BTreeMap<String, String>,
}

impl Inputs {
    /// What is known not to be as it is in `other`, each in a few words.
    fn unlike(&self, other: &Self) -> Vec<String> {
        let whole = [
            ("the comparison file", self.file != other.file),
            ("the shared run settings", self.shared != other.shared),
            ("the rules of counting", self.rules != other.rules),
            ("the version of yw", self.yw != other.yw),
            ("the version of git", self.git != other.git),
            ("the system", self.system != other.system),
        ];
        let whole = whole.iter().filter(|(_, is_unlike)| *is_unlike);
        let mut unlike: Vec<String> = whole.map(|(what, _)| (*what).to_owned()).collect();
        unlike.extend(named("the task", &self.tasks, &other.tasks));
        let configurations = (&self.configurations, &other.configurations);
        unlike.extend(named(
            "the configuration",
            configurations.0,
            configurations.1,
        ));
        let silent = self.silent();
        let mut programs = self.programs.clone();
        programs.retain(|name, _| !silent.contains(&name));
        let mut others = other.programs.clone();
        others.retain(|name, _| !silent.contains(&name));
        unlike.extend(named("the version of", &programs, &others));
        unlike
    }

    /// The programs that did not say their version.
    fn silent(&self) -> Vec<&String> {
        let silent = self.programs.iter();
        let silent = silent.filter(|(_, version)| *version == UNKNOWN);
        silent.map(|(name, _)| name).collect()
    }
}

/// That nothing a comparison is made from is known to be unlike what it `began` with.
///
/// # Errors
/// A [`Failure`] naming what is.
pub(super) fn unchanged(began: &Inputs, now: &Inputs) -> Result<(), Failure> {
    let unlike = now.unlike(began);
    if unlike.is_empty() {
        return Ok(());
    }
    let message = format!(
        "Something that the comparison is made from has changed since it began: {}. Put that back to go on \
         with it, or compare what there is now by yw compare run.",
        unlike.join(", ")
    );
    Err(Failure::refused("comparison_inputs_changed", message))
}

/// That what a comparison is made from is what it `began` with.
///
/// # Errors
/// As [`unchanged`], and also when that cannot be told of a program.
pub(super) fn same(began: &Inputs, now: &Inputs) -> Result<(), Failure> {
    unchanged(began, now)?;
    whole(now)
}

/// That nothing is missing in what a comparison is made from: every program said its version.
///
/// # Errors
/// A [`Failure`] naming one that did not.
pub(super) fn whole(inputs: &Inputs) -> Result<(), Failure> {
    let Some(program) = inputs.silent().first().copied() else {
        return Ok(());
    };
    let message = format!(
        "{program} did not say its version when it was asked, so nobody can tell whether every attempt has \
         the same one."
    );
    Err(Failure::refused("program_silent", message))
}

/// The names under which `one` and `other` do not hold the same, each after `what` it is.
fn named<K: Ord + ToString, V: PartialEq>(
    what: &str,
    one: &BTreeMap<K, V>,
    other: &BTreeMap<K, V>,
) -> Vec<String> {
    let mut names: Vec<&K> = one.keys().chain(other.keys()).collect();
    names.sort();
    names.dedup();
    names
        .into_iter()
        .filter(|name| one.get(name) != other.get(name))
        .map(|name| format!("{what} {}", name.to_string()))
        .collect()
}

#[cfg(test)]
#[path = "inputs_tests.rs"]
mod tests;
