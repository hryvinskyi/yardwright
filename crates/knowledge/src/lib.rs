//! Use cases that find the notes of a project: by words, by meaning and by names, and around one of them.
//!
//! The index by which they are found is apart from the store and holds nothing of its own: [`IndexNotes`] works
//! it out from the notes. It may lag behind them, so whatever it finds is held against the store before it is
//! answered. A note that was changed, moved or removed meanwhile is never shown as it was.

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

mod dependencies;
mod error;
mod excerpt;
mod indexing;
mod links;
mod meanings;
mod progress;
mod question;
mod reading;
mod related;
mod searching;
mod sections;
mod stale;

pub use dependencies::Dependencies;
pub use error::KnowledgeError;
pub use indexing::{IndexNotes, LookedThrough};
pub use links::CheckLinks;
pub use meanings::{Cosines, Meanings, Model, Standing};
pub use question::{MOST_PHRASINGS, Question, QuestionError};
pub use related::{FindRelated, Related, RelatedNotes, Why};
pub use searching::{Coverage, FoundNotes, MeaningUsed, NoteHit, SearchNotes, SearchNotesInput};
pub use stale::{ListStale, ListStaleInput, StaleNotes, StalePart, StaleRow};
pub use yw_note_index::{Found, Index, IndexError, Turn};

#[cfg(test)]
mod indexing_tests;
#[cfg(test)]
mod links_tests;
#[cfg(test)]
mod related_tests;
#[cfg(test)]
mod searching_tests;
#[cfg(test)]
mod testing;
