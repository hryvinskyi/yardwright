//! Finds the sections of documents by their words, by the names in them, and by vectors that a model made
//! of them.
//!
//! An [`Index`] has shelves, and nothing of one shelf shows in what is found on another, not even in how much
//! a word counts. A document stands on a shelf with the digest of its text and its [`Section`]s. The index
//! keeps the words and where a section stands, and no text but its opening, of which the vector is made. So a
//! caller reads what it shows from where the texts are kept, and sees there whether they are still the same.
//!
//! A caller that looks at the documents in a way of its own keeps its [`Finding`]s here too, and learns which
//! documents it has to look at again.
//!
//! Everything in the file can be made again. An index that is damaged or of another layout is replaced by an
//! empty one; a file that holds anything else is left alone.
//!
//! Which model makes the vectors, who may read a shelf and what a document is are the caller's business.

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

mod asked;
mod error;
mod file;
mod findings;
mod index;
mod numbers;
mod search;

pub use asked::names_of;
pub use error::IndexError;
pub use findings::{Finding, ListedFinding, Sought, Turn};
pub use index::{Digest, Facts, Index, Opening, Section, Standing};
pub use search::{Direction, Found, Hit, Query};
