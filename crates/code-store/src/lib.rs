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
