//! What reading the outside tracker needs from it. Two read it on a schedule: the ingest, which reads a repository's issues and comments, its board's rows and who moved them,
//! a merged pull request's merge commit, its deployments and whether a commit reached one; and
//! the forge, which reads a repository's pull requests, one pull request with whether it merges
//! cleanly and the files it changed, what a branch changes against its base, a repository's
//! default branch, the full name of a commit and its workflow runs, and writes a commit status. What
//! the reviewers of a pull request say is read while a person waits for it.
//! Every answer says what the tracker said was left of the token's allowance, and a read the
//! tracker can answer "unchanged" is sent with the version tag of the answer the caller holds.

use std::collections::BTreeSet;

use async_trait::async_trait;
use thiserror::Error;
use time::{Duration, OffsetDateTime};

use yw_domain::commit::CommitSha;
use yw_domain::member::ExternalLogin;
use yw_domain::paths::RelPath;
use yw_domain::radar::{BaseDistance, BranchName};
use yw_domain::run::foreign_line::ForeignLine;
use yw_domain::settings::Board;
use yw_domain::tracker::{
    AllowanceLeft, CommitStatus, IssueNumber, PullEnd, STATUS_FIELD, TrackerRepo, WorkflowRun,
    merged_head,
};

use super::tracker_writes::{IssueAt, TrackerError};
use crate::tracker_token::TrackerToken;

/// What the tracker said was left of a token's allowance when it answered a call: of the
/// interface the call spent, and nothing of the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Allowance {
    /// What its main interface said is left of its requests, when the call spent that one.
    pub rest: AllowanceLeft,
    /// What its query interface said is left of its points, when the call spent that one.
    pub graphql: AllowanceLeft,
}

impl Allowance {
    /// An answer that said nothing of either allowance.
    pub const UNSAID: Self = Self {
        rest: AllowanceLeft::UNSAID,
        graphql: AllowanceLeft::UNSAID,
    };
}

/// The answer to a call, and what was left of the allowance once it was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read<T> {
    /// The answer.
    pub value: T,
    /// The allowance.
    pub allowance: Allowance,
}

/// The version tag of an answer, handed back with a later read of the same thing so the tracker
/// can answer that nothing changed: a non-empty text of at most 200 visible characters.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Etag(String);

/// Why a text is not a version tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("a version tag is 1 to 200 visible characters")]
pub struct EtagError;

impl Etag {
    /// The most characters a tag has.
    const LONGEST: usize = 200;

    /// Parses a tag as the tracker sent it.
    ///
    /// # Errors
    /// [`EtagError`] for an empty text, one longer than 200 characters, or one with a character
    /// that is not visible ASCII.
    pub fn parse(text: &str) -> Result<Self, EtagError> {
        let shaped = (1..=Self::LONGEST).contains(&text.len())
            && text.bytes().all(|byte| byte.is_ascii_graphic());
        if shaped {
            Ok(Self(text.to_owned()))
        } else {
            Err(EtagError)
        }
    }

    /// The tag.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The answer to a read sent with a version tag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Conditional<T> {
    /// What it reads now, with its version tag when the tracker gave one.
    Changed {
        /// The answer.
        value: T,
        /// Its tag, to send with the next read.
        etag: Option<Etag>,
    },
    /// Nothing changed since the answer whose tag was sent.
    Unchanged,
}

/// Whether an issue is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueState {
    /// Open.
    Open,
    /// Closed.
    Closed,
}

/// Which issues a listing holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListedState {
    /// The open ones.
    Open,
    /// The closed ones.
    Closed,
    /// Both.
    All,
}

/// Which issues of a repository to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IssueListing {
    /// Which, by state.
    pub state: ListedState,
    /// Only those changed at this time or later, when given.
    pub since: Option<OffsetDateTime>,
}

/// An issue as the tracker lists it. The tracker lists pull requests among a repository's issues;
/// such an entry is marked as one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedIssue {
    /// The tracker's own id of it, which never changes.
    pub id: u64,
    /// Its number in its repository.
    pub number: IssueNumber,
    /// Its title.
    pub title: String,
    /// Its body; empty when it has none.
    pub body: String,
    /// Who opened it; `None` when the account is gone.
    pub author: Option<ExternalLogin>,
    /// Whether it is open.
    pub state: IssueState,
    /// When it was opened.
    pub created_at: OffsetDateTime,
    /// When it last changed.
    pub updated_at: OffsetDateTime,
    /// Whether it is a pull request.
    pub pull_request: bool,
}

/// A comment on an issue or a pull request, as the tracker lists a repository's comments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedComment {
    /// The tracker's own id of it, which never changes.
    pub id: u64,
    /// The number of the issue or pull request it is on.
    pub number: IssueNumber,
    /// Its text.
    pub body: String,
    /// Who wrote it; `None` when the account is gone.
    pub author: Option<ExternalLogin>,
    /// When it was written.
    pub created_at: OffsetDateTime,
    /// When it last changed.
    pub updated_at: OffsetDateTime,
    /// Whether it is on a pull request rather than an issue.
    pub on_pull_request: bool,
}

/// A row of a board that holds an issue, with the values its fields show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardRow {
    /// The issue's repository.
    pub repo: TrackerRepo,
    /// The issue's number.
    pub number: IssueNumber,
    /// Whether the issue is closed.
    pub closed: bool,
    /// Each field that shows a value, by the field's name: the option's name for a field of
    /// options, the text for a text field.
    pub values: Vec<(String, String)>,
}

impl BoardRow {
    /// The value the field of this name shows, its case aside; `None` when it shows none.
    pub fn value(&self, field: &str) -> Option<&str> {
        let field = field.to_lowercase();
        self.values
            .iter()
            .find(|(name, _)| name.to_lowercase() == field)
            .map(|(_, value)| value.as_str())
    }

    /// The column the row stands in: the value of the board's status field.
    pub fn column(&self) -> Option<&str> {
        self.value(STATUS_FIELD)
    }
}

/// A deployment of a commit to an environment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deployment {
    /// The tracker's id of it.
    pub id: u64,
    /// The environment, as the repository names it.
    pub environment: String,
    /// The commit deployed.
    pub sha: CommitSha,
    /// When it was made.
    pub created_at: OffsetDateTime,
}

/// Where a deployment stands, as one of its statuses says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeploymentState {
    /// It succeeded.
    Success,
    /// It failed.
    Failure,
    /// It could not run.
    Error,
    /// A later deployment replaced it.
    Inactive,
    /// It is running.
    InProgress,
    /// It waits to run.
    Queued,
    /// It was made and nothing ran yet.
    Pending,
}

/// One status of a deployment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeploymentStatus {
    /// Where it stood.
    pub state: DeploymentState,
    /// Since when.
    pub created_at: OffsetDateTime,
}

/// The answer to a read sent with a version tag, and the allowance left.
pub type ConditionalRead<T> = Result<Read<Conditional<T>>, TrackerError>;

/// What the ingest reads from the outside tracker, with a member's token.
#[async_trait]
pub trait TrackerIngest: Send + Sync {
    /// The issues of `repo` that `listing` names, pull requests among them marked as such, newest
    /// change first; unchanged when `etag` still holds.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked.
    async fn issues(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        listing: &IssueListing,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<TrackedIssue>>;

    /// The comments on the issues and pull requests of `repo` changed at `since` or later, newest
    /// change first; unchanged when `etag` still holds.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked.
    async fn comments(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        since: OffsetDateTime,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<TrackedComment>>;

    /// Every row of `board` that holds an issue, with its values.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked, or a row shows more values than one
    /// answer carries.
    async fn board_rows(
        &self,
        token: &TrackerToken,
        board: &Board,
    ) -> Result<Read<Vec<BoardRow>>, TrackerError>;

    /// Who last moved the row of `issue` on `board` from one column to another; `None` when the
    /// tracker does not say, or the account is gone.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked.
    async fn status_actor(
        &self,
        token: &TrackerToken,
        board: &Board,
        issue: &IssueAt,
    ) -> Result<Read<Option<ExternalLogin>>, TrackerError>;

    /// The deployments of `repo` made at `since` or later, newest first; unchanged when `etag`
    /// still holds.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked.
    async fn deployments(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        since: OffsetDateTime,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<Deployment>>;

    /// The statuses of deployment `deployment` of `repo`, newest first. Unchanged when `etag`
    /// still holds.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked.
    async fn deployment_statuses(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        deployment: u64,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<DeploymentStatus>>;

    /// The commit pull request `pull` was merged as; `None` while it is not merged. Unchanged
    /// when `etag` still holds.
    ///
    /// # Errors
    /// [`TrackerError`]; [`TrackerError::Refused`] when the number names no pull request.
    async fn merge_commit(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Option<CommitSha>>;

    /// Whether `commit` is contained in `within` in `repo`: `within` is that commit, or one made
    /// after it on its line.
    ///
    /// # Errors
    /// [`TrackerError`]; [`TrackerError::Refused`] when the repository holds either commit not.
    async fn contains(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
        within: &CommitSha,
    ) -> Result<Read<bool>, TrackerError>;
}

/// A pull request as the forge reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForgePull {
    /// Its repository.
    pub repo: TrackerRepo,
    /// Its number.
    pub number: IssueNumber,
    /// Its title; `None` when it was last read before yw kept titles.
    pub title: Option<ForeignLine>,
    /// How it ended; `None` while it is open.
    pub end: Option<PullEnd>,
    /// Whether it is a draft: opened, and not proposed for review yet.
    pub draft: bool,
    /// When it was merged, once it was.
    pub merged_at: Option<OffsetDateTime>,
    /// When it last changed.
    pub updated_at: OffsetDateTime,
    /// The account that opened it; `None` when the account is gone.
    pub author: Option<ExternalLogin>,
    /// The name of its head branch.
    pub head_ref: String,
    /// The commit its head branch stands at.
    pub head_sha: CommitSha,
    /// The repository its head branch lives in; `None` when that repository is gone.
    pub head_repo: Option<TrackerRepo>,
    /// The name of the branch it merges into.
    pub base_ref: String,
}

impl ForgePull {
    /// Its head branch, when that branch lives in its own repository; a fork's branch is not one a
    /// claim works on there.
    pub fn own_branch(&self) -> Option<BranchName> {
        merged_head(&self.repo, self.head_repo.as_ref(), &self.head_ref)
            .and_then(|name| BranchName::parse(name).ok())
    }
}

/// A pull request read alone, with whether it merges cleanly into its base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRead {
    /// The pull request.
    pub pull: ForgePull,
    /// Whether it merges cleanly; `None` while the tracker is still working it out.
    pub mergeable: Option<bool>,
}

/// The most files of a pull request the forge reads, counting both paths of a rename.
pub const MOST_PULL_FILES: usize = 3000;

/// The most workflow runs of one commit the forge reads.
pub const MOST_RUNS: usize = 100;

/// What a branch changes against its base, measured from where it left the base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchMeasure {
    /// The merge base of the branch and its base: the commit the branch left the base at, not the
    /// base's tip.
    pub base_sha: CommitSha,
    /// When that commit was committed.
    pub base_at: OffsetDateTime,
    /// How far the branch and its base went apart.
    pub distance: BaseDistance,
    /// The paths the branch changes, both paths of a rename, at most
    /// [`FootprintReport::MAX_PATHS`](yw_domain::radar::FootprintReport::MAX_PATHS).
    pub paths: BTreeSet<RelPath>,
    /// Whether the tracker listed fewer paths than the branch changes.
    pub truncated: bool,
}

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

/// What the forge reads from the outside tracker and writes there, with a member's token.
#[async_trait]
pub trait TrackerForge: Send + Sync {
    /// The pull requests of `repo` in `state`, the most recently changed first, down to the first
    /// one changed before `floor` (every one when `floor` is `None`); unchanged when `etag` still
    /// holds.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked.
    async fn pull_requests(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        state: ListedState,
        floor: Option<OffsetDateTime>,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<ForgePull>>;

    /// Pull request `pull`, with whether it merges cleanly; unchanged when `etag` still holds.
    ///
    /// # Errors
    /// [`TrackerError`]; [`TrackerError::Refused`] when the number names no pull request.
    async fn pull_request(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
        etag: Option<&Etag>,
    ) -> ConditionalRead<PullRead>;

    /// The paths pull request `pull` changed, both paths of a rename, each once, at most
    /// [`MOST_PULL_FILES`] of them.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked.
    async fn pull_files(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
    ) -> Result<Read<Vec<String>>, TrackerError>;

    /// The branch `repo` merges work into when nothing else says so; unchanged when `etag` still
    /// holds.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked.
    async fn default_branch(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        etag: Option<&Etag>,
    ) -> ConditionalRead<BranchName>;

    /// What `branch` of `repo` changes against `base`, measured from where it left `base`;
    /// `None` when either branch is not there; unchanged when `etag` still holds.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked, or answers without the files.
    async fn compare(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        base: &BranchName,
        branch: &BranchName,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Option<BranchMeasure>>;

    /// The commit `branch` of `repo` stands at; `None` when the repository has no such branch.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked.
    async fn branch_head(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        branch: &BranchName,
    ) -> Result<Read<Option<CommitSha>>, TrackerError>;

    /// The full name of the commit `commit` names in `repo`, perhaps abbreviated; `None` when
    /// the repository holds no such commit.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked.
    async fn resolve_commit(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
    ) -> Result<Read<Option<CommitSha>>, TrackerError>;

    /// The workflow runs `repo` made for the commit of full name `commit`, of every workflow,
    /// newest first, at most [`MOST_RUNS`] of them.
    ///
    /// # Errors
    /// [`TrackerError`] when the tracker cannot be asked.
    async fn workflow_runs(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
    ) -> Result<Read<Vec<WorkflowRun>>, TrackerError>;

    /// Files `status` on commit `commit` of `repo`, in place of the one of its context.
    ///
    /// # Errors
    /// [`TrackerError`] when the status was not written; [`TrackerError::TimedOut`] when the
    /// answer did not come, in which case it may have been.
    async fn write_status(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
        status: &CommitStatus,
    ) -> Result<Read<()>, TrackerError>;
}
