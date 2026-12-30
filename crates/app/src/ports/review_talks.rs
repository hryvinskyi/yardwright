//! What the reviewers of a pull request say at its lines, read from the outside tracker while a person
//! waits for it.

use async_trait::async_trait;
use time::{Duration, OffsetDateTime};

use yw_domain::member::ExternalLogin;

use super::tracker_reads::Read;
use super::tracker_writes::{IssueAt, TrackerError};
use crate::tracker_token::TrackerToken;

/// The most conversations of a pull request's reviewers that are read: the ones begun last.
pub const MOST_TALKS: u32 = 100;

/// The most comments of one such conversation that are read, from its first on.
pub const MOST_TALK_COMMENTS: u32 = 50;

/// The most characters of one such comment that are read.
pub const MOST_TALK_CHARS: usize = 8_000;

/// The side of a changed line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineSide {
    /// As the file was before the change.
    Old,
    /// As it is now.
    Now,
}

/// A comment a reviewer made at a line of a pull request, or an answer to one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TalkComment {
    /// Who wrote it; `None` when the account is gone.
    pub author: Option<ExternalLogin>,
    /// The first [`MOST_TALK_CHARS`] characters of its text.
    pub body: String,
    /// Whether its text is longer.
    pub cut: bool,
    /// When it was written.
    pub at: OffsetDateTime,
    /// Its address on the tracker.
    pub url: String,
}

/// A conversation reviewers have at a line of a pull request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewTalk {
    /// The file.
    pub path: String,
    /// The side of the line.
    pub side: LineSide,
    /// The line, as it stood when the conversation began if it is gone since; `None` for one about
    /// the whole file.
    pub line: Option<u32>,
    /// The text of the line when the conversation began.
    pub quote: String,
    /// Whether somebody marked it settled.
    pub settled: bool,
    /// Its comments, the first one first.
    pub comments: Vec<TalkComment>,
}

/// The conversations at the lines of a pull request.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReviewTalks {
    /// The last of them, in the order they began.
    pub talks: Vec<ReviewTalk>,
    /// Whether there are others, or comments past the ones read.
    pub more: bool,
}

/// Reads what the reviewers of a pull request say, with a member's token, while a person waits for
/// it.
#[async_trait]
pub trait ReviewReader: Send + Sync {
    /// The conversations at the lines of pull request `pull`, at most [`MOST_TALKS`] of them. The
    /// tracker is waited for no longer than `deadline`.
    ///
    /// # Errors
    /// [`TrackerError`]; [`TrackerError::Refused`] when the number names no pull request.
    async fn review_talks(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
        deadline: Duration,
    ) -> Result<Read<ReviewTalks>, TrackerError>;
}
