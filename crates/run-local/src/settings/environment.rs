//! The environment variables that the file gives agents.

use std::collections::{BTreeMap, BTreeSet};

use yw_domain::run::tools::{AgentVariable, VariableValue};

use super::ToolsError;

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
