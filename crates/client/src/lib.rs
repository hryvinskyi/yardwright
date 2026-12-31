//! The client side of yw: the typed HTTP client of its API, a checkout's `.yw.toml`, the
//! branch it is on and the pool of worktrees its git directory declares, the member's credentials,
//! what the client remembers on this machine between runs, and the verified replacement of the
//! installed binary by a newer release.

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

pub mod api;
pub mod branch;
pub mod checkout;
pub mod checkout_token;
pub mod client;
pub mod credentials;
pub mod error;
pub mod git_dirs;
pub mod host_process;
pub mod locations;
pub mod paths;
pub mod private_file;
pub mod sealing;
pub mod server_url;
pub mod state;
pub mod token;
pub mod update;
pub mod verdicts;
pub mod worktree_pool;

mod sse;

pub use client::{Client, ClientOptions, USER_AGENT};
pub use error::{ClientError, ErrorDetails};
