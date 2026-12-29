//! What a person's browser asks of their machine and what the machine answers, where nobody between
//! them is to read it. Each names what it is about, so that one channel carries every kind.

use serde::{Deserialize, Serialize};

use super::commands::{CommandsAnswer, CommandsWant};

/// Something that is asked of a machine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "about", rename_all = "snake_case")]
pub enum MachineAsk {
    /// About the commands that it executes for its runs.
    Commands(CommandsWant),
}

/// What the machine answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineAnswer {
    /// To what was asked about its commands.
    Commands(CommandsAnswer),
    /// This machine knows no such ask, and did nothing.
    NotUnderstood,
}
