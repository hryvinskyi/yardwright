//! What the text of one file says by itself: the facts of source files, by language, and the packages of
//! manifests, by ecosystem.
//!
//! Bytes come in and facts go out. Nothing here reads a file, asks Git or starts a program.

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
