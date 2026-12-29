//! Which runs a change of what agents are given stands in the way of, and when it is made all the same.
//! A run whose yw reads the file goes on with the variables and the servers it began with, and takes the
//! values that there are then. So it needs its variables to be there still, one that a server is sent in a
//! header to hold something, and the server of such a header to be at the address where the file has it.
//! Any other value, a new variable and any other change of the servers stand in the way of no such run.

use std::collections::{BTreeMap, BTreeSet};

use super::place::AgentPlace;
use super::server::ToolServer;
use super::variable::AgentVariable;
use crate::run::RunKey;
use crate::run::commands::{RunsInTheWay, WhyInTheWay};

/// The names of the variables of agents, by the profile of a run and the role in it: a role that the profile
/// leaves has those of the usual agent, under the name of the profile. So a run asks for them, whichever
/// table of the file names the agent.
pub type AgentVariables = BTreeMap<AgentPlace, BTreeSet<AgentVariable>>;

/// What a file has for the agents of runs that go on by it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FileGives {
    /// Their variables. The agents of a profile that is not there have none.
    pub variables: AgentVariables,
    /// Those of them that are not empty.
    pub filled: AgentVariables,
    /// The tool servers, whoever is given them.
    pub servers: Vec<ToolServer>,
}

/// What an agent of a run began with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeldByAgent {
    /// Its variables.
    pub variables: BTreeSet<AgentVariable>,
    /// Its tool servers.
    pub servers: Vec<ToolServer>,
}

impl HeldByAgent {
    /// Whether one of its servers is sent what the variable `name` holds.
    fn sends(&self, name: &AgentVariable) -> bool {
        let mut headers = self.servers.iter().flat_map(ToolServer::headers);
        headers.any(|header| header.variable().as_str() == name.as_str())
    }
}

/// What the agents of a run began with, named as in [`AgentVariables`].
pub type HeldByRun = BTreeMap<AgentPlace, HeldByAgent>;

/// What a change does to what the agents of runs find in a file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GivenChange {
    /// What there was.
    pub before: FileGives,
    /// What there is after it.
    pub after: FileGives,
}

impl GivenChange {
    /// Whether the change is made beside the unfinished `runs`, each with what its agents began with, asked
    /// for by a person who takes it that the ones they name in `despite` are in its way: the runs that are
    /// and were named.
    ///
    /// # Errors
    /// Every run in the way, when one of them was not named.
    pub fn made_despite(
        &self,
        runs: &BTreeMap<RunKey, HeldByRun>,
        despite: &BTreeSet<RunKey>,
    ) -> Result<BTreeSet<RunKey>, RunsInTheWay> {
        RunsInTheWay::unless_named(self.in_the_way(runs), despite)
    }

    /// Those of the `runs` in its way.
    fn in_the_way(&self, runs: &BTreeMap<RunKey, HeldByRun>) -> BTreeMap<RunKey, WhyInTheWay> {
        let runs = runs.iter();
        runs.filter_map(|(run, held)| Some((run.clone(), self.why(held)?)))
            .collect()
    }

    /// Why it is in the way of a run that holds this. Of two reasons it is the variable.
    fn why(&self, held: &HeldByRun) -> Option<WhyInTheWay> {
        if held
            .iter()
            .any(|(agent, held)| self.takes_a_variable(agent, held))
        {
            Some(WhyInTheWay::HoldsVariable)
        } else if held.values().any(|held| self.takes_a_server(held)) {
            Some(WhyInTheWay::HoldsServer)
        } else {
            None
        }
    }

    /// Whether the `agent` that holds this loses a variable by the change, or what one holds that it sends
    /// in a header.
    fn takes_a_variable(&self, agent: &AgentPlace, held: &HeldByAgent) -> bool {
        let has = |file: &AgentVariables, name| {
            let names = file.get(agent);
            names.is_some_and(|names| names.contains(name))
        };
        let (before, after) = (&self.before, &self.after);
        let mut names = held.variables.iter();
        names.any(|name| {
            has(&before.variables, name) && !has(&after.variables, name)
                || held.sends(name) && has(&before.filled, name) && !has(&after.filled, name)
        })
    }

    /// Whether the change takes away the address of a server that the agent sends a header.
    fn takes_a_server(&self, held: &HeldByAgent) -> bool {
        let mut servers = held.servers.iter();
        servers.any(|server| {
            server.keeps_its_address_in(&self.before.servers)
                && !server.keeps_its_address_in(&self.after.servers)
        })
    }
}

/// The runs of a repository that are not over, by what a change of what agents are given asks of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UnfinishedAgents {
    /// What the agents of each began with. A run of which nothing written says that is not here.
    pub holding: BTreeMap<RunKey, HeldByRun>,
    /// Those that a `yw` leads which knows neither variables nor tool servers of agents.
    pub led_by_an_older_yw: BTreeSet<RunKey>,
}

/// What a change does to all that agents are given.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolsChange {
    /// To what they find in the file.
    pub given: GivenChange,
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
        let mut in_the_way = self.given.in_the_way(&runs.holding);
        if self.has_first_key {
            // They do not even read the file, so that is what is said of them, whatever they hold.
            let unread = runs.led_by_an_older_yw.iter();
            in_the_way.extend(unread.map(|run| (run.clone(), WhyInTheWay::LedByAnOlderYw)));
        }
        RunsInTheWay::unless_named(in_the_way, despite)
    }
}
