//! What a comparison is made from. Two of them can be held against each other, and one that was
//! broken off can go on, only when that is one and the same.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use yw_comparison::Name;
use yw_run_local::Sum;

/// The rules by which attempts are classed and counted.
pub(super) const RULES: u32 = 1;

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
    /// What is not as it is in `other`, each in a few words.
    pub(super) fn unlike(&self, other: &Self) -> Vec<String> {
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
        unlike.extend(named("the version of", &self.programs, &other.programs));
        unlike
    }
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
