//! The environment variables of an agent: which it can be given, and what they can hold.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::place::ToolsFault;
use crate::run::typed::names_a_variable;
use crate::text::{has_control, string_value};

/// What every command of a run gets of the environment that yw was started with: who and where the
/// person is, and their language.
pub const PASSED_ON: [&str; 15] = [
    "HOME",
    "PATH",
    "USER",
    "LOGNAME",
    "SHELL",
    "TMPDIR",
    "TERM",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "XDG_CONFIG_HOME",
    "XDG_STATE_HOME",
    "XDG_CACHE_HOME",
    "XDG_DATA_HOME",
    "XDG_RUNTIME_DIR",
];

/// What the names begin with that are not an agent's to be given: those that yw sets, those by which git
/// and its connections ask for a password or a key, and those that have code loaded into every process.
const RESERVED_BEGINNINGS: [&str; 6] = ["YW_", "DIBS_", "GIT_", "SSH_", "LD_", "DYLD_"];

/// The files that a shell executes by itself, in the hooks of yw as well.
const EXECUTED_BY_SHELLS: [&str; 2] = ["BASH_ENV", "ENV"];

/// The name of an environment variable.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct VariableName(String);

impl VariableName {
    /// Parses a name.
    ///
    /// # Errors
    /// [`ToolsFault`] for the first rule that the text breaks.
    pub fn parse(text: &str) -> Result<Self, ToolsFault> {
        names_a_variable(text)?;
        Ok(Self(text.to_owned()))
    }
}

string_value!(VariableName, ToolsFault);

/// The name of an environment variable that a person can give an agent. The reserved ones are kept from
/// being set by mistake: whoever may set a variable may have any command executed as well.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AgentVariable(String);

impl AgentVariable {
    /// Parses a name.
    ///
    /// # Errors
    /// [`ToolsFault`] for the first rule that the text breaks.
    pub fn parse(text: &str) -> Result<Self, ToolsFault> {
        names_a_variable(text)?;
        // Some systems do not tell a small letter in a name from a capital one.
        let capital = text.to_ascii_uppercase();
        let is_reserved = PASSED_ON.contains(&&*capital)
            || EXECUTED_BY_SHELLS.contains(&&*capital)
            || RESERVED_BEGINNINGS
                .iter()
                .any(|beginning| capital.starts_with(beginning));
        if is_reserved {
            return Err(ToolsFault::Reserved);
        }
        Ok(Self(text.to_owned()))
    }
}

string_value!(AgentVariable, ToolsFault);

/// What an environment variable of an agent holds, which can be a password. It is written nowhere: it
/// cannot be serialized, and what is printed of it does not show it.
#[derive(Clone, PartialEq, Eq)]
pub struct VariableValue(String);

impl VariableValue {
    /// Parses a value, which can be empty.
    ///
    /// # Errors
    /// [`ToolsFault::Character`] when a control character is in it.
    pub fn parse(text: &str) -> Result<Self, ToolsFault> {
        if has_control(text) {
            return Err(ToolsFault::Character);
        }
        Ok(Self(text.to_owned()))
    }

    /// The value.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for VariableValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("VariableValue(hidden)")
    }
}
