//! What the agents of a machine are given beside their work, as far as the person whose machine it is
//! reads and changes it from the browser: environment variables, and servers of tools.

pub mod bounds;
mod in_the_way;
mod place;
mod rows;
mod server;
#[cfg(test)]
mod tests;
mod variable;
mod wanted;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::agents::AgentProgramName;
use super::commands::{RunsInTheWay, StandingPart};
use super::machine_want::MachineWant;
use crate::item::SendingKey;
use crate::text::{is_sha256, string_value};

pub use in_the_way::{
    AgentVariables, FileGives, GivenChange, HeldByAgent, HeldByRun, ToolsChange, UnfinishedAgents,
};
pub use place::{
    AgentPlace, RowRefused, ToolsFault, ToolsField, ToolsFieldRefused, ToolsPart, ToolsPlace,
};
pub use rows::{FormValue, ShownVariable, ShownVariables, ToolServers};
pub use server::{
    ServerAddress, ServerHeader, ServerIs, ServerProgram, ToolServer, ToolServerName,
};
pub use variable::{AgentVariable, PASSED_ON, VariableName, VariableValue};
pub use wanted::{
    AgentToolsDraft, HeaderDraft, ServerDraft, ServerIsDraft, ToolsDraft, VariableDraft,
    WantedAgentTools, WantedTools, WantedVariable,
};

/// What an agent is given, by the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingAgent {
    /// The agent.
    pub agent: AgentPlace,
    /// Its variables.
    pub environment: StandingPart<ShownVariables>,
    /// The names of its tool servers; `None` for an agent that reviews, which is given none.
    pub servers: Option<Vec<ToolServerName>>,
    /// The program of the agent, where that takes no variables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub takes_no_variables: Option<AgentProgramName>,
    /// The program of the agent, where that takes no tool servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub takes_no_servers: Option<AgentProgramName>,
}

/// Tells whether the agents of a machine are still given what a person was shown: the SHA-256 of all of
/// it, in 64 lowercase hexadecimal digits. The values are part of it, and a short one could be guessed
/// from it, so it is sent under the seal alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ToolsDigest(String);

/// Why a text is no digest of what agents are given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a digest of what agents are given is 64 lowercase hexadecimal digits")]
pub struct ToolsDigestError;

impl ToolsDigest {
    /// Parses a digest.
    ///
    /// # Errors
    /// [`ToolsDigestError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, ToolsDigestError> {
        if is_sha256(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(ToolsDigestError)
        }
    }
}

string_value!(ToolsDigest, ToolsDigestError);

/// What the agents of a machine are given as it stands, with what a person needs to change it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingTools {
    /// The tool servers that an agent can be given.
    pub servers: StandingPart<ToolServers>,
    /// Every agent that the file names, and those of the runs that name no profile.
    pub agents: Vec<StandingAgent>,
    /// What tells whether it is still this.
    pub digest: ToolsDigest,
    /// The changes that the machine made last for whoever asked in the browser, by the key of each and the
    /// newest at the end.
    pub made: Vec<SendingKey>,
}

/// Why a machine that takes such asks shows nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolsClosed {
    /// It has no file of run settings.
    NoFile,
    /// The file cannot be used as it is. Only the machine's own terminal says why, as that quotes it.
    Unusable,
}

/// Why a machine did not change what its agents are given.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolsRefusal {
    /// It is no longer what the person was shown. This is how it stands.
    Changed(Box<StandingTools>),
    /// This cannot be so.
    Field(ToolsFieldRefused),
    /// The change stands in the way of these runs, and the person did not name them all.
    RunsAtWork(RunsInTheWay),
    /// The file is a link, which yw does not write through.
    Linked,
    /// The file could not be written. Only the machine's own terminal says why.
    NotWritten,
}

/// What is asked of a machine about what its agents are given.
pub type ToolsWant = MachineWant<ToolsDigest, ToolsDraft>;

/// What the machine answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolsAnswer {
    /// The agents are given this now: as it was, or as it was asked to be.
    Stands(Box<StandingTools>),
    /// There is nothing to show or change.
    Closed(ToolsClosed),
    /// Nothing was changed, and why.
    Refused(ToolsRefusal),
}
