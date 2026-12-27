//! Where a run's pull request lives, and what its text says.

use thiserror::Error;

use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;

/// The forge a repository's pull requests live on, as the person signed in to it.
pub trait Forge {
    /// The open pull request whose head is `branch`, if there is one.
    ///
    /// # Errors
    /// [`ForgeError`] when the forge cannot say.
    fn open_pull_request(&self, branch: &BranchName) -> Result<Option<PrRef>, ForgeError>;

    /// Opens a pull request.
    ///
    /// # Errors
    /// [`ForgeError`] when the forge did not say it opened one, which does not mean it did not.
    fn open(&self, request: &NewPullRequest<'_>) -> Result<PrRef, ForgeError>;

    /// Where a pull request stands.
    ///
    /// # Errors
    /// [`ForgeError`] when the forge cannot say.
    fn state(&self, pull_request: &PrRef) -> Result<PrState, ForgeError>;
}

/// A pull request to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewPullRequest<'a> {
    /// The branch it brings in.
    pub head: &'a BranchName,
    /// The branch it goes into.
    pub base: &'a str,
    /// Its title.
    pub title: &'a str,
    /// Its text.
    pub body: &'a str,
    /// Whether it opens as a draft.
    pub draft: bool,
}

/// Where a pull request stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrState {
    /// It waits for a person.
    Open,
    /// It was merged.
    Merged,
    /// It was closed without a merge.
    Closed,
}

/// Why the forge gave no answer.
#[derive(Debug, Error)]
pub enum ForgeError {
    /// Its program could not be run.
    #[error("{program} could not be run: {source}")]
    NotRun {
        /// The program.
        program: String,
        /// Why.
        source: std::io::Error,
    },
    /// It did not answer in time.
    #[error("{0} did not answer in time")]
    OutOfTime(String),
    /// The client did not start the process that would send a forge write.
    #[error("the forge request was not dispatched: {0}")]
    NotDispatched(Box<ForgeError>),
    /// A temporary read failure exhausted the current retry budget.
    #[error("temporary GitHub failure, please retry after at least {seconds} seconds")]
    RetryAfter {
        /// The last HTTP response status, if available.
        status: Option<u16>,
        /// The minimum delay before another attempt.
        seconds: u64,
    },
    /// GitHub definitively rejected a pull request creation attempt.
    #[error("GitHub returned HTTP {status} before creating the pull request")]
    CreateRefused {
        /// An HTTP status that confirms the request made no change.
        status: u16,
        /// The minimum delay before retrying after a rate limit.
        retry_after: Option<u64>,
    },
    /// It refused.
    #[error("{program} refused: {said}")]
    Refused {
        /// The program.
        program: String,
        /// What it said.
        said: String,
    },
    /// The pull request no longer joins the branches it was published with.
    #[error("{0} refused: the pull request does not match the publication branches")]
    Retargeted(String),
    /// Its answer could not be read.
    #[error("{program} gave an answer that cannot be read: {answer}")]
    Unreadable {
        /// The program.
        program: String,
        /// The answer.
        answer: String,
    },
}
