//! Views of code in SQLite: the files of each view, the facts of those files, the names they declare and
//! use, and what was resolved of them.
//!
//! The facts of a file are kept once, however many views hold it.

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

mod archive;
mod blocks;
mod codec;
mod conditions;
mod connect;
mod documents;
mod error;
mod evidence;
mod facts;
mod kept;
mod key;
mod layout;
mod lean;
mod numbers;
mod packed;
#[cfg(test)]
mod packed_tests;
mod packs;
mod positions;
#[cfg(test)]
mod positions_tests;
mod reader;
mod report;
mod restore;
mod rows;
mod source;
mod squeezed;
mod store;
mod synchronise;
mod texts;
mod touched;
#[cfg(test)]
mod touched_tests;
mod vectors;
mod view;
mod words;

pub use connect::Purpose;
pub use documents::DocumentKey;
pub use error::StoreError;
pub use evidence::{BoundPair, CoveredFile, ObservedRun};
pub use key::{ViewKey, ViewName};
pub use layout::latest_layout;
pub use reader::Reader;
pub use report::{
    Bound, CoveredAt, Pruned, Reanalysis, Reason, Report, SyncReport, ViewStatus, Witness,
};
pub use source::{ExtractError, Extractor, ListedFile, Listing, SourceError, Versions, ViewSource};
pub use store::Store;
pub use view::SeenFiles;
