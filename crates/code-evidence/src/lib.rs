//! Where the code is that a text names, and the digest by which a later change of it is seen.
//!
//! - [`Address`] is what somebody wrote: a path, often only the end of one, or the names of a symbol.
//! - [`Resolver`] looks an address up in a graph, and says what its answer rests on.
//!   [`Resolver::reaches`] tells whether one function calls another, with a proof of all that may run there.
//! - [`ReadFile`] gives the same proofs for one file that was read by itself, as of an old commit for which
//!   there is no graph.
//! - [`Proof`] says what was there on one [`Level`]. Two proofs by the same rules are of the same code when
//!   their digests are the same.
//!
//! What a text claims about the code, and who checked it, is known elsewhere. Nothing here reads a file.

#![cfg_attr(
    not(test),
    deny(
        clippy::string_slice,
        clippy::wildcard_enum_match_arm,
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        clippy::cast_sign_loss
    )
)]

mod address;
mod found;
mod in_file;
mod lines;
mod paths;
mod proof;
mod reach;
mod resolver;

pub use address::{Address, Lines};
pub use found::{Doubt, Found, Gone, Ground, Lookup, woken};
pub use in_file::{ReadFile, UnreadPart, called, definition_of, holder, unread_part};
pub use lines::{Passage, passage_of, where_is};
pub use paths::Paths;
pub use proof::{Level, Located, NoProof, Place, PlaceKind, Proof, Rules};
pub use reach::{End, Reach, ReachLookup};
pub use resolver::Resolver;

#[cfg(test)]
mod tests;
