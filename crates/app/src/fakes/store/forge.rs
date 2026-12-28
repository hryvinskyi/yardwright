//! What the forge read and wrote, in the in-memory store: each pull request as last seen, the
//! statuses written, the tags of the comparisons, the default branches and the commits holds
//! name, by project.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::ids::ProjectId;
use yw_domain::item::PullHead;
use yw_domain::pr_status::StatusContext;
use yw_domain::radar::BranchName;
use yw_domain::tracker::{CommitStatus, IssueNumber, PullEnd, TrackerRepo};

use super::MemoryTx;
use crate::ports::{
    ComparedBranch, DefaultBranch, Etag, ForgeRows, ResolvedCommit, SeenPull, StoreResult,
    WrittenStatus,
};

/// A status's key: its project, repository, commit and context.
type StatusKey = (ProjectId, TrackerRepo, CommitSha, StatusContext);

/// A comparison's key: its project, repository, base and branch.
type ComparisonKey = (ProjectId, TrackerRepo, BranchName, BranchName);

/// Everything the forge keeps, of every project.
#[derive(Debug, Clone, Default)]
pub(super) struct ForgeState {
    pulls: BTreeMap<(ProjectId, TrackerRepo, IssueNumber), SeenPull>,
    statuses: BTreeMap<StatusKey, WrittenStatus>,
    comparisons: BTreeMap<ComparisonKey, Etag>,
    default_branches: BTreeMap<(ProjectId, TrackerRepo), DefaultBranch>,
    commits: BTreeMap<(ProjectId, CommitSha), ResolvedCommit>,
}

fn status_key(project: ProjectId, written: &WrittenStatus) -> StatusKey {
    (
        project,
        written.repo.clone(),
        written.sha.clone(),
        written.status.context.clone(),
    )
}

fn comparison_key(
    project: ProjectId,
    repo: &TrackerRepo,
    compared: &ComparedBranch,
) -> ComparisonKey {
    (
        project,
        repo.clone(),
        compared.base.clone(),
        compared.branch.clone(),
    )
}

#[async_trait]
impl ForgeRows for MemoryTx {
    async fn forge_pull(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        number: IssueNumber,
    ) -> StoreResult<Option<SeenPull>> {
        Ok(self
            .work
            .forge
            .pulls
            .get(&(project, repo.clone(), number))
            .cloned())
    }

    async fn put_forge_pull(&mut self, project: ProjectId, seen: &SeenPull) -> StoreResult<()> {
        self.work.forge.pulls.insert(
            (project, seen.pull.repo.clone(), seen.pull.number),
            seen.clone(),
        );
        Ok(())
    }

    async fn open_forge_pulls(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Vec<SeenPull>> {
        Ok(self
            .work
            .forge
            .pulls
            .iter()
            .filter(|((p, r, _), seen)| *p == project && r == repo && seen.pull.end.is_none())
            .map(|(_, seen)| seen.clone())
            .collect())
    }

    async fn forge_heads(
        &mut self,
        project: ProjectId,
        pulls: &BTreeSet<(TrackerRepo, IssueNumber)>,
    ) -> StoreResult<Vec<(TrackerRepo, IssueNumber, PullHead)>> {
        let stored = &self.work.forge.pulls;
        Ok(pulls
            .iter()
            .filter_map(|(repo, number)| stored.get(&(project, repo.clone(), *number)))
            .map(|seen| &seen.pull)
            .filter(|pull| pull.end != Some(PullEnd::Closed))
            .map(|pull| {
                let head = PullHead {
                    commit: pull.head_sha.clone(),
                    merged_at: (pull.end).map(|_| pull.merged_at.unwrap_or(pull.updated_at)),
                };
                (pull.repo.clone(), pull.number, head)
            })
            .collect())
    }

    async fn merged_forge_heads(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        merged: &ComparedBranch,
    ) -> StoreResult<Vec<CommitSha>> {
        Ok(self
            .work
            .forge
            .pulls
            .iter()
            .filter(|((p, r, _), _)| *p == project && r == repo)
            .map(|(_, seen)| &seen.pull)
            .filter(|pull| {
                pull.end == Some(PullEnd::Merged)
                    && pull.own_branch().as_ref() == Some(&merged.branch)
                    && pull.base_ref == merged.base.as_str()
            })
            .map(|pull| pull.head_sha.clone())
            .collect())
    }

    async fn forge_statuses_on(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        sha: &CommitSha,
    ) -> StoreResult<Vec<CommitStatus>> {
        Ok(self
            .work
            .forge
            .statuses
            .iter()
            .filter(|((p, r, s, _), _)| *p == project && r == repo && s == sha)
            .map(|(_, written)| written.status.clone())
            .collect())
    }

    async fn put_forge_status(
        &mut self,
        project: ProjectId,
        written: &WrittenStatus,
    ) -> StoreResult<()> {
        self.work
            .forge
            .statuses
            .insert(status_key(project, written), written.clone());
        Ok(())
    }

    async fn forget_forge_status(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        sha: &CommitSha,
        context: &StatusContext,
    ) -> StoreResult<()> {
        self.work
            .forge
            .statuses
            .remove(&(project, repo.clone(), sha.clone(), context.clone()));
        Ok(())
    }

    async fn forget_forge_statuses_on(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        sha: &CommitSha,
    ) -> StoreResult<u64> {
        let statuses = &mut self.work.forge.statuses;
        let kept = statuses.len();
        statuses.retain(|(p, r, s, _), _| *p != project || r != repo || s != sha);
        Ok(u64::try_from(kept - statuses.len()).unwrap_or(u64::MAX))
    }

    async fn forge_statuses_since(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<WrittenStatus>> {
        let mut since: Vec<WrittenStatus> = self
            .work
            .forge
            .statuses
            .iter()
            .filter(|((p, ..), written)| *p == project && written.written_at >= since)
            .map(|(_, written)| written.clone())
            .collect();
        since.sort_by_key(|written| written.written_at);
        Ok(since)
    }

    async fn forge_comparison(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        compared: &ComparedBranch,
    ) -> StoreResult<Option<Etag>> {
        Ok(self
            .work
            .forge
            .comparisons
            .get(&comparison_key(project, repo, compared))
            .cloned())
    }

    async fn put_forge_comparison(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        compared: &ComparedBranch,
        etag: &Etag,
    ) -> StoreResult<()> {
        self.work
            .forge
            .comparisons
            .insert(comparison_key(project, repo, compared), etag.clone());
        Ok(())
    }

    async fn forget_forge_comparisons_except(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        kept: &[ComparedBranch],
    ) -> StoreResult<()> {
        self.work
            .forge
            .comparisons
            .retain(|(p, r, base, branch), _| {
                *p != project
                    || r != repo
                    || kept
                        .iter()
                        .any(|compared| compared.base == *base && compared.branch == *branch)
            });
        Ok(())
    }

    async fn forge_default_branch(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Option<DefaultBranch>> {
        Ok(self
            .work
            .forge
            .default_branches
            .get(&(project, repo.clone()))
            .cloned())
    }

    async fn put_forge_default_branch(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        branch: &DefaultBranch,
    ) -> StoreResult<()> {
        self.work
            .forge
            .default_branches
            .insert((project, repo.clone()), branch.clone());
        Ok(())
    }

    async fn forge_commit(
        &mut self,
        project: ProjectId,
        named: &CommitSha,
    ) -> StoreResult<Option<ResolvedCommit>> {
        Ok(self
            .work
            .forge
            .commits
            .get(&(project, named.clone()))
            .cloned())
    }

    async fn put_forge_commit(
        &mut self,
        project: ProjectId,
        named: &CommitSha,
        resolved: &ResolvedCommit,
    ) -> StoreResult<()> {
        self.work
            .forge
            .commits
            .insert((project, named.clone()), resolved.clone());
        Ok(())
    }
}
