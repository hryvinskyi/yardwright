//! Runs a WebAssembly module for WASI preview 1 that may read the folders it is given and nothing
//! else.
//!
//! The engine interprets the module and offers it no call that opens a connection or starts a
//! program. What it does offer is narrowed here: a folder is given for reading only, with all that
//! is in it, and what is printed and held in memory has a limit. Nothing here stops a module that
//! does not end. Whoever runs one does it in a process that can be ended.
//!
//! It is empty on systems other than macOS and Linux.

#![cfg(unix)]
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

mod clock;
mod printed;
mod read_only;
mod run;

pub use run::{Fault, Given, Limits, Streams, run};
