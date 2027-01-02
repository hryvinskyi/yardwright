//! What a Markdown document consists of, where each piece of it stands, and how two changes of it go
//! together.
//!
//! [`Note::read`] parts a text into its metadata, headings, paragraphs and generated regions, and finds what
//! it links to and which code it names. Everything it finds has a place in the text ([`Span`]), and a change
//! is a list of [`Replacement`]s: what nobody changes keeps its bytes.
//!
//! A paragraph is the smallest piece that is judged and changed. [`paired`] says which paragraph of a text is
//! which of the next one, and [`merged`] puts a change onto a text that somebody else changed meanwhile.
//!
//! Nothing here knows where a document is kept, whether what it names is there, or who changes it. Nothing
//! here reads a disk or looks at a clock.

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

mod change;
mod edit;
mod fault;
mod front;
mod lines;
mod link;
mod mention;
mod merge;
mod note;
mod pair;
mod paragraph;
mod place;
mod region;
mod walk;

pub use change::{Replacement, changes_to, place_before, replaced};
pub use edit::{Edit, EditRefused, ParagraphAt, edited, with_edition};
pub use fault::{Fault, FaultKind};
pub use front::{Entry, Front, Value};
pub use link::{Link, LinkKind, Retargeted};
pub use mention::{CodeAddress, Lines, Mention, Said};
pub use merge::{Conflict, Merged, merged};
pub use note::{Note, Part, PartKind, Section};
pub use pair::{Pair, paired};
pub use paragraph::{Fingerprint, Paragraph, ParagraphKind};
pub use place::{Places, Position, Span};
pub use region::{Marks, Region, RegionRefused, regenerated};
pub use walk::Label;

#[cfg(test)]
mod hard_tests;
#[cfg(test)]
mod sample;
