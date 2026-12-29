//! Search over a project's work items: the use case a member searches with, the similar items the
//! use cases of `yw-app` ask for, and the indexer that keeps the store's index of every item's
//! text and vector up to date with what members change.
//!
//! A search ranks two lists and fuses them by reciprocal rank: the items whose text holds the
//! phrase's words, best match first, and, when matching by meaning is on, the items whose vector
//! lies closest to the phrase's, scanned here over the project's vectors. A vector farther from the
//! phrase's than [`MIN_COSINE`] is not a match. No text is embedded while a transaction is open:
//! the embedding comes first, the reads and the writes after it.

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

mod error;
mod fusion;
mod indexer;
mod ranking;
mod search_items;
mod similarity;
mod text;

pub use error::SearchError;
pub use fusion::{MIN_COSINE, RRF_K};
pub use indexer::{EMBED_BATCH, IndexReport, Indexer};
pub use search_items::{MOST_HITS, MeaningUsed, SearchAnswer, SearchHit, SearchItems};
pub use similarity::{MOST_SIMILAR, StoredSimilarity};
pub use text::NOTES_BUDGET;

#[cfg(test)]
mod fusion_tests;
#[cfg(test)]
mod text_tests;
#[cfg(test)]
mod words_tests;
