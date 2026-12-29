//! What the file gives agents beside their work: environment variables, and tool servers.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use thiserror::Error;

use yw_domain::run::setup::RunRole;
use yw_domain::run::tools::{
    AgentVariable, ServerAddress, ServerIs, ServerProgram, ToolServer, ToolServerName, ToolsFault,
    ToolsField, VariableValue,
};

/// Why agents cannot be given what the file says. What a variable was to hold is never in it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ToolsError {
    /// The variables of an agent are no table.
    #[error("{agent}: environment is a table of variables, like {{ LOG_LEVEL = \"debug\" }}")]
    NoTable {
        /// The table of the agent.
        agent: String,
    },
    /// A variable that no agent can be given.
    #[error("{agent}: the variable '{variable}' of environment cannot be set: {why}")]
    Variable {
        /// The table of the agent.
        agent: String,
        /// The name.
        variable: String,
        /// The rule for one.
        why: ToolsFault,
    },
    /// A variable is to hold a number, a list or something else that is no text.
    #[error("{agent}: the value of the variable '{variable}' of environment is no text in quotes")]
    NoText {
        /// The table of the agent.
        agent: String,
        /// The variable.
        variable: AgentVariable,
    },
    /// A variable cannot hold the text.
    #[error("{agent}: the value of the variable '{variable}' of environment cannot be used: {why}")]
    Value {
        /// The table of the agent.
        agent: String,
        /// The variable.
        variable: AgentVariable,
        /// The rule for a value.
        why: ToolsFault,
    },
    /// An agent cannot be given a server of this name.
    #[error("{agent}: tool_servers names '{server}': {why}")]
    Given {
        /// The table of the agent.
        agent: String,
        /// The name.
        server: String,
        /// Why not.
        why: ToolsFault,
    },
    /// An agent that reviews is to be given servers.
    #[error("{agent}: tool_servers: {}", ToolsFault::NotForReviewer)]
    Reviewer {
        /// The table of the agent.
        agent: String,
    },
    /// A server has a name that none may have.
    #[error("run.tool_servers: '{name}' is no name: {why}")]
    ServerName {
        /// What it is called.
        name: String,
        /// The rule for a name.
        why: ToolsFault,
    },
    /// Two servers have one name.
    #[error("run.tool_servers: two servers are named '{0}'")]
    SameServer(ToolServerName),
    /// A server is to be reached in two ways, or in none.
    #[error("run.tool_servers: the server '{0}' has either a command or a url, and not both")]
    HowReached(ToolServerName),
    /// An address has arguments.
    #[error("run.tool_servers: the server '{0}' has arguments, which go with a command")]
    Arguments(ToolServerName),
    /// A program has headers.
    #[error("run.tool_servers: the server '{0}' has headers, which go with a url")]
    Headers(ToolServerName),
    /// A server is described in a way it cannot be.
    #[error("run.tool_servers: {part} of the server '{server}': {why}")]
    Server {
        /// The server.
        server: ToolServerName,
        /// What of it cannot be so.
        part: String,
        /// Why not.
        why: ToolsFault,
    },
}

/// The environment variables that the file gives an agent, with what they hold. A value can be a
/// password: this is not serialized, and what is printed of it hides the values.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentEnvironment(BTreeMap<AgentVariable, VariableValue>);

impl AgentEnvironment {
    /// What the table `agent` says of the variables of its agent.
    ///
    /// # Errors
    /// [`ToolsError`] naming the table and the variable, and never what it was to hold.
    pub(super) fn read(agent: &str, said: Option<toml::Value>) -> Result<Self, ToolsError> {
        let variables = match said {
            None => return Ok(Self::default()),
            Some(toml::Value::Table(variables)) => variables,
            Some(_) => {
                let agent = agent.to_owned();
                return Err(ToolsError::NoTable { agent });
            }
        };
        let variables = variables.into_iter().map(|(name, value)| {
            let agent = || agent.to_owned();
            let variable = match AgentVariable::parse(&name) {
                Ok(variable) => variable,
                Err(why) => {
                    return Err(ToolsError::Variable {
                        agent: agent(),
                        variable: name,
                        why,
                    });
                }
            };
            let Some(text) = value.as_str() else {
                return Err(ToolsError::NoText {
                    agent: agent(),
                    variable,
                });
            };
            match VariableValue::parse(text) {
                Ok(value) => Ok((variable, value)),
                Err(why) => Err(ToolsError::Value {
                    agent: agent(),
                    variable,
                    why,
                }),
            }
        });
        Ok(Self(variables.collect::<Result<_, _>>()?))
    }

    /// The names of the variables.
    pub(crate) fn names(&self) -> impl Iterator<Item = &AgentVariable> {
        self.0.keys()
    }

    /// The variables with what they hold.
    pub(crate) fn iter(&self) -> impl Iterator<Item = (&AgentVariable, &VariableValue)> {
        self.0.iter()
    }

    /// Those of the variables that `names` names.
    ///
    /// # Errors
    /// The first of the names that is not among the variables.
    pub(crate) fn only(&self, names: &BTreeSet<AgentVariable>) -> Result<Self, AgentVariable> {
        let named = names.iter().map(|name| {
            let value = self.0.get(name).ok_or_else(|| name.clone())?;
            Ok((name.clone(), value.clone()))
        });
        named.collect::<Result<_, _>>().map(Self)
    }

    /// What the `variable` holds; `None` when the agent is not given it.
    pub fn value(&self, variable: &AgentVariable) -> Option<&VariableValue> {
        self.0.get(variable)
    }
}

impl FromIterator<(AgentVariable, VariableValue)> for AgentEnvironment {
    fn from_iter<I: IntoIterator<Item = (AgentVariable, VariableValue)>>(variables: I) -> Self {
        Self(variables.into_iter().collect())
    }
}

/// The table of a tool server.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ServerTable {
    name: String,
    command: Option<String>,
    arguments: Option<Vec<String>>,
    url: Option<String>,
    headers: Option<BTreeMap<String, String>>,
}

impl ServerTable {
    fn parse(self) -> Result<ToolServer, ToolsError> {
        let name = match ToolServerName::parse(&self.name) {
            Ok(name) => name,
            Err(why) => {
                let name = self.name;
                return Err(ToolsError::ServerName { name, why });
            }
        };
        let is = match (self.command, self.url) {
            (Some(_), None) if self.headers.is_some() => return Err(ToolsError::Headers(name)),
            (None, Some(_)) if self.arguments.is_some() => return Err(ToolsError::Arguments(name)),
            (Some(command), None) => {
                program(&name, command, self.arguments.unwrap_or_default()).map(ServerIs::Program)
            }
            (None, Some(url)) => {
                address(&name, url, self.headers.unwrap_or_default()).map(ServerIs::Address)
            }
            (Some(_), Some(_)) | (None, None) => return Err(ToolsError::HowReached(name)),
        };
        Ok(ToolServer { is: is?, name })
    }
}

fn program(
    server: &ToolServerName,
    command: String,
    arguments: Vec<String>,
) -> Result<ServerProgram, ToolsError> {
    ServerProgram::parse(command, arguments).map_err(|refused| ToolsError::Server {
        server: server.clone(),
        part: refused.item.map_or_else(
            || "the command".to_owned(),
            |at| format!("argument {}", at + 1),
        ),
        why: refused.why,
    })
}

fn address(
    server: &ToolServerName,
    url: String,
    headers: BTreeMap<String, String>,
) -> Result<ServerAddress, ToolsError> {
    let names: Vec<String> = headers.keys().cloned().collect();
    let parsed = ServerAddress::parse(url, headers.into_iter().collect());
    parsed.map_err(|refused| {
        let header = refused.item.and_then(|at| names.get(at));
        let part = match header {
            None => "the url".to_owned(),
            // What stands in the place of the variable can be the value itself, so it is not repeated.
            Some(header) if refused.field == ToolsField::HeaderVariable => {
                format!("the variable that the header '{header}' names")
            }
            Some(header) => format!("the header '{header}'"),
        };
        let (server, why) = (server.clone(), refused.why);
        ToolsError::Server { server, part, why }
    })
}

/// The tool servers that the file describes. The bounds of the form of the browser are not asked here:
/// what a person writes by hand can go beyond them.
///
/// # Errors
/// [`ToolsError`] for the first rule broken.
pub(super) fn servers(tables: Vec<ServerTable>) -> Result<Vec<ToolServer>, ToolsError> {
    let mut named = BTreeSet::new();
    let servers = tables.into_iter().map(|table| {
        let server = table.parse()?;
        if !named.insert(server.name.clone()) {
            return Err(ToolsError::SameServer(server.name));
        }
        Ok(server)
    });
    servers.collect()
}

/// Those of the `servers` that the table `agent` names for the agent that has `role`.
///
/// # Errors
/// [`ToolsError`] for a name that no server has or that is there twice, and for an agent that is given
/// none.
pub(super) fn given(
    agent: &str,
    role: RunRole,
    names: Option<Vec<String>>,
    servers: &[ToolServer],
) -> Result<Vec<ToolServer>, ToolsError> {
    let Some(names) = names else {
        return Ok(Vec::new());
    };
    match role {
        RunRole::Implementer => {}
        RunRole::Reviewer => {
            let agent = agent.to_owned();
            return Err(ToolsError::Reviewer { agent });
        }
    }
    let mut given: Vec<ToolServer> = Vec::with_capacity(names.len());
    for name in names {
        let is_named = |server: &&ToolServer| server.name.as_str() == name;
        let why = match servers.iter().find(is_named) {
            None => ToolsFault::NoServer,
            Some(server) if given.contains(server) => ToolsFault::Twice,
            Some(server) => {
                given.push(server.clone());
                continue;
            }
        };
        return Err(ToolsError::Given {
            agent: agent.to_owned(),
            server: name,
            why,
        });
    }
    Ok(given)
}
