//! What a person has the agents of a run given, read from the run file as it is at that moment, and what a
//! run that began holds of it.

use thiserror::Error;

use yw_domain::run::setup::RunRole;
use yw_domain::run::tools::{
    AgentVariable, FileGives, HeldByAgent, HeldByRun, ToolServer, ToolServerName, VariableName,
};

use crate::environment::Environment;
use crate::settings::{AgentEnvironment, RunFile, RunSettings};

/// What the variables hold that the two agents of a run are given.
#[derive(Debug, Clone, Default)]
pub struct AgentEnvironments {
    /// Those of the agent that does the work.
    pub implementer: AgentEnvironment,
    /// Those of the agent that reviews it.
    pub reviewer: AgentEnvironment,
}

/// Why an agent of a run cannot be given what the run holds for it.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NotGiven {
    /// The file does not say any more what a variable holds.
    #[error(
        "the run began with the variable {variable} for its agent, and {table} of run.toml does not \
         have it any more; put it back there"
    )]
    Gone {
        /// The table that had it, or that of the profile when all of the profile is gone.
        table: String,
        /// The variable.
        variable: AgentVariable,
    },
    /// The file does not have the address any more that a header is sent to. What the header holds is read
    /// anew, and may be meant for another address by now.
    #[error(
        "the run began with the tool server {server}, which it sends a header, and run.toml has no server \
         with the same address and headers any more; put them back there"
    )]
    Server {
        /// The server, as it was called.
        server: ToolServerName,
    },
    /// Nothing would be sent in a header of a tool server.
    #[error("nothing would be sent in the header {header} of the tool server {server}: {why}")]
    Header {
        /// The server.
        server: ToolServerName,
        /// The header.
        header: String,
        /// Why not.
        why: NoValue,
    },
}

/// Why there is nothing to send in a header, with the way that helps a run which has begun too: it goes on
/// with the names of the variables it began with.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum NoValue {
    /// The person gave the agent the variable, and it is empty.
    #[error("the variable {variable} in environment of {table} is empty; write its value there")]
    Empty {
        /// The table of the agent.
        table: String,
        /// The variable.
        variable: AgentVariable,
    },
    /// The variable is passed on from the terminal, which has none or an empty one.
    #[error(
        "variables of run.toml names {variable}, and the terminal that yw was started in has none or an \
         empty one; export it there and start yw again"
    )]
    NotExported {
        /// The variable.
        variable: VariableName,
    },
    /// The agent has no variable of the name that stands there. That can be the secret itself, typed in the
    /// place of a name, so it is not repeated.
    #[error(
        "its agent has no variable of the name that stands there; name one in environment of {table} or in \
         variables of run.toml"
    )]
    NotNamed {
        /// The table of the agent.
        table: String,
    },
}

impl AgentEnvironments {
    /// What the variables hold by `file` that a run by `settings` gives its agents. The run has those it
    /// began with: one that the file names since is not among them. The reviewer has none in a run that is
    /// not `reviewed`. `passed` is what the commands of the run get of the terminal.
    ///
    /// # Errors
    /// [`NotGiven`] for the first thing that an agent lacks.
    pub fn now(
        file: &RunFile,
        settings: &RunSettings,
        reviewed: bool,
        passed: &Environment<'_>,
    ) -> Result<Self, NotGiven> {
        Ok(Self {
            implementer: Self::of(RunRole::Implementer, file, settings, passed)?,
            reviewer: if reviewed {
                Self::of(RunRole::Reviewer, file, settings, passed)?
            } else {
                AgentEnvironment::default()
            },
        })
    }

    /// What the variables hold of the agent in this `role` alone, as [`Self::now`] has it.
    ///
    /// # Errors
    /// [`NotGiven`] for the first thing that the agent lacks.
    pub fn of(
        role: RunRole,
        file: &RunFile,
        settings: &RunSettings,
        passed: &Environment<'_>,
    ) -> Result<AgentEnvironment, NotGiven> {
        let options = match role {
            RunRole::Implementer => &settings.implementer_profile,
            RunRole::Reviewer => &settings.reviewer_profile,
        };
        let profile = settings.profile_of(role);
        let says = file.environment(profile, role).cloned().unwrap_or_default();
        let table = file.table_of(profile, role);
        let environment = says.only(&options.environment).map_err(|variable| {
            let table = table.clone();
            NotGiven::Gone { table, variable }
        })?;
        for server in &options.tool_servers {
            if !server.keeps_its_address_in(file.tool_servers()) {
                let server = server.name.clone();
                return Err(NotGiven::Server { server });
            }
            has_every_header(server, &table, &environment, passed)?;
        }
        Ok(environment)
    }
}

impl RunFile {
    /// What it has for the agents of runs that go on by it.
    pub fn gives(&self) -> FileGives {
        let variables = self.variables();
        let filled = variables.iter().map(|(agent, names)| {
            let environment = self.environment(agent.profile.as_ref(), agent.role);
            let is_filled = |name: &&AgentVariable| {
                let value = environment.and_then(|environment| environment.value(name));
                value.is_some_and(|value| !value.as_str().is_empty())
            };
            let names = names.iter().filter(is_filled).cloned().collect();
            (agent.clone(), names)
        });
        FileGives {
            filled: filled.collect(),
            variables,
            servers: self.tool_servers().to_vec(),
        }
    }
}

impl RunSettings {
    /// What the agents of a run by these settings began with. The reviewer has nothing in a run that is not
    /// `reviewed`.
    pub fn held(&self, reviewed: bool) -> HeldByRun {
        let agents = self.variables(reviewed).into_iter();
        let agents = agents.map(|(agent, variables)| {
            let options = match agent.role {
                RunRole::Implementer => &self.implementer_profile,
                RunRole::Reviewer => &self.reviewer_profile,
            };
            let servers = options.tool_servers.clone();
            (agent, HeldByAgent { variables, servers })
        });
        agents.collect()
    }
}

/// Whether the agent of the table `table` with this `environment` has something to send in every header of
/// its `server`. What its program gets for itself does not count: an address would be sent the key of the
/// program.
fn has_every_header(
    server: &ToolServer,
    table: &str,
    environment: &AgentEnvironment,
    passed: &Environment<'_>,
) -> Result<(), NotGiven> {
    for header in server.headers() {
        let sent = is_sent(header.variable(), table, environment, passed);
        sent.map_err(|why| NotGiven::Header {
            server: server.name.clone(),
            header: header.name().to_owned(),
            why,
        })?;
    }
    Ok(())
}

/// Whether the `variable` of a header holds something. One that the person gave the agent wins over that of
/// the terminal, also when it is empty.
fn is_sent(
    variable: &VariableName,
    table: &str,
    environment: &AgentEnvironment,
    passed: &Environment<'_>,
) -> Result<(), NoValue> {
    if let Ok(own) = AgentVariable::parse(variable.as_str())
        && let Some(value) = environment.value(&own)
    {
        return if value.as_str().is_empty() {
            let table = table.to_owned();
            Err(NoValue::Empty {
                table,
                variable: own,
            })
        } else {
            Ok(())
        };
    }
    if !passed.names(variable.as_str()) {
        let table = table.to_owned();
        return Err(NoValue::NotNamed { table });
    }
    let value = passed.named(variable.as_str());
    if value.is_none_or(|value| value.is_empty()) {
        let variable = variable.clone();
        return Err(NoValue::NotExported { variable });
    }
    Ok(())
}

#[cfg(test)]
#[path = "given_tests.rs"]
mod tests;
