//! Programs that are plugged in, on the machine they run on: where one lies and whether it is still the
//! same, and a call of it, held to its time. For macOS and Linux, as what ends such a program is; the
//! crate is empty elsewhere.
//!
//! A program that judges or publishes work must not be changed by that work. So it and its manifest lie
//! outside the folders where the work is done, by their real paths, and it is started outside them too. That
//! holds back nothing that runs as the same person: a file that such a program changes is told by its digest.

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
#![cfg(unix)]

mod call;
mod installed;
mod outside;

pub use call::{Call, Called, Fault};
pub use installed::{Installed, NotInstalled, Pin};
pub use outside::{Barred, FileRefused, OutsideFile};
