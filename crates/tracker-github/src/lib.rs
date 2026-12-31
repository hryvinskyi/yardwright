//! The GitHub adapter of yw's outside tracker: it opens, finds, comments on and closes issues
//! through GitHub's REST interface, writes and reads a board's rows through its graph interface,
//! and reads what the ingest and the forge need, every call under the token of the member it is
//! made for. It holds no credential of its own.
//!
//! It never retries: each call is sent once and its failure answered as the caller must act on it
//! (see [`yw_app::ports::TrackerError`]), since the caller's schedule is the one place that tries
//! again. Every answer's allowance is read off its headers; the rate-limit endpoint is never
//! called. A board's shape is kept for an hour and read again when a name yw writes is missing
//! from it.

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

mod board;
mod classify;
mod forge;
mod identity;
mod issues;
mod labels;
mod reads;
mod talks;
mod transport;
mod wire;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use thiserror::Error;

use yw_app::ports::Clock;

use crate::board::CachedCatalog;
use crate::transport::Transport;

/// GitHub's public API.
pub const GITHUB_API: &str = "https://api.github.com";

/// The longest a connection to GitHub may take to open.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// The longest a whole call to GitHub may take, its answer read included.
pub const TOTAL_TIMEOUT: Duration = Duration::from_secs(30);

/// Where GitHub is and how long a call to it may take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubSettings {
    /// The base address of its API, such as [`GITHUB_API`]; its graph interface is at
    /// `<api>/graphql`.
    pub api: String,
    /// The longest a connection may take to open.
    pub connect_timeout: Duration,
    /// The longest a whole call may take, unless the caller gives a shorter deadline.
    pub total_timeout: Duration,
}

impl GitHubSettings {
    /// GitHub at `api`, with [`CONNECT_TIMEOUT`] and [`TOTAL_TIMEOUT`].
    pub fn new(api: &str) -> Self {
        Self {
            api: api.to_owned(),
            connect_timeout: CONNECT_TIMEOUT,
            total_timeout: TOTAL_TIMEOUT,
        }
    }
}

/// Why the adapter could not be built. No variant quotes a configured value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum GitHubError {
    /// The API address is not an `http://` or `https://` URL.
    #[error("the address of GitHub's API is an http:// or https:// URL")]
    Api,
    /// The HTTP client could not be set up.
    #[error("the HTTP client that reaches GitHub could not be set up")]
    HttpClient,
}

/// GitHub, as yw's outside tracker: the issues, comments and boards it writes, the tokens it
/// checks, and the reads of the ingest and the forge.
pub struct GitHubTracker {
    transport: Transport,
    clock: Arc<dyn Clock>,
    catalogs: Mutex<HashMap<String, CachedCatalog>>,
}

impl GitHubTracker {
    /// The adapter for GitHub as `settings` say, counting the time a board's shape is kept and
    /// a limit's end by `clock`.
    ///
    /// # Errors
    /// [`GitHubError`] when the address is not a URL of the web or the client cannot be set up.
    pub fn new(settings: GitHubSettings, clock: Arc<dyn Clock>) -> Result<Self, GitHubError> {
        Ok(Self {
            transport: Transport::new(&settings, clock.clone())?,
            clock,
            catalogs: Mutex::new(HashMap::new()),
        })
    }
}

#[cfg(test)]
mod classify_tests;
