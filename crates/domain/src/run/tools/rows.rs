//! The rows that a browser shows and changes. What a file says beyond their bounds is not shown.

use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use super::bounds;
use super::place::{RowRefused, ToolsFault, ToolsField, ToolsFieldRefused, ToolsPart};
use super::server::ToolServer;
use super::variable::{AgentVariable, VariableValue};

/// The value of a variable as a person types it and reads it back, which is only ever sent under the
/// seal of the machine's code. What is printed of it does not show it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormValue(String);

impl FormValue {
    /// The value, when a variable can hold it.
    ///
    /// # Errors
    /// [`ToolsFault`] for the first rule that it breaks.
    pub fn parse(&self) -> Result<VariableValue, ToolsFault> {
        VariableValue::parse(&self.0)
    }
}

impl From<String> for FormValue {
    fn from(typed: String) -> Self {
        Self(typed)
    }
}

impl From<&VariableValue> for FormValue {
    fn from(value: &VariableValue) -> Self {
        Self(value.as_str().to_owned())
    }
}

impl fmt::Debug for FormValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FormValue(hidden)")
    }
}

/// Tool servers, each of another name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<ToolServer>")]
pub struct ToolServers(Vec<ToolServer>);

impl ToolServers {
    /// The list of these servers.
    ///
    /// # Errors
    /// [`ToolsFieldRefused`] for the first bound that is passed, or name that is there twice.
    pub fn parse(servers: Vec<ToolServer>) -> Result<Self, ToolsFieldRefused> {
        const PART: ToolsPart = ToolsPart::Servers;
        if servers.len() > bounds::MAX_SERVERS {
            return Err(ToolsFieldRefused::whole(PART, None, ToolsFault::Many));
        }
        let mut named = BTreeSet::new();
        for (row, server) in servers.iter().enumerate() {
            bounds::server(server).map_err(|why| why.of(PART, row))?;
            if !named.insert(&server.name) {
                let twice = ToolsField::Name.refused(ToolsFault::Twice);
                return Err(twice.of(PART, row));
            }
        }
        Ok(Self(servers))
    }

    /// The servers.
    pub fn all(&self) -> &[ToolServer] {
        &self.0
    }
}

impl TryFrom<Vec<ToolServer>> for ToolServers {
    type Error = ToolsFieldRefused;

    fn try_from(servers: Vec<ToolServer>) -> Result<Self, Self::Error> {
        Self::parse(servers)
    }
}

/// A variable of an agent, with its value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShownVariable {
    /// Its name.
    pub name: AgentVariable,
    /// What it holds.
    pub value: FormValue,
}

/// The variables of an agent, each of another name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<ShownVariable>")]
pub struct ShownVariables(Vec<ShownVariable>);

impl ShownVariables {
    /// The list of these variables.
    ///
    /// # Errors
    /// [`RowRefused`] for the first bound that is passed, or name that is there twice.
    pub fn parse(variables: Vec<(AgentVariable, VariableValue)>) -> Result<Self, RowRefused> {
        if variables.len() > bounds::MAX_VARIABLES {
            return Err(ToolsField::Variable.refused(ToolsFault::Many));
        }
        let mut named = BTreeSet::new();
        for (at, (name, value)) in variables.iter().enumerate() {
            if !named.insert(name) {
                return Err(ToolsField::Variable.refused_at(at, ToolsFault::Twice));
            }
            bounds::value(value).map_err(|why| ToolsField::Value.refused_at(at, why))?;
        }
        let shown = variables.into_iter().map(|(name, value)| ShownVariable {
            name,
            value: FormValue::from(&value),
        });
        Ok(Self(shown.collect()))
    }

    /// The variables.
    pub fn all(&self) -> &[ShownVariable] {
        &self.0
    }
}

impl TryFrom<Vec<ShownVariable>> for ShownVariables {
    type Error = RowRefused;

    fn try_from(variables: Vec<ShownVariable>) -> Result<Self, Self::Error> {
        let variables = variables.into_iter().enumerate();
        let variables = variables.map(|(at, ShownVariable { name, value })| {
            let value = value.parse();
            Ok((
                name,
                value.map_err(|why| ToolsField::Value.refused_at(at, why))?,
            ))
        });
        Self::parse(variables.collect::<Result<_, _>>()?)
    }
}
