//! The graph of the code of one Git checkout: its files as Git tells of them, what was learned of
//! them before, the indexes of builds, and the questions to all of it.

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

mod anchors;
mod asking;
mod base;
mod cache;
mod census;
mod choosing;
mod coverage;
mod documents;
mod error;
mod extractor;
mod fragments;
mod git;
mod graph;
mod handed;
mod holding;
mod local;
pub mod measuring;
mod mismatch;
mod place;
pub mod ports;
mod programs;
mod publishing;
mod questions;
mod restoring;
mod scip;
mod selection;
mod source;
mod status;
mod texts;
mod verify;
mod view;

pub use anchors::{Anchor, AnchorCheck, AnchorReport, Evidence, Examined, Part, Verdict};
pub use asking::{Asking, Limits};
pub use census::{Adapter, Census};
pub use coverage::Observed;
pub use error::{Error, Result};
pub use git::{Distance, History, Order};
pub use graph::{Graph, Synchronised, worktree_key};
pub use mismatch::Mismatch;
pub use place::place_in;
pub use publishing::Snapshot;
pub use restoring::{Distrust, Over, PublishedState, RestoreError};
pub use scip::Artifact;
pub use status::{Below, Kept, Reported, Status, Witnessed};
pub use view::View;
pub use yw_code_languages::Languages;
pub use yw_code_model::selection::Exclusion;
