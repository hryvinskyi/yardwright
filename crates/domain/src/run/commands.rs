//! What a machine executes for its runs, as far as the person whose machine it is reads and changes it
//! from the browser: the commands around the work, what an agent may run, the variables they all get,
//! and the files that every tree is given.

mod in_the_way;
mod place;
mod rows;
#[cfg(test)]
mod tests;
mod wanted;

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::RunKey;
use super::copied::CopiedPaths;
use crate::item::SendingKey;
use crate::text::{is_sha256, string_value};

pub use in_the_way::{
    CommandsChange, RunsInTheWay, RunsInTheWayError, UnfinishedRuns, WhyInTheWay,
};
pub use place::{CommandsFault, CommandsFieldRefused, CommandsPlace, ListRefused, RowField};
pub use rows::{AllowedCommands, NamedCommand, NamedCommands, VariableNames};
pub use wanted::{CommandsDraft, RowDraft, TextDraft, WantedCommands, WantedPart, WantedRow};

/// A part of the run settings that the form of commands changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandsPart {
    /// The commands that make a tree ready before an agent starts in it.
    Prepare,
    /// The commands that judge the work.
    Checks,
    /// The commands that run before the work is pushed.
    BeforePush,
    /// The commands that clean up after a tree.
    CleanUp,
    /// The commands that an agent may run beside those of the checks.
    Commands,
    /// The environment variables that all these commands get.
    Variables,
    /// The files that every tree gets from the checkout.
    Copy,
}

impl CommandsPart {
    /// Every part.
    pub const ALL: [Self; 7] = [
        Self::Prepare,
        Self::Checks,
        Self::BeforePush,
        Self::CleanUp,
        Self::Commands,
        Self::Variables,
        Self::Copy,
    ];

    /// Its key in the run settings, which is its name wherever it is told.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Prepare => "prepare",
            Self::Checks => "checks",
            Self::BeforePush => "before_push",
            Self::CleanUp => "clean_up",
            Self::Commands => "commands",
            Self::Variables => "variables",
            Self::Copy => "copy",
        }
    }

    /// Whether every `yw` that reads run settings knows its key. One that does not refuses the whole file
    /// for it, however little it says.
    pub const fn is_known_to_every_yw(self) -> bool {
        match self {
            Self::Prepare | Self::Checks | Self::BeforePush | Self::Commands | Self::Variables => {
                true
            }
            Self::CleanUp | Self::Copy => false,
        }
    }
}

/// What a part says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StandingPart<T> {
    /// These rows.
    Rows(T),
    /// Something that is beyond the bounds of the form. It is shown and changed in the file alone.
    InFile,
}

impl<T> StandingPart<T> {
    /// Whether it is shown and changed in the file alone.
    pub const fn is_in_file(&self) -> bool {
        matches!(self, Self::InFile)
    }
}

/// What a machine executes for its runs, by its file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineCommands {
    /// What makes a tree ready.
    pub prepare: StandingPart<NamedCommands>,
    /// What judges the work.
    pub checks: StandingPart<NamedCommands>,
    /// What runs before the work is pushed.
    pub before_push: StandingPart<NamedCommands>,
    /// What cleans up after a tree.
    pub clean_up: StandingPart<NamedCommands>,
    /// What an agent may run beside the checks.
    pub commands: StandingPart<AllowedCommands>,
    /// The environment variables that the commands get.
    pub variables: StandingPart<VariableNames>,
    /// The files that every tree gets from the checkout.
    pub copy: StandingPart<CopiedPaths>,
}

impl MachineCommands {
    /// Whether `part` is shown and changed in the file alone.
    pub const fn is_in_file(&self, part: CommandsPart) -> bool {
        match part {
            CommandsPart::Prepare => self.prepare.is_in_file(),
            CommandsPart::Checks => self.checks.is_in_file(),
            CommandsPart::BeforePush => self.before_push.is_in_file(),
            CommandsPart::CleanUp => self.clean_up.is_in_file(),
            CommandsPart::Commands => self.commands.is_in_file(),
            CommandsPart::Variables => self.variables.is_in_file(),
            CommandsPart::Copy => self.copy.is_in_file(),
        }
    }
}

/// Tells whether the commands of a machine are still those that a person was shown: the SHA-256 of all
/// of them, in 64 lowercase hexadecimal digits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct CommandsDigest(String);

/// Why a text is no digest of commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a digest of commands is 64 lowercase hexadecimal digits")]
pub struct CommandsDigestError;

impl CommandsDigest {
    /// Parses a digest.
    ///
    /// # Errors
    /// [`CommandsDigestError`] when the text breaks the rule above.
    pub fn parse(text: &str) -> Result<Self, CommandsDigestError> {
        if is_sha256(text) {
            Ok(Self(text.to_owned()))
        } else {
            Err(CommandsDigestError)
        }
    }
}

string_value!(CommandsDigest, CommandsDigestError);

/// The commands of a machine as they stand, with what a person needs to change them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandingCommands {
    /// What each part says.
    #[serde(flatten)]
    pub says: MachineCommands,
    /// What tells whether they are still these.
    pub digest: CommandsDigest,
    /// The changes that the machine made last for whoever asked in the browser, by the key of each and the
    /// newest at the end.
    pub made: Vec<SendingKey>,
}

/// Why a machine that takes commands from the browser shows none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandsClosed {
    /// It has no file of run settings.
    NoFile,
    /// The file cannot be used as it is. Only the machine's own terminal says why, as that quotes it.
    Unusable,
}

/// Why a machine did not change its commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandsRefusal {
    /// They are no longer those the person was shown. This is how they stand.
    Changed(Box<StandingCommands>),
    /// This cannot be so.
    Field(CommandsFieldRefused),
    /// The change stands in the way of these runs, and the person did not name them all.
    RunsAtWork(RunsInTheWay),
    /// The file is a link, which yw does not write through.
    Linked,
    /// The file could not be written. Only the machine's own terminal says why.
    NotWritten,
}

/// What is asked of a machine about its commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "want", rename_all = "snake_case", deny_unknown_fields)]
pub enum CommandsWant {
    /// To be told what they are.
    Read {
        /// The key of a change of which the page heard nothing, and which it waits for no more: one that
        /// is not made by now is never made, whoever brings it later.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gives_up: Option<SendingKey>,
    },
    /// To have them be so from now on.
    Change {
        /// The name the page gave to this change, by which the machine makes it once.
        key: SendingKey,
        /// The commands the person was shown.
        seen: CommandsDigest,
        /// What they want of them, as they typed it: nobody between the page and the machine can say
        /// that a field cannot be so, so the machine does.
        wanted: Box<CommandsDraft>,
        /// The runs the person was told the change stands in the way of, and makes it all the same.
        #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
        despite: BTreeSet<RunKey>,
    },
}

/// What the machine answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandsAnswer {
    /// The commands are these now: as they were, or as they were asked to be.
    Stands(Box<StandingCommands>),
    /// There is nothing to show or change.
    Closed(CommandsClosed),
    /// Nothing was changed, and why.
    Refused(CommandsRefusal),
}
