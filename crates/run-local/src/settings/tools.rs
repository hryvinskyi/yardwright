//! The tool servers that the file describes and gives agents, and why agents cannot be given what it says.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;
use serde::de::DeserializeOwned;
use thiserror::Error;

use yw_domain::run::setup::RunRole;
use yw_domain::run::tools::{
    AgentVariable, ServerAddress, ServerIs, ServerProgram, ToolServer, ToolServerName, ToolsFault,
    ToolsField,
};

// What is to stand under the keys of a server.
const TEXT: &str = "a text in quotes";
const TEXTS: &str = "a list of texts in quotes";
const HEADERS: &str =
    "a table that names a variable for each header, like { Authorization = \"DOCS_KEY\" }";

/// Why agents cannot be given what the file says. What can be a password is never in it: what a variable
/// was to hold, and what a server is reached or started with.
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
    /// Something of a server is not of the kind that it has to be.
    #[error("run.tool_servers: {key} of the server '{server}' is to be {kind}")]
    Kind {
        /// The server.
        server: ToolServerName,
        /// The key.
        key: &'static str,
        /// What is to stand under it.
        kind: &'static str,
    },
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

/// A tool server, which has either a `command` or a `url`.
// All but its name is read apart, as the library's own words of a value of the wrong type repeat it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ServerTable {
    /// What the profiles call it: letters, digits, `-` and `_`, 40 characters at most, no two `_` in a
    /// row and none at the end. No two servers have the same name.
    name: String,
    /// The program that is the server, started without a shell.
    command: Option<toml::Value>,
    /// What the program is given, one argument each. They go with a `command`.
    arguments: Option<toml::Value>,
    /// The address of the server, which begins with `http://` or `https://`.
    url: Option<toml::Value>,
    /// The headers it is sent, each with the name of the variable that holds its value. The variable
    /// stands in the `environment` of the agent or in `variables`. They go with a `url`.
    headers: Option<toml::Value>,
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
        let command = read(&name, "command", TEXT, self.command)?;
        let arguments = read(&name, "arguments", TEXTS, self.arguments)?;
        let url = read(&name, "url", TEXT, self.url)?;
        let headers: Option<BTreeMap<_, _>> = read(&name, "headers", HEADERS, self.headers)?;
        let is = match (command, url) {
            (Some(_), None) if headers.is_some() => return Err(ToolsError::Headers(name)),
            (None, Some(_)) if arguments.is_some() => return Err(ToolsError::Arguments(name)),
            (Some(command), None) => {
                program(&name, command, arguments.unwrap_or_default()).map(ServerIs::Program)
            }
            (None, Some(url)) => {
                address(&name, url, headers.unwrap_or_default()).map(ServerIs::Address)
            }
            (Some(_), Some(_)) | (None, None) => return Err(ToolsError::HowReached(name)),
        };
        Ok(ToolServer { is: is?, name })
    }
}

/// What is `said` under the `key` of a `server`, where that is of the `kind` that `T` is.
fn read<T: DeserializeOwned>(
    server: &ToolServerName,
    key: &'static str,
    kind: &'static str,
    said: Option<toml::Value>,
) -> Result<Option<T>, ToolsError> {
    let said = said.map(|said| {
        said.try_into().map_err(|_| ToolsError::Kind {
            server: server.clone(),
            key,
            kind,
        })
    });
    said.transpose()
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
