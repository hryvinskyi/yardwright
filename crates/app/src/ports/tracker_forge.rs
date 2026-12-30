//! What the forge needs from the outside tracker: it reads a repository's pull requests, one pull
//! request with whether it merges cleanly and the files it changed, what a branch changes against its
//! base, a repository's default branch, the full name of a commit and its workflow runs, and writes a
//! commit status.

use std::collections::BTreeSet;

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::member::ExternalLogin;
use yw_domain::paths::RelPath;
use yw_domain::radar::{BaseDistance, BranchName};
use yw_domain::run::foreign_line::ForeignLine;
use yw_domain::tracker::{
    CommitStatus, IssueNumber, PullEnd, TrackerRepo, WorkflowRun, merged_head,
};

use super::tracker_reads::{ConditionalRead, Etag, ListedState, Read};
use super::tracker_writes::{IssueAt, TrackerError};
use crate::tracker_token::TrackerToken;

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
