//! A type as far as one file can state it: what other files have to settle stays named in it.

mod call;
#[cfg(test)]
mod call_tests;
mod limits;
#[cfg(test)]
mod limits_tests;

pub use call::{Call, Callee};
pub use limits::{DEEPEST_TERM, MOST_TERM_NODES};

use serde::{Deserialize, Serialize};

use crate::facts::NamePath;
use crate::gaps::GapReason;
use crate::place::Span;

/// How firmly a type is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// The language itself holds the program to it.
    Declared,
    /// It follows from the body of a function that declares no result.
    Inferred,
    /// A comment, a cast or what a library is known to do says so, and nothing checks it. An origin
    /// this version does not know is read as this one.
    #[serde(other)]
    Assumed,
}

impl Origin {
    /// The origin as a person reads it.
    pub const fn words(self) -> &'static str {
        match self {
            Self::Declared => "declared",
            Self::Inferred => "inferred",
            Self::Assumed => "assumed",
        }
    }
}

/// A type, the place that states it, and how firmly.
///
/// It has at most [`MOST_TERM_NODES`] terms in it, itself counted, and lies at most [`DEEPEST_TERM`]
/// deep.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Term {
    /// The type.
    pub kind: TermKind,
    /// Where the file states it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Span>,
    /// How firmly it is known.
    pub origin: Origin,
}

/// What a type is made of.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TermKind {
    /// It is not known, for this reason.
    Unknown(GapReason),
    /// The absence of a value.
    Null,
    /// A type of the language itself.
    Builtin(String),
    /// A declared type.
    Named {
        /// Where it is declared.
        path: NamePath,
        /// What its parameters stand for.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        arguments: Vec<Term>,
    },
    /// A parameter of a generic declaration.
    Parameter {
        /// Its name.
        name: String,
        /// The types it is known to stand under.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        bounds: Vec<NamePath>,
    },
    /// The type of the object whose member is running.
    This,
    /// The type that the type of the running member extends.
    Parent,
    /// The type itself as a value, whose members are the static ones.
    Class(Box<Term>),
    /// A function.
    Function {
        /// What calling it gives.
        result: Box<Term>,
    },
    /// What a call gives.
    ResultOf(Call),
    /// The type of what a name stands for when it is read and not called.
    ValueOf(NamePath),
    /// The type of a member.
    Member {
        /// The type the member is taken of.
        receiver: Box<Term>,
        /// The member's name.
        name: String,
    },
    /// What a collection holds.
    Element(Box<Term>),
    /// What stands at one place of a row of a fixed length, such as a tuple.
    Place {
        /// The type of the row.
        of: Box<Term>,
        /// The place, counted from 0.
        at: u32,
    },
    /// What waiting for a value gives.
    Awaited(Box<Term>),
    /// One of several types.
    Union(Vec<Term>),
    /// What a check leaves of a type when it takes a part away.
    Without {
        /// The type before the check.
        term: Box<Term>,
        /// The part that the check takes away.
        removed: Box<Term>,
    },
    /// What a check leaves of a type when it keeps only a part.
    Only {
        /// The type before the check.
        term: Box<Term>,
        /// The part that the check keeps.
        kept: Box<Term>,
    },
    /// A type seen as one of the contracts that it fulfils: its members are those of the contract.
    AsContract {
        /// The type.
        of: Box<Term>,
        /// The contract.
        contract: Box<Term>,
    },
}
