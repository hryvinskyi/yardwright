//! Stand-ins for the endpoints yw sends to, each on an ephemeral port of the loopback address,
//! for tests: an HTTP endpoint that records every request and answers from a script, a minimal
//! SMTP endpoint that records every mail and can refuse a command, a stand-in for GitHub's API built
//! on the HTTP one, one that accepts connections and never answers, and an address nothing listens
//! on.
//!
//! Each serves from threads of its own until the process ends, so a test may drive it from any
//! runtime or from plain synchronous code. The standard library is used, and a JSON library for
//! the bodies the GitHub stand-in reads and writes.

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

mod github;
mod http;
mod smtp;

use std::io;
use std::net::{SocketAddr, TcpListener};
use std::sync::{Mutex, MutexGuard};

pub use github::{
    BoardWrite, FakeGitHub, GitHubBoardRow, GitHubComment, GitHubIssue, GitHubStatus,
};
pub use http::{FakeHttp, HttpAnswer, HttpRequest, Responder};
pub use smtp::{FakeSmtp, Mail, SmtpCommand};

/// An address that accepts connections and never answers on them. The connections are kept open
/// until the process ends, so a client waits until its own time limit.
///
/// # Errors
/// When no port can be bound.
pub fn silent() -> io::Result<SocketAddr> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    std::thread::spawn(move || {
        let mut open = Vec::new();
        for stream in listener.incoming() {
            open.extend(stream.ok());
        }
    });
    Ok(address)
}

/// An address of the loopback interface nothing listens on, so a connection to it is refused.
///
/// # Errors
/// When no port can be bound.
pub fn unreachable() -> io::Result<SocketAddr> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    drop(listener);
    Ok(address)
}

/// The base URL of an HTTP endpoint at `address`.
pub fn base_url(address: SocketAddr) -> String {
    format!("http://{address}")
}

/// The value behind `mutex`, also after a thread panicked while holding it: what was recorded
/// before stays readable.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
