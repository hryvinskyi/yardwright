//! Where in the form something is said of, and which rule it breaks, so that a page can say it beside
//! that field.

use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::bounds;
use crate::run::agents::ProfileName;
use crate::run::setup::RunRole;
use crate::run::typed::TextFault;

/// An agent, by where the file names it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentPlace {
    /// The profile that gives it; `None` for the agent of the runs whose profile gives the role none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<ProfileName>,
    /// What it does in a run.
    pub role: RunRole,
}

/// A part of the form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolsPart {
    /// All of it.
    Form,
    /// The tool servers.
    Servers,
    /// The agents.
    Agents,
}

/// A field of a server or of an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolsField {
    /// What a server or a variable is made of.
    Was,
    /// The name of a server.
    Name,
    /// The program of a server.
    Command,
    /// An argument of that program.
    Argument,
    /// The address of a server.
    Url,
    /// The name of a header.
    Header,
    /// The variable that holds the value of a header.
    HeaderVariable,
    /// The name of a variable of an agent.
    Variable,
    /// The value of such a variable.
    Value,
    /// A server that an agent is given.
    Server,
}

impl ToolsField {
    /// The refusal of a field that a row has once, or of all that a row has of it.
    pub(super) const fn refused(self, why: ToolsFault) -> RowRefused {
        RowRefused {
            field: self,
            item: None,
            why,
        }
    }

    /// The refusal of the one at `item` of those that a row has.
    pub(super) const fn refused_at(self, item: usize, why: ToolsFault) -> RowRefused {
        RowRefused {
            field: self,
            item: Some(item),
            why,
        }
    }
}

/// Where in the form something is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolsPlace {
    /// The part.
    pub part: ToolsPart,
    /// The server or the agent in the list as it is wanted, from 0; `None` for the part as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<usize>,
    /// The field of it; `None` for the server or the agent as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<ToolsField>,
    /// Which argument, header, variable or server of an agent it is, from 0; `None` for all of them, and
    /// for a field that there is once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<usize>,
}

/// The rule that something breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolsFault {
    /// It says nothing.
    #[error("it is empty")]
    Empty,
    /// It is longer than it may be.
    #[error("it is too long")]
    Long,
    /// It has a character that cannot stand there.
    #[error("it has a character that cannot stand there")]
    Character,
    /// One before it is the same.
    #[error("one before it has the same name")]
    Twice,
    /// There are more than there may be.
    #[error("there are too many")]
    Many,
    /// All that is typed is longer than what a machine is sent.
    #[error("all of it together is longer than {} KiB", bounds::MAX_BYTES / 1024)]
    Large,
    /// It is a variable that yw, git, a shell or the loader of programs goes by.
    #[error("it is a variable that no agent is given")]
    Reserved,
    /// It has two underscores in a row.
    #[error("it has two underscores in a row")]
    TwoUnderscores,
    /// It has `${`, which is not replaced.
    #[error("it has '${{', and no variable is put in its place")]
    Expands,
    /// It begins with `~`, which only a shell replaces.
    #[error("it begins with '~', which stands for a home directory in a shell alone")]
    HomeDirectory,
    /// It is no address of HTTP.
    #[error("it is no address that begins with http:// or https:// and names a host")]
    NoAddress,
    /// The address has a name or a password to sign in with.
    #[error("it has a name or a password in it")]
    SignIn,
    /// No server has that name.
    #[error("there is no tool server of this name")]
    NoServer,
    /// Only the agent that does the work is given servers.
    #[error("an agent that reviews is given no tool servers")]
    NotForReviewer,
    /// The program of the agent does not take it.
    #[error("the program of this agent does not take it")]
    NotTaken,
    /// The file names no such agent.
    #[error("there is no such agent")]
    NoAgent,
    /// It is made of a row that is not there, or that another one is made of.
    #[error("the row it is made of is not there, or another one is made of it")]
    Was,
    /// Only the file changes it.
    #[error("the file sets it in a way in which it is changed there alone")]
    InFile,
}

impl From<TextFault> for ToolsFault {
    fn from(why: TextFault) -> Self {
        match why {
            TextFault::Empty => Self::Empty,
            TextFault::Long => Self::Long,
            TextFault::Character => Self::Character,
        }
    }
}

/// Something of one server or one agent that cannot be so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("{why}")]
pub struct RowRefused {
    /// The field.
    pub field: ToolsField,
    /// Which one, of a field that there can be several of; `None` for all of them.
    pub item: Option<usize>,
    /// The rule that is broken.
    pub why: ToolsFault,
}

impl RowRefused {
    /// The same, said of the server or the agent at `row` of `part`.
    pub const fn of(self, part: ToolsPart, row: usize) -> ToolsFieldRefused {
        ToolsFieldRefused {
            place: ToolsPlace {
                part,
                row: Some(row),
                field: Some(self.field),
                item: self.item,
            },
            why: self.why,
        }
    }
}

/// Something that cannot be as it was wanted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error, Serialize, Deserialize)]
#[error("{why}")]
pub struct ToolsFieldRefused {
    /// Where it is.
    pub place: ToolsPlace,
    /// Why not.
    pub why: ToolsFault,
}

impl ToolsFieldRefused {
    /// The refusal of `part` as a whole, or of the server or the agent at `row` of it.
    pub const fn whole(part: ToolsPart, row: Option<usize>, why: ToolsFault) -> Self {
        Self {
            place: ToolsPlace {
                part,
                row,
                field: None,
                item: None,
            },
            why,
        }
    }
}
