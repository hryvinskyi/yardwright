//! What a person has the agents of a run given of environment variables, read from the run file as it is
//! at that moment.

use thiserror::Error;

use yw_domain::run::setup::RunRole;
use yw_domain::run::tools::{AgentVariable, ServerIs, ToolServer, ToolServerName, VariableName};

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
    /// Nothing would be sent in a header of a tool server.
    #[error(
        "the header {header} of the tool server {server} is sent with what the variable {variable} \
         holds, and its agent has none or an empty one; set it in the environment of the agent, or \
         name it in variables of run.toml and export it"
    )]
    Header {
        /// The server.
        server: ToolServerName,
        /// The header.
        header: String,
        /// The variable that is to hold its value.
        variable: VariableName,
    },
}

impl AgentEnvironments {
    /// What the variables hold by `file` that a run by `settings` gives its agents. The run has those it
    /// began with: one that the file names since is not among them. The reviewer has none in a run that is
    /// not `reviewed`. `passed` is what the commands of the run get of the terminal.
    ///
    /// # Errors
    /// [`NotGiven`] for the first variable that an agent lacks.
    pub fn now(
        file: &RunFile,
        settings: &RunSettings,
        reviewed: bool,
        passed: &Environment<'_>,
    ) -> Result<Self, NotGiven> {
        let of = |role| {
            let options = match role {
                RunRole::Implementer => &settings.implementer_profile,
                RunRole::Reviewer => &settings.reviewer_profile,
            };
            let profile = settings.profile.as_ref();
            let says = file.environment(profile, role).cloned().unwrap_or_default();
            let environment = says.only(&options.environment).map_err(|variable| {
                let table = file.table_of(profile, role);
                NotGiven::Gone { table, variable }
            })?;
            has_every_header(&options.tool_servers, &environment, passed)?;
            Ok(environment)
        };
        Ok(Self {
            implementer: of(RunRole::Implementer)?,
            reviewer: if reviewed {
                of(RunRole::Reviewer)?
            } else {
                AgentEnvironment::default()
            },
        })
    }
}

/// Whether an agent with this `environment` has something to send in every header of its `servers`. What
/// its program gets for itself does not count: an address would be sent the key of the program.
fn has_every_header(
    servers: &[ToolServer],
    environment: &AgentEnvironment,
    passed: &Environment<'_>,
) -> Result<(), NotGiven> {
    for server in servers {
        let headers = match &server.is {
            ServerIs::Program(_) => &[],
            ServerIs::Address(address) => address.headers(),
        };
        for header in headers {
            let variable = header.variable();
            let own = AgentVariable::parse(variable.as_str()).ok();
            let own = own.and_then(|own| environment.value(&own));
            let is_filled = match own {
                Some(value) => !value.as_str().is_empty(),
                None => passed
                    .named(variable.as_str())
                    .is_some_and(|value| !value.is_empty()),
            };
            if !is_filled {
                return Err(NotGiven::Header {
                    server: server.name.clone(),
                    header: header.name().to_owned(),
                    variable: variable.clone(),
                });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "given_tests.rs"]
mod tests;
