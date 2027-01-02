//! What is known of code, and the forms in which it is kept, sent and told.
//!
//! - [`facts`] and [`terms`] hold what one file says by itself. A name that only another file can
//!   settle is kept as a question, never as a guess.
//! - [`packages`] and [`interfaces`] hold what manifests and documents state.
//! - [`snapshot`] says which code a graph is of. Two graphs of one identity answer alike.
//! - [`selection`] and [`programs`] say by its path whether a file is read at all.
//! - [`reader`] is the port through which a graph is asked.
//! - [`touched`] says what a changed file may have changed the answers of.
//! - [`recent`] keeps in memory what was read of a graph that stands still.
//! - [`evidence`], [`gaps`] and [`answer`] hold what is told: relations with what they rest on, and
//!   what is not known.
//! - [`publication`] holds what is sent when a snapshot is shared.
//! - [`adapter`] holds what a program outside is asked and what it may answer.
//!
//! Nothing here reads a file, runs a query, knows a grammar or asks for the time.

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

pub mod adapter;
pub mod answer;
pub mod digest;
pub mod evidence;
pub mod facts;
#[cfg(any(test, feature = "fakes"))]
pub mod fakes;
pub mod gaps;
pub mod interfaces;
pub mod names;
pub mod packages;
pub mod place;
pub mod programs;
#[cfg(test)]
mod programs_tests;
pub mod publication;
pub mod reader;
pub mod recent;
#[cfg(test)]
mod recent_tests;
pub mod selection;
#[cfg(test)]
mod selection_tests;
pub mod snapshot;
pub mod terms;
mod text;
pub mod touched;
#[cfg(test)]
mod touched_tests;

#[cfg(test)]
mod digest_tests;
