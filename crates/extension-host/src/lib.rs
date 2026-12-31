//! Programs and modules that are plugged in, on the machine they run on: where one lies and whether it is
//! still the same, and a call of it, held to its time. For macOS and Linux, as what ends such a program is;
//! the crate is empty elsewhere.
//!
//! A module is run by another program, the host, which is started for each call. A check that is built into
//! the host is called in the same way.
//!
//! A program that judges or publishes work must not be changed by that work. So it and its manifest lie
//! outside the folders where the work is done, by their real paths, and it is started outside them too. So does
//! the host. That holds back nothing that runs as the same person: a manifest, a program or a module that was
//! changed is told by its digest. A host is not, as it can be updated while the work goes on.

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
mod finder;
mod hosted;
mod installed;
mod outside;
mod pin;

pub use call::{Call, Called, Fault};
pub use finder::{BuiltIn, Finder};
pub use hosted::{Host, Hosted, HostedModule, NotTheModule, UNKNOWN_CALL};
pub use installed::{Installed, NotInstalled};
pub use outside::{Barred, FileRefused, OutsideFile};
pub use pin::{MadeOf, Pin};
