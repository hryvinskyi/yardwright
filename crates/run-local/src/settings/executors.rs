//! Where commands of a run can run beside this machine, by the settings.

use std::fmt;

use serde::{Deserialize, Serialize};
use yw_extension::{ExtensionId, Needs, Settings};

use super::SettingsError;

/// What a place for commands is called in the settings: 1 to 40 lowercase letters, digits and `-`, a letter
/// or a digit first.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ExecutorName(String);

/// Another place than this machine for commands of a run, which an extension lends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecutorSettings {
    /// What a command calls it in `on`: 1 to 40 lowercase letters, digits and `-`, a letter or a digit
    /// first. No two executors have the same name.
    pub name: ExecutorName,
    /// The extension that lends the place, by its `id`. Its manifest stands in `[[run.extensions]]`.
    pub extension: ExtensionId,
    /// What the extension is set to. `yw extension check` tells which settings one takes.
    #[serde(default, skip_serializing_if = "Settings::is_empty")]
    pub settings: Settings,
    /// What the place has to have. A place that lacks any of it is not used, and the run waits for you.
    #[serde(default, skip_serializing_if = "is_nothing")]
    pub needs: Needs,
}

fn is_nothing(needs: &Needs) -> bool {
    *needs == Needs::default()
}

impl ExecutorName {
    /// Its text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ExecutorName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<ExecutorName> for String {
    fn from(name: ExecutorName) -> Self {
        name.0
    }
}

impl TryFrom<String> for ExecutorName {
    type Error = SettingsError;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        let letter = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
        let fits = name.starts_with(letter)
            && name.len() <= 40
            && name.chars().all(|c| letter(c) || c == '-');
        if fits {
            Ok(Self(name))
        } else {
            Err(SettingsError::ExecutorName(name))
        }
    }
}

/// Whether the `executors` can be told apart, and each command names one of them that names any. A command
/// is told by its stage, its name and where it runs.
pub(super) fn check<'c>(
    executors: &[ExecutorSettings],
    commands: impl Iterator<Item = (&'static str, &'c str, &'c ExecutorName)>,
) -> Result<(), SettingsError> {
    for (at, executor) in executors.iter().enumerate() {
        if executors[..at].iter().any(|one| one.name == executor.name) {
            return Err(SettingsError::SameExecutor(executor.name.clone()));
        }
        let mut tools = executor.needs.tools.iter();
        if let Some((tool, _)) = tools.find(|(_, version)| version.trim().is_empty()) {
            return Err(SettingsError::NoVersion {
                executor: executor.name.clone(),
                tool: tool.clone(),
            });
        }
    }
    for (stage, command, on) in commands {
        if !executors.iter().any(|executor| executor.name == *on) {
            return Err(SettingsError::UnknownExecutor {
                stage,
                command: command.to_owned(),
                executor: on.clone(),
            });
        }
    }
    Ok(())
}
