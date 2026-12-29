//! The model, the ports, the use cases and the socket's messages of `yw secret`: a program uses a
//! secret, and the agent that asked for the run never sees it.
//!
//! An agent runs arbitrary code as the same user, so five things here are a security boundary:
//!
//! - The key of an operation ([`model::OperationKey`]) decides which runs a person's approval covers:
//!   no two different operations have the same one.
//! - The vault's document ([`model::VaultDocument`]) holds the values and the rules: one that is
//!   damaged, or of a version this build does not know, is an error and never an empty vault.
//! - The redactor ([`model::Redactor`]) takes the values out of what a program wrote before the agent
//!   gets it, in the spellings its documentation lists and in no other.
//! - The journal ([`model::JournalReading`]) is a file the agent can write: what its key does not prove
//!   is not read out of it.
//! - The order of the steps ([`use_cases`]) keeps requests that arrive at once from undoing what a
//!   person decided: nothing starts, and no rule is kept, on what is not true any more.
//!
//! Nothing here does I/O, reads the clock or draws a random number: those are [`ports`], which the
//! adapters implement and the composition roots inject.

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

pub mod model;
pub mod ports;
pub mod use_cases;
pub mod wire;

#[cfg(any(test, feature = "fakes"))]
pub mod fakes;

mod base64;
mod sync;
mod text;
