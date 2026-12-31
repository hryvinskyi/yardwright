//! Leads one publication of one candidate from wherever it stands to its end.

mod leading;
mod ports;

pub use self::ports::{
    Asking, End, Fact, Fault, Ledger, LedgerError, Outside, Pauses, Requested, Same, Sameness,
    Seen, Standing,
};

use std::ops::ControlFlow;

use self::leading::Leading;
use crate::change::Revision;

/// What a run of [`publish`] came to. `E` is the error of its [`Ledger`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Publication<E> {
    /// It ended, and that is recorded.
    Ended(End),
    /// It ended, and the ledger did not answer when it was told. Another run looks again and records it.
    Unrecorded {
        /// How it ended.
        end: End,
        /// What is said of the silence.
        error: E,
    },
    /// What was approved is not what the project would let out now. The program was not asked.
    Outdated {
        /// Each difference, for a person to read.
        what: Vec<String>,
    },
    /// Whether it still is could not be found out. The program was not asked.
    NotCompared {
        /// Why, for a person to read.
        why: String,
    },
    /// Whether a request reached the outside, or what became of it, is not known.
    NotKnown(Doubt),
    /// The request was accepted, and the version did not work in the time it had.
    NotLive {
        /// Where the request can be found.
        reference: String,
        /// Whether the ledger holds that it was accepted.
        is_recorded: bool,
    },
    /// A person asked to stop.
    Stopped,
    /// The ledger does not allow it.
    Denied(E),
    /// The ledger did not answer, and without it nothing may be asked for.
    NoAnswer(E),
}

/// The last that was seen of a publication when it was given up as not known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Doubt {
    /// No answer, or none that can be read or trusted.
    NoAnswer {
        /// What was wrong with it, for a person to read.
        why: String,
    },
    /// Nothing, though it was asked for.
    Absent,
    /// It was begun and not finished, and this run may not ask once more.
    Begun {
        /// The program's words.
        reason: String,
    },
}

/// Leads the publication of the candidate whose commit is `approved`. It looks first, whatever went before,
/// and asks the program to publish once at most: only when a look proves that nothing is there or that what
/// is there has to be finished, and only right after the ledger allowed it. How it ended is said to be so
/// when it is recorded. A run that broke off, was stopped or came to no end is gone on with by another call.
pub fn publish<O, S, L, P>(
    approved: &Revision,
    outside: &mut O,
    same: &mut S,
    ledger: &mut L,
    pauses: &mut P,
) -> Publication<L::Error>
where
    O: Outside,
    S: Same,
    L: Ledger,
    P: Pauses,
{
    match Leading::new(approved, outside, same, ledger, pauses).lead() {
        ControlFlow::Break(publication) => publication,
        ControlFlow::Continue(never) => match never {},
    }
}

#[cfg(test)]
#[path = "publishing_tests.rs"]
mod tests;
