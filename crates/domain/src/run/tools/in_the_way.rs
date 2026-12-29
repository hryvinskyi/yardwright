//! Which runs a change of what agents are given stands in the way of, and when it is made all the same.
//! Another value, a new variable and any change of the tool servers stand in the way of no run whose yw
//! reads them: it takes the value that there is when it goes on, and keeps the servers it began with.

use std::collections::{BTreeMap, BTreeSet};

use super::place::AgentPlace;
use super::variable::AgentVariable;
use crate::run::RunKey;
use crate::run::commands::{RunsInTheWay, WhyInTheWay};

/// The names of the variables of agents, by the profile of a run and the role in it: a role that the profile
/// leaves has those of the usual agent, under the name of the profile. So a run asks for them, whichever
/// table of the file names the agent.
pub type AgentVariables = BTreeMap<AgentPlace, BTreeSet<AgentVariable>>;

/// What a change does to the variables of the agents that runs by a file have.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VariablesChange {
    /// Those that there were.
    pub before: AgentVariables,
    /// Those that there are after it. The agents of a profile that is gone have none.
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
        RunsInTheWay::unless_named(self.in_the_way(runs), despite)
    }

    /// Those of the `runs` in its way.
    fn in_the_way(&self, runs: &BTreeMap<RunKey, AgentVariables>) -> BTreeMap<RunKey, WhyInTheWay> {
        let holding = runs.iter().filter(|(_, held)| self.takes_one_of(held));
        holding
            .map(|(run, _)| (run.clone(), WhyInTheWay::HoldsVariable))
            .collect()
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

/// The runs of a repository that are not over, by what a change of what agents are given asks of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnfinishedAgents {
    /// The variables that the agents of each began with. A run of which nothing written says that is not
    /// here.
    pub holding: BTreeMap<RunKey, AgentVariables>,
    /// Those that a `yw` leads which knows neither variables nor tool servers of agents.
    pub led_by_an_older_yw: BTreeSet<RunKey>,
}

/// What a change does to all that agents are given.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolsChange {
    /// To their variables.
    pub variables: VariablesChange,
    /// Whether the file has a key of variables or of tool servers after it, and had none of either before.
    /// One and the same yw came to know both, so a file with one of them is not read less for the other.
    pub has_first_key: bool,
}

impl ToolsChange {
    /// Whether the change is made beside these `runs`, asked for by a person who takes it that the ones
    /// they name in `despite` are in its way: the runs that are and were named.
    ///
    /// # Errors
    /// Every run in the way, when one of them was not named.
    pub fn made_despite(
        &self,
        runs: &UnfinishedAgents,
        despite: &BTreeSet<RunKey>,
    ) -> Result<BTreeSet<RunKey>, RunsInTheWay> {
        let mut in_the_way = self.variables.in_the_way(&runs.holding);
        if self.has_first_key {
            // They do not even read the file, so that is what is said of them, whatever they hold.
            let unread = runs.led_by_an_older_yw.iter();
            in_the_way.extend(unread.map(|run| (run.clone(), WhyInTheWay::LedByAnOlderYw)));
        }
        RunsInTheWay::unless_named(in_the_way, despite)
    }
}
