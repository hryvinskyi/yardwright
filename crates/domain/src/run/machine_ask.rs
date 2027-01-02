//! What a person's browser asks of their machine and what the machine answers, where nobody between
//! them is to read it. Each names what it is about, so that one channel carries every kind.

use serde::{Deserialize, Serialize};

use super::commands::{CommandsAnswer, CommandsWant};
use super::machine_check::MachineCheck;
use super::machine_pipelines::{PipelinesAnswer, PipelinesWant};
use super::machine_project::{ProjectAnswer, ProjectWant};
use super::tools::{ToolsAnswer, ToolsWant};
use crate::item::SendingKey;
use crate::worktree::settings::{PoolAnswer, PoolWant};

/// Something that is asked of a machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "about", rename_all = "snake_case")]
pub enum MachineAsk {
    /// About the commands that it executes for its runs.
    Commands(CommandsWant),
    /// About the pool of worktrees that it lends.
    Pool(PoolWant),
    /// About the variables and the tool servers that it gives its agents.
    Tools(ToolsWant),
    /// About the project in its checkout, and the commands that this proposes for its runs.
    Project(ProjectWant),
    /// About the files that describe its pipelines.
    Pipelines(PipelinesWant),
    /// To look itself over: what a run needs, and whether it is there.
    Check,
}

impl MachineAsk {
    /// The key of the change that it asks for.
    pub const fn change(&self) -> Option<&SendingKey> {
        match self {
            Self::Commands(want) => want.change(),
            Self::Pool(want) => want.change(),
            Self::Tools(want) => want.change(),
            Self::Project(want) => want.change(),
            Self::Pipelines(want) => want.change(),
            Self::Check => None,
        }
    }

    /// The key of the change that the page waits for no more.
    pub const fn gives_up(&self) -> Option<&SendingKey> {
        match self {
            Self::Commands(want) => want.gives_up(),
            Self::Pool(want) => want.gives_up(),
            Self::Tools(want) => want.gives_up(),
            Self::Project(want) => want.gives_up(),
            Self::Pipelines(want) => want.gives_up(),
            Self::Check => None,
        }
    }
}

/// What the machine answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineAnswer {
    /// To what was asked about its commands.
    Commands(CommandsAnswer),
    /// To what was asked about its pool of worktrees.
    Pool(PoolAnswer),
    /// To what was asked about what its agents are given.
    Tools(ToolsAnswer),
    /// To what was asked about its project.
    Project(ProjectAnswer),
    /// To what was asked about its pipelines.
    Pipelines(PipelinesAnswer),
    /// What it found when it looked itself over.
    Check(MachineCheck),
    /// This machine knows no such ask, and did nothing.
    NotUnderstood,
}
