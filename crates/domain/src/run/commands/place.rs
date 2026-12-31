//! Which part, row and field of the commands something is said of, and which rule it breaks, so that a
//! page can say it beside that field.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::CommandsPart;
use crate::run::copied::CopiedPathError;
use crate::run::typed::TextFault;

/// A field of a row of named commands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RowField {
    /// What a person calls the command.
    Name,
    /// The command.
    Command,
    /// The row it is made of.
    Was,
}

/// Where among the commands something is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandsPlace {
    /// The part.
    pub part: CommandsPart,
    /// The row of the part as it is wanted, from 0; `None` for the part as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<usize>,
    /// The field of that row; `None` for the part as a whole and for a row that is one text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<RowField>,
}

/// The rule that something breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandsFault {
    /// It says nothing.
    #[error("it is empty")]
    Empty,
    /// It is longer than it may be.
    #[error("it is too long")]
    Long,
    /// It has a character that cannot stand there.
    #[error("it has a character that cannot stand there")]
    Character,
    /// A row before it says the same.
    #[error("a row before it says the same")]
    Twice,
    /// There are more rows than there may be.
    #[error("there are too many rows")]
    Many,
    /// A run needs one row at least.
    #[error("one row at least has to stay")]
    NoneLeft,
    /// It is made of a row that is not there, or that another one is made of.
    #[error("the row it is made of is not there, or another one is made of it")]
    Was,
    /// Only the file changes it.
    #[error("the file sets it in a way in which it is changed there alone")]
    InFile,
    /// Nothing is copied by it.
    #[error(transparent)]
    Path(CopiedPathError),
}

impl From<TextFault> for CommandsFault {
    fn from(why: TextFault) -> Self {
        match why {
            TextFault::Empty => Self::Empty,
            TextFault::Long => Self::Long,
            TextFault::Character => Self::Character,
        }
    }
}

/// Why a list cannot stand, whichever part it is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("{why}")]
pub struct ListRefused {
    /// The row, from 0; `None` for the list as a whole.
    pub row: Option<usize>,
    /// The field of a row that has several.
    pub field: Option<RowField>,
    /// The rule that is broken.
    pub why: CommandsFault,
}

impl ListRefused {
    /// The refusal of the list as a whole.
    pub(super) const fn whole(why: CommandsFault) -> Self {
        Self {
            row: None,
            field: None,
            why,
        }
    }

    /// The refusal of the text at `row`.
    pub(super) const fn row(row: usize, why: CommandsFault) -> Self {
        Self {
            row: Some(row),
            field: None,
            why,
        }
    }

    /// The refusal of `field` of the command at `row`.
    pub(super) const fn field(row: usize, field: RowField, why: CommandsFault) -> Self {
        Self {
            row: Some(row),
            field: Some(field),
            why,
        }
    }

    /// The same, said of the list `part`.
    pub(super) const fn of(self, part: CommandsPart) -> CommandsFieldRefused {
        CommandsFieldRefused {
            place: CommandsPlace {
                part,
                row: self.row,
                field: self.field,
            },
            why: self.why,
        }
    }
}

/// Something that cannot be as it was wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
#[error("{why}")]
pub struct CommandsFieldRefused {
    /// Where it is.
    pub place: CommandsPlace,
    /// Why not.
    pub why: CommandsFault,
}

impl CommandsFieldRefused {
    /// The refusal of a `part` that is changed in the file alone.
    pub const fn in_file(part: CommandsPart) -> Self {
        ListRefused::whole(CommandsFault::InFile).of(part)
    }

    /// The refusal of the command at `row` of `part`, which is made of a row that is not there or that
    /// another one is made of.
    pub const fn was(part: CommandsPart, row: usize) -> Self {
        ListRefused::field(row, RowField::Was, CommandsFault::Was).of(part)
    }
}
