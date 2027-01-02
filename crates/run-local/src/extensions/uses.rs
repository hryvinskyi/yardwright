//! What of a run has something done by a program that is plugged in.

use std::fmt;

use yw_extension::{ExtensionId, Operation, Settings};

use crate::executors::LentPlace;
use crate::settings::{ExecutorSettings, ExtensionCheck, ProjectCheck, RunSettings};

/// Who of the run settings names an extension.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtensionUser {
    /// A check of the work.
    Check(String),
    /// A place that commands run in.
    Executor(String),
}

/// What has to be done by a program that lends places.
const LENDS: &[Operation] = &[Operation::Provide, Operation::Execute, Operation::Release];

/// One use of an extension.
pub(crate) struct Use<'s> {
    pub(crate) user: ExtensionUser,
    pub(crate) extension: &'s ExtensionId,
    /// What it is set to there.
    pub(crate) settings: &'s Settings,
    /// What it has to do.
    pub(crate) operations: &'static [Operation],
}

/// All uses by these `settings`, the checks first.
pub(super) fn of(settings: &RunSettings) -> Vec<Use<'_>> {
    let checks = settings.checks.iter().filter_map(ProjectCheck::extension);
    let checks = checks.map(Use::from);
    checks
        .chain(settings.executors.iter().map(Use::from))
        .collect()
}

/// The uses by those executors of the `settings` that a command which prepares a tree runs on.
pub(super) fn to_prepare(settings: &RunSettings) -> Vec<Use<'_>> {
    let prepares = |executor: &&ExecutorSettings| {
        let mut commands = settings.prepare.iter();
        commands.any(|command| command.on.as_ref() == Some(&executor.name))
    };
    let executors = settings.executors.iter().filter(prepares);
    executors.map(Use::from).collect()
}

impl<'s> From<&'s ExtensionCheck> for Use<'s> {
    fn from(check: &'s ExtensionCheck) -> Self {
        Self {
            user: ExtensionUser::Check(check.name.clone()),
            extension: &check.extension,
            settings: &check.settings,
            operations: &[Operation::Check],
        }
    }
}

impl<'s> From<&'s ExecutorSettings> for Use<'s> {
    fn from(executor: &'s ExecutorSettings) -> Self {
        Self {
            user: ExtensionUser::Executor(executor.name.to_string()),
            extension: &executor.extension,
            settings: &executor.settings,
            operations: LENDS,
        }
    }
}

impl<'s> From<&'s LentPlace> for Use<'s> {
    fn from(lent: &'s LentPlace) -> Self {
        Self {
            user: ExtensionUser::Executor(lent.executor.to_string()),
            extension: &lent.extension,
            settings: &lent.settings,
            operations: LENDS,
        }
    }
}

impl ExtensionUser {
    /// What it is, without its name.
    pub(super) const fn kind(&self) -> &'static str {
        match self {
            Self::Check(_) => "check",
            Self::Executor(_) => "executor",
        }
    }
}

impl fmt::Display for ExtensionUser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (Self::Check(name) | Self::Executor(name)) = self;
        write!(f, "{} '{name}'", self.kind())
    }
}
