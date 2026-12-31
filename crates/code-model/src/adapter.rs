//! What a program outside is asked about code and what it may answer: the contract, version 1.
//!
//! The two sides send JSON-RPC 2.0 over the standard input and output of the program, one JSON text
//! on each line, in UTF-8, at most [`MOST_LINE_BYTES`] a line. The host speaks first, with
//! `initialize`. A column that is counted in units names them as `utf8`, `utf16` or `utf32`.
//!
//! Everything a program says is read as text of a stranger. A path is a `String` until
//! [`RelativePath`](crate::names::RelativePath) took it, and a place is only what the program claims.

mod messages;
#[cfg(test)]
mod tests;

pub use messages::{
    Asked, AskedPlace, FactsVersionAsked, FactsVersionStated, Fault, FetchedFacts, FetchedFile,
    FileAsked, HelloRefused, Host, Incoming, Initialize, Initialized, Located, NotUnderstood,
    OverviewAsked, OverviewStated, Request, Stated, StatedLocation, StatedPlace, faults,
};

use std::fmt;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::digest::Digest;
use crate::facts::GrammarVersion;
use crate::names::AdapterId;

/// The version of the contract. A program that speaks another one is not used.
pub const PROTOCOL: u32 = 1;

/// The longest line that either side sends, in bytes.
pub const MOST_LINE_BYTES: usize = 4 * 1024 * 1024;

/// The longest version that a program states, in bytes.
const MOST_VERSION_BYTES: usize = 100;

/// What a grammar's version begins with when a program outside made the facts.
const BY_A_PROGRAM: &str = "adapter ";

/// What a program can be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    /// The facts of files.
    Facts,
    /// What the name at a place leads to.
    Definition,
    /// The places that name a definition.
    References,
    /// What fulfils a definition.
    Implementations,
    /// What depends on a definition, in whatever way the program knows of.
    Consumers,
    /// A text about the code.
    Overview,
}

impl Operation {
    /// Every operation.
    pub const ALL: [Self; 6] = [
        Self::Facts,
        Self::Definition,
        Self::References,
        Self::Implementations,
        Self::Consumers,
        Self::Overview,
    ];

    /// The operation as settings and messages name it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Facts => "facts",
            Self::Definition => "definition",
            Self::References => "references",
            Self::Implementations => "implementations",
            Self::Consumers => "consumers",
            Self::Overview => "overview",
        }
    }

    /// The operation of a name; none when this version knows no such operation.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|one| one.name() == name)
    }

    /// The method that asks for it.
    pub const fn method(self) -> &'static str {
        match self {
            Self::Facts => "facts/fetch",
            Self::Definition => "definition/at",
            Self::References => "references/of",
            Self::Implementations => "implementations/of",
            Self::Consumers => "consumers/of",
            Self::Overview => "overview",
        }
    }
}

impl fmt::Display for Operation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// The text is not the version of a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("the version of a program is 1 to 100 bytes and holds no control character")]
pub struct VersionRefused;

/// A program outside, as the settings of a machine name it: its id, the version it stated and the mark
/// of what is started.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "Unchecked")]
pub struct AdapterProgram {
    id: AdapterId,
    version: String,
    mark: Digest,
}

/// A program as it is written, before its version is looked at.
#[derive(Deserialize)]
struct Unchecked {
    id: AdapterId,
    version: String,
    mark: Digest,
}

impl TryFrom<Unchecked> for AdapterProgram {
    type Error = VersionRefused;

    fn try_from(written: Unchecked) -> Result<Self, VersionRefused> {
        Self::new(written.id, &written.version, written.mark)
    }
}

impl AdapterProgram {
    /// A program by its three marks.
    ///
    /// # Errors
    /// [`VersionRefused`] when the version is empty, too long or holds a control character.
    pub fn new(id: AdapterId, version: &str, mark: Digest) -> Result<Self, VersionRefused> {
        if version.is_empty()
            || version.len() > MOST_VERSION_BYTES
            || version.chars().any(char::is_control)
        {
            return Err(VersionRefused);
        }
        Ok(Self {
            id,
            version: version.to_owned(),
            mark,
        })
    }

    /// Its id.
    pub const fn id(&self) -> &AdapterId {
        &self.id
    }

    /// The version it stated.
    pub fn version(&self) -> &str {
        &self.version
    }

    /// The version of the grammar of facts that it made. Another program, another version of it and
    /// another mark under the same version each have another one, so that no facts of the one are
    /// taken for those of the other. The mark is a digest of everything that is known to decide what
    /// the program states: its file, and how it is started.
    pub fn grammar(&self) -> GrammarVersion {
        GrammarVersion(format!(
            "{BY_A_PROGRAM}{} {} {}",
            self.id, self.mark, self.version
        ))
    }

    /// The program that made the facts of a grammar; none when it is a grammar of this program's own.
    pub fn of(grammar: &GrammarVersion) -> Option<Self> {
        let mut parts = grammar.0.strip_prefix(BY_A_PROGRAM)?.splitn(3, ' ');
        let id = AdapterId::parse(parts.next()?).ok()?;
        let mark = Digest::parse(parts.next()?).ok()?;
        Self::new(id, parts.next()?, mark).ok()
    }
}
