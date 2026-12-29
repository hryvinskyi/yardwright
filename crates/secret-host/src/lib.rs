//! The host process of `yw secret`: the adapters over files, processes, the journal and the socket, and
//! their composition with the use cases of `yw-secret`.
//!
//! The agent a secret is kept from runs as the same user. It can make, replace, link and delete anything
//! in the directories used here, at any moment. So:
//!
//! - Every directory is opened one step at a time from the home, and every file through the directory it
//!   is in ([`PrivateDirectory`]). No link is followed, and what was opened is checked itself, not what
//!   stands under its name a moment later.
//! - What is read is bounded, and proven by a key of the vault before it is believed.
//! - Nothing here is taken from an environment variable: whoever starts the process chooses those.
//!
//! Such a program can still make a step fail, by taking away what the step needs.
//!
//! The crate is for Unix. Elsewhere it is empty.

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

mod account;
mod binder;
mod descriptors;
mod directory;
mod error;
mod files;
mod handover;
mod host;
mod interpreters;
mod journal;
mod launcher;
mod log;
mod outputs;
mod own_process;
mod places;
mod pointer;
mod processes;
mod server;
mod station;
mod system;

pub use account::Account;
pub use binder::FileBinder;
pub use directory::PrivateDirectory;
pub use error::{Fault, HostError};
pub use host::{End, Host, Limits, Serving, Stop};
pub use journal::JournalFile;
pub use launcher::PrivateRuns;
pub use log::Log;
pub use outputs::SealedOutputs;
pub use own_process::{end_on_signals, keep_no_core_files, say_only_where_a_thread_failed};
pub use places::Places;
pub use pointer::VaultPointer;
pub use processes::KernelProcesses;
pub use system::{SystemClock, SystemRandom};
