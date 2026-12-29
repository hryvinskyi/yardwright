//! What a person wants the agents of a machine to be given: as they typed it, and as it holds together.
//!
//! Each list has to be named, also one that stays as it is: a page that knows fewer of them would take the
//! others out of the file.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::bounds;
use super::place::{AgentPlace, RowRefused, ToolsFault, ToolsField, ToolsFieldRefused, ToolsPart};
use super::rows::{FormValue, ShownVariables, ToolServers};
use super::server::{ServerAddress, ServerIs, ServerProgram, ToolServer, ToolServerName};
use super::variable::{AgentVariable, VariableValue};
use crate::run::commands::WantedRow;
use crate::run::setup::RunRole;
use crate::run::typed::made_of;

/// A header as it was typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeaderDraft {
    /// Its name.
    pub name: String,
    /// The variable that holds its value.
    pub variable: String,
}

/// How a server is reached, as it was typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum ServerIsDraft {
    /// A program that is started.
    Program {
        /// The program.
        command: String,
        /// What it is started with.
        arguments: Vec<String>,
    },
    /// An address.
    Address {
        /// The address.
        url: String,
        /// What is sent to it.
        headers: Vec<HeaderDraft>,
    },
}

/// A tool server as it was typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerDraft {
    /// The server it is made of, by its place in the list that was shown, from 0; `None` for a new one.
    pub was: Option<usize>,
    /// What a person calls it.
    pub name: String,
    /// How it is reached.
    pub is: ServerIsDraft,
}

/// A variable of an agent as it was typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VariableDraft {
    /// The variable it is made of, by its place in the list that was shown, from 0; `None` for a new one.
    pub was: Option<usize>,
    /// Its name.
    pub name: String,
    /// What it is to hold.
    pub value: FormValue,
}

/// What an agent is to be given, as it was typed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentToolsDraft {
    /// The agent.
    pub agent: AgentPlace,
    /// All its variables; `None` where they stay as the file has them.
    #[serde(deserialize_with = "Option::deserialize")]
    pub environment: Option<Vec<VariableDraft>>,
    /// The names of all its tool servers; `None` where they stay as the file has them, and for an agent
    /// that reviews.
    #[serde(deserialize_with = "Option::deserialize")]
    pub servers: Option<Vec<String>>,
}

/// The form as it was typed. An agent that is not in it stays as the file has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolsDraft {
    /// All tool servers, in their new order; `None` where they stay as the file has them.
    #[serde(deserialize_with = "Option::deserialize")]
    pub servers: Option<Vec<ServerDraft>>,
    /// The agents.
    pub agents: Vec<AgentToolsDraft>,
}

/// A variable that an agent is to have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedVariable {
    /// Its name.
    pub name: AgentVariable,
    /// What it is to hold.
    pub value: VariableValue,
}

/// What an agent is to be given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedAgentTools {
    /// The agent.
    pub agent: AgentPlace,
    /// All its variables; `None` where they stay as the file has them.
    pub environment: Option<Vec<WantedRow<WantedVariable>>>,
    /// All its tool servers; `None` where they stay as the file has them.
    pub servers: Option<Vec<ToolServerName>>,
}

/// What a person wants the agents to be given. It holds together by itself; what only the file can say is
/// for whoever has it: whether the rows are there that others are made of, whether an agent is there and
/// its program takes this, and whether an agent is given a server that is not there, where either of the
/// two lists stays as the file has it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WantedTools {
    servers: Option<Vec<WantedRow<ToolServer>>>,
    agents: Vec<WantedAgentTools>,
}

impl WantedTools {
    /// All tool servers; `None` where they stay as the file has them.
    pub fn servers(&self) -> Option<&[WantedRow<ToolServer>]> {
        self.servers.as_deref()
    }

    /// The agents, each of them once and in the order they were typed in.
    pub fn agents(&self) -> &[WantedAgentTools] {
        &self.agents
    }
}

impl ServerDraft {
    fn parse(&self) -> Result<ToolServer, RowRefused> {
        let name = ToolServerName::parse(&self.name);
        let name = name.map_err(|why| ToolsField::Name.refused(why))?;
        let is = match &self.is {
            ServerIsDraft::Program { command, arguments } => {
                ServerIs::Program(ServerProgram::parse(command.clone(), arguments.clone())?)
            }
            ServerIsDraft::Address { url, headers } => {
                let headers = headers.iter();
                let headers = headers.map(|header| (header.name.clone(), header.variable.clone()));
                ServerIs::Address(ServerAddress::parse(url.clone(), headers.collect())?)
            }
        };
        Ok(ToolServer { name, is })
    }
}

fn servers(rows: &[ServerDraft]) -> Result<Vec<WantedRow<ToolServer>>, ToolsFieldRefused> {
    const PART: ToolsPart = ToolsPart::Servers;
    let servers = rows.iter().enumerate();
    let servers = servers.map(|(row, server)| server.parse().map_err(|why| why.of(PART, row)));
    let servers = ToolServers::parse(servers.collect::<Result<_, _>>()?)?;
    made_of(
        rows.iter().map(|row| row.was),
        servers.all().iter().cloned(),
    )
    .map_err(|row| ToolsField::Was.refused(ToolsFault::Was).of(PART, row))
}

fn environment(rows: &[VariableDraft]) -> Result<Vec<WantedRow<WantedVariable>>, RowRefused> {
    let variables = rows.iter().enumerate().map(|(at, row)| {
        let name = AgentVariable::parse(&row.name);
        let name = name.map_err(|why| ToolsField::Variable.refused_at(at, why))?;
        let value = row.value.parse();
        let value = value.map_err(|why| ToolsField::Value.refused_at(at, why))?;
        Ok((name, value))
    });
    let variables = variables.collect::<Result<Vec<_>, _>>()?;
    ShownVariables::parse(variables.clone())?;
    let variables = variables.into_iter();
    let variables = variables.map(|(name, value)| WantedVariable { name, value });
    made_of(rows.iter().map(|row| row.was), variables)
        .map_err(|at| ToolsField::Was.refused_at(at, ToolsFault::Was))
}

impl AgentToolsDraft {
    /// What it describes, where the servers `there` are all there will be; `None` where only the file says
    /// which those are.
    fn parse(
        &self,
        there: Option<&BTreeSet<&ToolServerName>>,
    ) -> Result<WantedAgentTools, RowRefused> {
        let environment = self.environment.as_deref().map(environment).transpose()?;
        let servers = self.servers.as_deref().map(|names| self.gets(names, there));
        Ok(WantedAgentTools {
            agent: self.agent.clone(),
            environment,
            servers: servers.transpose()?,
        })
    }

    fn gets(
        &self,
        names: &[String],
        there: Option<&BTreeSet<&ToolServerName>>,
    ) -> Result<Vec<ToolServerName>, RowRefused> {
        match self.agent.role {
            RunRole::Implementer => {}
            RunRole::Reviewer => {
                return Err(ToolsField::Server.refused(ToolsFault::NotForReviewer));
            }
        }
        let mut before = BTreeSet::new();
        let names = names.iter().enumerate().map(|(at, name)| {
            let refused = |why| ToolsField::Server.refused_at(at, why);
            let name = ToolServerName::parse(name).map_err(refused)?;
            if there.is_some_and(|there| !there.contains(&name)) {
                Err(refused(ToolsFault::NoServer))
            } else if !before.insert(name.clone()) {
                Err(refused(ToolsFault::Twice))
            } else {
                Ok(name)
            }
        });
        names.collect()
    }
}

impl ToolsDraft {
    /// What it describes, when it was `bytes` long as JSON.
    ///
    /// # Errors
    /// [`ToolsFieldRefused`] for the first thing that cannot be so on any machine.
    pub fn parse(&self, bytes: usize) -> Result<WantedTools, ToolsFieldRefused> {
        const PART: ToolsPart = ToolsPart::Agents;
        if bytes > bounds::MAX_BYTES {
            let whole = ToolsFieldRefused::whole(ToolsPart::Form, None, ToolsFault::Large);
            return Err(whole);
        }
        let servers = self.servers.as_deref().map(servers).transpose()?;
        let there: Option<BTreeSet<_>> = servers
            .as_ref()
            .map(|servers| servers.iter().map(|server| &server.is.name).collect());
        let mut before = BTreeSet::new();
        let agents = self.agents.iter().enumerate().map(|(row, agent)| {
            if !before.insert(&agent.agent) {
                let twice = ToolsFieldRefused::whole(PART, Some(row), ToolsFault::Twice);
                return Err(twice);
            }
            agent.parse(there.as_ref()).map_err(|why| why.of(PART, row))
        });
        let agents = agents.collect::<Result<_, _>>()?;
        Ok(WantedTools { servers, agents })
    }
}
