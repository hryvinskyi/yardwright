//! Pure domain model: types, value objects and invariants, free of I/O.
//!
//! Every decision here is a function of the values it is given — the current time and every id
//! come in as arguments — and answers with a result value; nothing reads a clock, a random source,
//! a file or the network, and nothing mutates hidden state.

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

pub mod area;
pub mod claim;
pub mod colour;
pub mod commit;
pub mod config_names;
pub mod delivery;
pub mod dependency;
pub mod document;
pub mod edit;
pub mod escalation;
pub mod event;
pub mod first_steps;
pub mod forge;
pub mod grant;
pub mod handle;
pub mod handover;
pub mod hot_rule;
pub mod ids;
pub mod import;
pub mod integration;
pub mod invitation;
pub mod item;
pub mod label;
pub mod member;
pub mod message;
pub mod news;
pub mod notify;
pub mod paths;
pub mod pr_status;
pub mod program;
pub mod project;
pub mod proposal;
pub mod protection;
pub mod push;
pub mod radar;
pub mod ready;
pub mod recipient;
pub mod ref_scheme;
pub mod repo;
pub mod report;
pub mod reservation;
pub mod retention;
pub mod review;
pub mod run;
pub mod saved_text;
pub mod session;
pub mod settings;
pub mod sign_in;
pub mod slot;
pub mod statement;
mod text;
pub mod text_refs;
pub mod tracker;
pub mod wide;
pub mod worktree;

#[cfg(test)]
mod testing;

#[cfg(test)]
mod commit_tests;

#[cfg(test)]
mod retention_tests;
