//! What writing to the outside tracker needs from it: opening an issue and finding one an earlier
//! attempt opened, writing an item's board row, posting a comment and finding one an earlier
//! attempt posted, closing an issue; and reading the shape of a board and whether a token can
//! read a repository.

use async_trait::async_trait;
use thiserror::Error;
use time::{Duration, OffsetDateTime};

use yw_domain::item::Title;
use yw_domain::member::ExternalLogin;
use yw_domain::settings::Board;
use yw_domain::tracker::{
    CloseReason, CommentMarker, IssueLabel, IssueNumber, RowProjection, TrackerRepo,
};

use super::tracker::RefusedReason;
use super::tracker_reads::Read;
use crate::tracker_token::TrackerToken;

/// An issue to open, its marker already in its body.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewIssue {
    /// The repository.
    pub repo: TrackerRepo,
    /// Its title.
    pub title: Title,
    /// Its body, ending with the marker that names its item.
    pub body: String,
    /// The login it is assigned to: the one it is opened under, or nobody while that login is
    /// not known.
    pub assignee: Option<ExternalLogin>,
}

/// An issue of a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IssueAt {
    /// The repository.
    pub repo: TrackerRepo,
    /// Its number there.
    pub number: IssueNumber,
}

/// Why the tracker did not make a write. Each kind is kept apart because each is answered
/// differently: a refusal is not tried again, a refused token waits for its owner, a limit
/// pauses the token, a passing fault is tried again, and a write whose answer never came may have
/// landed.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TrackerError {
    /// The tracker refused the write for good.
    #[error("the tracker refused the write: {reason}")]
    Refused {
        /// What it said, for the log.
        reason: String,
    },
    /// The tracker refused the token.
    #[error("the tracker refused the token")]
    TokenRefused(RefusedReason),
    /// The tracker asked yw to slow down.
    #[error("the tracker asked yw to slow down")]
    RateLimited {
        /// How long it asked yw to wait, when it said: until the allowance starts again when it
        /// was spent, the wait it named otherwise.
        retry_after: Option<Duration>,
        /// Whether its limit on bursts of calls refused the call, rather than its allowance for
        /// the hour being spent; that limit names no time at which it ends.
        secondary: bool,
    },
    /// The tracker failed in a way a later attempt may not.
    #[error("the tracker failed for now: {reason}")]
    Transient {
        /// What failed, for the log.
        reason: String,
    },
    /// The write was sent and no answer came before its deadline: it may have landed.
    #[error("the tracker did not answer in time")]
    TimedOut,
}

/// The outside tracker, written to with a member's token. Each write answers what the tracker
/// said was left of the token's allowance, so the caller can pace the writes that follow.
#[async_trait]
pub trait Tracker: Send + Sync {
    /// Opens `issue`, giving up waiting for the answer after `deadline`.
    ///
    /// # Errors
    /// [`TrackerError`]; [`TrackerError::TimedOut`] when the answer did not come in time, in which
    /// case the issue may exist.
    async fn create_issue(
        &self,
        token: &TrackerToken,
        issue: &NewIssue,
        deadline: Duration,
    ) -> Result<Read<IssueNumber>, TrackerError>;

    /// The issue of `repo` whose body holds `marker`, opened by `creator` at `since` or later.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked.
    async fn find_marked_issue(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        marker: &str,
        creator: &ExternalLogin,
        since: OffsetDateTime,
    ) -> Result<Option<IssueNumber>, TrackerError>;

    /// Writes the board row of `issue` on `board`.
    ///
    /// # Errors
    /// [`TrackerError`] when the write was not made.
    async fn set_fields(
        &self,
        token: &TrackerToken,
        board: &Board,
        issue: &IssueAt,
        row: &RowProjection,
    ) -> Result<Read<()>, TrackerError>;

    /// Posts `body` on `issue`, ending with `marker`.
    ///
    /// # Errors
    /// [`TrackerError`] when the comment was not posted.
    async fn comment(
        &self,
        token: &TrackerToken,
        issue: &IssueAt,
        body: &str,
        marker: &CommentMarker,
    ) -> Result<Read<()>, TrackerError>;

    /// Whether a comment on `issue` written by `author` ends with `marker`; a comment by any
    /// other login does not count, whatever it says.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked.
    async fn find_marked_comment(
        &self,
        token: &TrackerToken,
        issue: &IssueAt,
        marker: &CommentMarker,
        author: &ExternalLogin,
    ) -> Result<bool, TrackerError>;

    /// Closes `issue` as having ended for `reason`; closing a closed issue changes nothing.
    ///
    /// # Errors
    /// [`TrackerError`] when the issue was not closed.
    async fn close(
        &self,
        token: &TrackerToken,
        issue: &IssueAt,
        reason: CloseReason,
    ) -> Result<Read<()>, TrackerError>;

    /// Ensures a repository label is on the issue without changing its other labels.
    /// Answers true when it wrote the label and false when the label was already present.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot confirm the label.
    async fn add_issue_label(
        &self,
        _token: &TrackerToken,
        _issue: &IssueAt,
        _label: &IssueLabel,
    ) -> Result<Read<bool>, TrackerError> {
        Err(TrackerError::Refused {
            reason: "this tracker does not add issue labels".to_owned(),
        })
    }
}

/// Waits between two writes under one token, so the tracker is not sent them faster than it
/// takes them.
#[async_trait]
pub trait Pacer: Send + Sync {
    /// Returns once `wait` has passed.
    async fn wait(&self, wait: Duration);
}

/// A field of a board and the options it offers, as the tracker names them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardField {
    /// Its name.
    pub name: String,
    /// The options it offers; empty for a field that takes any text.
    pub options: Vec<String>,
}

/// A board as the tracker shows it: its fields, the status field holding its columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardShape {
    /// Its fields.
    pub fields: Vec<BoardField>,
}

/// What tracker settings are checked against: the boards and repositories of the outside
/// tracker, as a member's token sees them.
#[async_trait]
pub trait BoardCatalog: Send + Sync {
    /// The shape of `board`.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked, or the token may not read the board.
    async fn board(&self, token: &TrackerToken, board: &Board) -> Result<BoardShape, TrackerError>;

    /// Whether `token` can read `repo`; `false` when the tracker answers that the token sees no
    /// such repository.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked or refuses the token.
    async fn can_read(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
    ) -> Result<bool, TrackerError>;
}
