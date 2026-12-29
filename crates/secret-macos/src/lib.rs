//! What `yw secret` needs of macOS: the vault in a keychain file, the windows and the system's
//! authentication of the person. On another system the crate is empty.
//!
//! AppKit works on the main thread alone, so the host process hands that thread over:
//! [`MainLoop::claim`] splits it into the loop, which `main` runs last, and the handle the windows
//! take. The ports' calls come from other threads and wait there.
//!
//! The authentication is built with Swift, whose runtime a program looks for at the run paths it was
//! linked with. So every crate with a program that links this one prints, for macOS, in its build script
//! `cargo::rustc-link-arg=-Wl,-rpath,/usr/lib/swift`. Without it the program does not start.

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
#![cfg(target_os = "macos")]

mod approval_window;
mod authentication;
mod drawn;
mod keychain_vault;
mod main_thread;
mod output_panel;
mod value_window;
mod widgets;

pub use approval_window::{ApprovalPanel, ApprovalView, ApprovalWindow};
pub use authentication::SystemAuthentication;
pub use keychain_vault::{KeychainVault, PointerStore, Tidied};
pub use main_thread::{MainLoop, MainThread};
pub use output_panel::OutputPanel;
pub use value_window::ValueWindow;
