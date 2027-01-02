//! What judges the work by the settings: commands, and programs that are plugged in.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use yw_domain::run::tools::VariableName;
use yw_extension::{ExtensionId, Settings};
use yw_run::ExecutorName;

use super::{CheckCommand, SettingsError};

/// A check of the work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "CheckTable", untagged)]
pub enum ProjectCheck {
    /// A command judges it by how it ends.
    Command(CheckCommand),
    /// A program that is plugged in judges it and says why.
    Extension(ExtensionCheck),
}

/// A check that a program makes which is plugged in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExtensionCheck {
    /// What a person calls it.
    pub name: String,
    /// The program.
    pub extension: ExtensionId,
    /// What the program is set to in this check.
    #[serde(skip_serializing_if = "Settings::is_empty")]
    pub settings: Settings,
}

/// What judges the work in one check: either a `command` or an `extension`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CheckTable {
    /// What a person calls it. No two checks have the same name.
    name: String,
    /// The command, run by `sh` at the top of the tree. The work passes when it exits with status 0.
    command: Option<String>,
    /// The executor that the command runs on, by its name in `[[run.executors]]`, and on this machine when
    /// none is named. It goes with a `command`.
    on: Option<ExecutorName>,
    /// The extension that judges the work, by its `id`: one of yw itself, such as `yw.headers`, or one whose
    /// manifest stands in `[[run.extensions]]`.
    extension: Option<String>,
    /// What the extension is set to. They go with an `extension`. `yw extension check` tells which settings one
    /// takes.
    settings: Option<Settings>,
}

/// A program that is plugged in. It is used when a check or an executor names it. Once one of them does, every
/// manifest listed has to be there and in order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionSource {
    /// The full path of its manifest. The manifest and the program lie outside the checkout and its
    /// worktrees.
    pub manifest: PathBuf,
    /// The names of the variables of your terminal that it gets, beside those that all runs pass on: the
    /// same ones that its manifest asks for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<VariableName>,
}

impl ProjectCheck {
    /// What a person calls it.
    pub fn name(&self) -> &str {
        match self {
            Self::Command(check) => &check.name,
            Self::Extension(check) => &check.name,
        }
    }

    /// The command that judges the work, when one does.
    pub const fn command(&self) -> Option<&CheckCommand> {
        match self {
            Self::Command(check) => Some(check),
            Self::Extension(_) => None,
        }
    }

    /// What it is when a program judges the work that is plugged in.
    pub const fn extension(&self) -> Option<&ExtensionCheck> {
        match self {
            Self::Command(_) => None,
            Self::Extension(check) => Some(check),
        }
    }
}

impl From<CheckCommand> for ProjectCheck {
    fn from(command: CheckCommand) -> Self {
        Self::Command(command)
    }
}

impl TryFrom<CheckTable> for ProjectCheck {
    type Error = SettingsError;

    fn try_from(table: CheckTable) -> Result<Self, Self::Error> {
        let CheckTable {
            name,
            command,
            on,
            extension,
            settings,
        } = table;
        match (command, extension) {
            (Some(_), None) if settings.is_some() => Err(SettingsError::SettingsOfCommand(name)),
            (Some(command), None) => Ok(Self::Command(CheckCommand { name, command, on })),
            (None, Some(_)) if on.is_some() => Err(SettingsError::ExtensionOnExecutor(name)),
            (None, Some(id)) => match ExtensionId::try_from(id) {
                Ok(extension) => Ok(Self::Extension(ExtensionCheck {
                    name,
                    extension,
                    settings: settings.unwrap_or_default(),
                })),
                Err(error) => Err(SettingsError::ExtensionId {
                    check: name,
                    why: error.to_string(),
                }),
            },
            (None, None) | (Some(_), Some(_)) => Err(SettingsError::HowJudged(name)),
        }
    }
}
