//! Questions to a code graph: where a name leads, which type a value has, who uses a definition and what
//! a change of it reaches.
//!
//! Everything here works over the port `GraphReader` of `yw-code-model`. It opens no file, runs no query
//! and reads no clock: how long a question may take comes in as a budget.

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

mod blocks;
mod chains;
mod changes;
mod contents;
mod contracts;
mod delta;
mod engine;
mod error;
mod evaluation;
mod explore;
mod fates;
mod givers;
mod hidden;
mod impact;
mod implementations;
mod inside;
mod limits;
mod linear;
mod lookups;
mod members;
mod modules;
mod names;
mod narrow;
mod packages;
mod pairing;
mod passages;
mod passing;
mod places;
mod proof;
mod question;
mod roots;
mod route;
mod shadows;
mod telling;
mod trail;
mod types;
mod uses;
mod using;
mod values;
mod view;
mod walk;
mod wanted;

#[cfg(test)]
mod tests;

pub use delta::{Delta, FileChange};
pub use engine::{Engine, Hidden, Implementation, Unresolved, Use, Uses};
pub use error::EngineError;
pub use impact::impact;
pub use limits::Limits;
pub use question::Question;
