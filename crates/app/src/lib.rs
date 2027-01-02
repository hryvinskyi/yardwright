//! Use cases and the ports they need.
//!
//! Each use case is a struct built from [`Dependencies`] with one `execute` method. It opens one
//! unit of work, loads what the domain decides on, decides through `yw-domain`, writes the
//! result and appends one event per change in the same transaction, and wakes the project's
//! followers only after the commit. The ports — the store, the clock, the id and secret generators,
//! the hasher and the notifier — are traits of this crate; the adapters live elsewhere and are
//! injected by the composition roots.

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

pub mod actor;
pub mod asks;
pub mod authority;
pub mod dependencies;
pub mod error;
mod evidence;
pub mod item_facts;
pub mod named;
mod outbox;
pub mod paging;
pub mod ports;
pub mod public_url;
pub mod publishing;
pub mod ranking;
#[cfg(test)]
mod ranking_tests;
pub mod records;
mod run_note_text;
mod source_key;
pub mod token;
pub mod tracker_token;
pub mod use_cases;
pub mod utc_text;
mod work;

#[cfg(any(test, feature = "fakes"))]
pub mod fakes;

pub use actor::Actor;
pub use authority::{AdminAuthority, Operator};
pub use dependencies::Dependencies;
pub use error::{
    AppError, CandidateRefused, DocumentRefused, LabelRefused, MembershipRefused, ProjectRefused,
    ProposalRefusal, RunOrderRefused, RunPictureRefused, RunWordsRefused, SavedTextRefused,
    StatementRefused, TrackerRefused, TrackerTokenRefused, WordPictureRefused,
};
