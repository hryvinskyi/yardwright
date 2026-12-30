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
