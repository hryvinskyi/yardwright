//! The rows the store keeps of what the forge read and wrote: each pull request as it was last
//! seen, with the version tag of that answer, the end yw recorded of it and what yw was last told
//! of whether it merges cleanly; the commit statuses written, one per commit and context; the
//! version tag of each branch's last comparison with its base; each repository's default branch;
//! and the commits holds name, resolved.

use std::collections::BTreeSet;

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::ids::ProjectId;
use yw_domain::item::PullHead;
use yw_domain::pr_status::StatusContext;
use yw_domain::radar::BranchName;
use yw_domain::tracker::{CommitStatus, IssueNumber, PullEnd, TrackerRepo};

use super::store::StoreResult;
use super::tracker_forge::ForgePull;
use super::tracker_reads::Etag;

/// A pull request the forge read, with what yw made of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenPull {
    /// The pull request as last read.
    pub pull: ForgePull,
    /// The version tag of the answer it was last read alone from; `None` before it was.
    pub etag: Option<Etag>,
    /// The end yw recorded of it; `None` while it has none recorded.
    pub reported: Option<PullEnd>,
    /// Whether it merges cleanly, as yw was last told; `None` before yw was.
    pub mergeable_told: Option<bool>,
    /// Whether it was recorded on the claims whose work it proposes since it was last opened, by
    /// their holder or by yw.
    pub recorded: bool,
}

/// A commit status the forge wrote, and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenStatus {
    /// The repository.
    pub repo: TrackerRepo,
    /// The commit it is on.
    pub sha: CommitSha,
    /// The status.
    pub status: CommitStatus,
    /// When it was written.
    pub written_at: OffsetDateTime,
}

/// A branch compared with its base.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComparedBranch {
    /// The base it was compared with.
    pub base: BranchName,
    /// The branch.
    pub branch: BranchName,
}

/// A repository's default branch, with the version tag of the answer that named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultBranch {
    /// The branch.
    pub name: BranchName,
    /// The tag; `None` when the tracker gave none.
    pub etag: Option<Etag>,
}

/// Where a commit a hold names lives, and its full name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedCommit {
    /// The first repository that holds it.
    pub repo: TrackerRepo,
    /// Its full name there.
    pub sha: CommitSha,
}

/// What the forge read and wrote.
#[async_trait]
pub trait ForgeRows: Send {
    /// Pull request `number` of `repo`, as last stored.
    async fn forge_pull(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        number: IssueNumber,
    ) -> StoreResult<Option<SeenPull>>;
    /// Stores the pull request in place of the one of its repository and number.
    async fn put_forge_pull(&mut self, project: ProjectId, seen: &SeenPull) -> StoreResult<()>;
    /// Every pull request of `repo` stored as open, by number.
    async fn open_forge_pulls(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Vec<SeenPull>>;
    /// Where each of these pull requests is, for those stored as open or merged, by repository and
    /// number. One merged at a time the tracker did not say was merged when it changed last.
    async fn forge_heads(
        &mut self,
        project: ProjectId,
        pulls: &BTreeSet<(TrackerRepo, IssueNumber)>,
    ) -> StoreResult<Vec<(TrackerRepo, IssueNumber, PullHead)>>;
    /// The head commit of each pull request of `repo` stored as merged from `repo`'s own branch
    /// `merged.branch` into `merged.base`, by number: a fork's branch of that name is another one.
    async fn merged_forge_heads(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        merged: &ComparedBranch,
    ) -> StoreResult<Vec<CommitSha>>;
    /// Every status written on commit `sha` of `repo`, one per context, by context.
    async fn forge_statuses_on(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        sha: &CommitSha,
    ) -> StoreResult<Vec<CommitStatus>>;
    /// Stores the status written in place of the one of its commit and context.
    async fn put_forge_status(
        &mut self,
        project: ProjectId,
        written: &WrittenStatus,
    ) -> StoreResult<()>;
    /// Forgets the status written on commit `sha` of `repo` under `context`.
    async fn forget_forge_status(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        sha: &CommitSha,
        context: &StatusContext,
    ) -> StoreResult<()>;
    /// Forgets every status written on commit `sha` of `repo`, whatever its context; how many
    /// were forgotten.
    async fn forget_forge_statuses_on(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        sha: &CommitSha,
    ) -> StoreResult<u64>;
    /// Every status stored as written at `since` or later, oldest first.
    async fn forge_statuses_since(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<WrittenStatus>>;
    /// The version tag of the last comparison of `compared` in `repo`.
    async fn forge_comparison(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        compared: &ComparedBranch,
    ) -> StoreResult<Option<Etag>>;
    /// Stores the version tag of the last comparison of `compared` in `repo`.
    async fn put_forge_comparison(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        compared: &ComparedBranch,
        etag: &Etag,
    ) -> StoreResult<()>;
    /// Forgets the comparisons of `repo` other than those of `kept`.
    async fn forget_forge_comparisons_except(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        kept: &[ComparedBranch],
    ) -> StoreResult<()>;
    /// The default branch of `repo`, as last read.
    async fn forge_default_branch(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Option<DefaultBranch>>;
    /// Stores the default branch of `repo` in place of the one stored.
    async fn put_forge_default_branch(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        branch: &DefaultBranch,
    ) -> StoreResult<()>;
    /// Where the commit a hold names as `named` was resolved, exactly as named.
    async fn forge_commit(
        &mut self,
        project: ProjectId,
        named: &CommitSha,
    ) -> StoreResult<Option<ResolvedCommit>>;
    /// Stores where the commit a hold names as `named` was resolved.
    async fn put_forge_commit(
        &mut self,
        project: ProjectId,
        named: &CommitSha,
        resolved: &ResolvedCommit,
    ) -> StoreResult<()>;
}
