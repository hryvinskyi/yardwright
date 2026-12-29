//! Which runs a change of the agents' variables stands in the way of, and when it is made all the same.
//! Another value, a new variable and any change of the tool servers stand in nobody's way: a run takes the
//! value that there is when it goes on, and keeps the servers it began with.

use std::collections::{BTreeMap, BTreeSet};

use super::place::AgentPlace;
use super::variable::AgentVariable;
use crate::run::RunKey;
use crate::run::commands::{RunsInTheWay, WhyInTheWay};

/// The names of the variables of agents.
pub type AgentVariables = BTreeMap<AgentPlace, BTreeSet<AgentVariable>>;

/// What a change does to the variables of the agents that a file names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VariablesChange {
    /// Those that there were.
    pub before: AgentVariables,
    /// Those that there are after it. An agent that is not named any more has none.
    pub after: AgentVariables,
}

impl VariablesChange {
    /// Whether the change is made beside the unfinished `runs`, each with the variables its agents began
    /// with, asked for by a person who takes it that the ones they name in `despite` are in its way: the
    /// runs that are and were named.
    ///
    /// # Errors
    /// Every run in the way, when one of them was not named.
    pub fn made_despite(
        &self,
        runs: &BTreeMap<RunKey, AgentVariables>,
        despite: &BTreeSet<RunKey>,
    ) -> Result<BTreeSet<RunKey>, RunsInTheWay> {
        let in_the_way = runs
            .iter()
            .filter(|(_, held)| self.takes_one_of(held))
            .map(|(run, _)| (run.clone(), WhyInTheWay::HoldsVariable));
        RunsInTheWay::unless_named(in_the_way.collect(), despite)
    }

    /// Whether an agent that holds these loses one by the change.
    fn takes_one_of(&self, held: &AgentVariables) -> bool {
        held.iter().any(|(agent, names)| {
            let has = |variables: &AgentVariables, name| {
                let names = variables.get(agent);
                names.is_some_and(|names| names.contains(name))
            };
            names
                .iter()
                .any(|name| has(&self.before, name) && !has(&self.after, name))
        })
    }
}
