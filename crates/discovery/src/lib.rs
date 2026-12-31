//! What a project consists of and which commands judge it, by the files that say so.
//!
//! [`look`] gets the names of the project's files and a [`Files`] that opens some of them. It answers with
//! the [`Component`]s it knows, the commands that the project itself or its kind of component names for
//! them, what a person has to decide, and what it did not read. It runs nothing, and a command it answers
//! with is a proposal.
//!
//! A kind of component is one [`ecosystem`]: which files tell of it, what they say, and which commands of a
//! workflow are its own. What nothing here knows can be [`Told`] by another reader.
//!
//! Nothing here reads a disk, starts a program or looks at a clock.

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

mod check_words;
mod documents;
mod ecosystem;
mod found;
mod look;
mod naming;
mod packages;
mod proposals;
mod told;
mod tree;
mod uncovered;
mod wording;
mod workflows;
mod yaml;

pub use ecosystem::is_opened;
pub use found::{
    Certainty, Command, Component, Found, Holds, NotLookedAt, NotRead, Proposal, Question, Runs,
    Source, Stage, Uncovered,
};
pub use look::{Bounds, Files, Project, look};
pub use naming::free_name;
pub use told::{Told, ToldCommand, ToldComponent};
