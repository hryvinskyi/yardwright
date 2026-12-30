//! What the forge read and wrote: the pull requests, each as last read with what yw made of it;
//! the commit statuses written; the tags of the comparisons of claimed branches; the default
//! branches; and the commits slot holds name, resolved.

use std::collections::BTreeSet;

use async_trait::async_trait;
use sqlx::sqlite::SqliteRow;
use time::OffsetDateTime;

use yw_app::ports::{
    ComparedBranch, DefaultBranch, Etag, ForgePull, ForgeRows, ResolvedCommit, SeenPull,
    StoreResult, WrittenStatus,
};
use yw_domain::commit::CommitSha;
use yw_domain::ids::ProjectId;
use yw_domain::item::PullHead;
use yw_domain::member::ExternalLogin;
use yw_domain::pr_status::{PrState, StatusContext};
use yw_domain::radar::BranchName;
use yw_domain::run::foreign_line::ForeignLine;
use yw_domain::tracker::{CommitStatus, IssueNumber, PullEnd, TrackerRepo};

use crate::SqliteTx;
use crate::codec::{Fields, int, json, nanos, opt_nanos};

const PULLS: &str = "tracker_forge_pulls";
const STATUSES: &str = "tracker_forge_statuses";

/// The columns a pull request is read from.
macro_rules! pull_columns {
    () => {
        "repo, number, end_state, merged_at, updated_at, author, head_ref, head_repo, head_sha, \
         base_ref, etag, reported, mergeable_told, draft, \
         recorded, title"
    };
}

fn end(f: &Fields<'_>, column: &str) -> StoreResult<Option<PullEnd>> {
    f.opt_text(column)?
        .map(|key| PullEnd::of_key(&key).ok_or_else(|| f.bad(column, key)))
        .transpose()
}

fn status(f: &Fields<'_>) -> StoreResult<CommitStatus> {
    let state = f.text("state")?;
    Ok(CommitStatus {
        state: PrState::of_key(&state).ok_or_else(|| f.bad("state", &state))?,
        description: f.text("description")?,
        context: f.parse("context", StatusContext::parse)?,
    })
}

fn written(row: &SqliteRow) -> StoreResult<WrittenStatus> {
    let f = Fields::of(row, STATUSES);
    Ok(WrittenStatus {
        repo: f.parse("repo", TrackerRepo::parse)?,
        sha: f.parse("sha", CommitSha::parse)?,
        status: status(&f)?,
        written_at: f.time("written_at")?,
    })
}

fn seen(row: &SqliteRow) -> StoreResult<SeenPull> {
    let f = Fields::of(row, PULLS);
    let number = f.number("number")?;
    let told = match f.opt_int("mergeable_told")? {
        None => None,
        Some(0) => Some(false),
        Some(1) => Some(true),
        Some(other) => return Err(f.bad("mergeable_told", other)),
    };
    Ok(SeenPull {
        pull: ForgePull {
            repo: f.parse("repo", TrackerRepo::parse)?,
            number: IssueNumber::new(number).map_err(|_| f.bad("number", number))?,
            title: f.opt_parse("title", ForeignLine::parse)?,
            end: end(&f, "end_state")?,
            draft: f.flag("draft")?,
            merged_at: f.opt_time("merged_at")?,
            updated_at: f.time("updated_at")?,
            author: f.opt_parse("author", ExternalLogin::parse)?,
            head_ref: f.text("head_ref")?,
            head_repo: f.opt_parse("head_repo", TrackerRepo::parse)?,
            head_sha: f.parse("head_sha", CommitSha::parse)?,
            base_ref: f.text("base_ref")?,
        },
        etag: f.opt_parse("etag", Etag::parse)?,
        reported: end(&f, "reported")?,
        mergeable_told: told,
        recorded: f.flag("recorded")?,
    })
}

#[async_trait]
impl ForgeRows for SqliteTx {
    async fn forge_pull(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        number: IssueNumber,
    ) -> StoreResult<Option<SeenPull>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            pull_columns!(),
            " FROM tracker_forge_pulls WHERE project_id = ?1 AND repo = ?2 AND number = ?3"
        ))
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned())
        .bind(int(number.get())?);
        self.optional(statement)
            .await?
            .as_ref()
            .map(seen)
            .transpose()
    }

    async fn put_forge_pull(&mut self, project: ProjectId, seen: &SeenPull) -> StoreResult<()> {
        let pull = &seen.pull;
        let statement = sqlx::query(
            "INSERT INTO tracker_forge_pulls (project_id, repo, number, end_state, merged_at, \
             updated_at, author, head_ref, head_repo, head_sha, base_ref, etag, reported, \
             mergeable_told, draft, recorded, title) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17) \
             ON CONFLICT (project_id, repo, number) DO UPDATE SET \
             end_state = excluded.end_state, merged_at = excluded.merged_at, \
             updated_at = excluded.updated_at, author = excluded.author, \
             head_ref = excluded.head_ref, head_repo = excluded.head_repo, \
             head_sha = excluded.head_sha, base_ref = excluded.base_ref, etag = excluded.etag, \
             reported = excluded.reported, mergeable_told = excluded.mergeable_told, \
             draft = excluded.draft, recorded = excluded.recorded, title = excluded.title",
        )
        .bind(int(project.get())?)
        .bind(pull.repo.as_str().to_owned())
        .bind(int(pull.number.get())?)
        .bind(pull.end.map(PullEnd::key))
        .bind(opt_nanos(pull.merged_at)?)
        .bind(nanos(pull.updated_at)?)
        .bind(pull.author.as_ref().map(|login| login.as_str().to_owned()))
        .bind(pull.head_ref.clone())
        .bind(pull.head_repo.as_ref().map(|repo| repo.as_str().to_owned()))
        .bind(pull.head_sha.as_str().to_owned())
        .bind(pull.base_ref.clone())
        .bind(seen.etag.as_ref().map(|etag| etag.as_str().to_owned()))
        .bind(seen.reported.map(PullEnd::key))
        .bind(seen.mergeable_told.map(i64::from))
        .bind(i64::from(pull.draft))
        .bind(i64::from(seen.recorded))
        .bind(pull.title.as_ref().map(|title| title.as_str().to_owned()));
        self.run(statement).await?;
        Ok(())
    }

    async fn open_forge_pulls(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Vec<SeenPull>> {
        let statement = sqlx::query(concat!(
            "SELECT ",
            pull_columns!(),
            " FROM tracker_forge_pulls WHERE project_id = ?1 AND repo = ?2 \
             AND end_state IS NULL ORDER BY number"
        ))
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned());
        self.all(statement).await?.iter().map(seen).collect()
    }

    async fn forge_heads(
        &mut self,
        project: ProjectId,
        pulls: &BTreeSet<(TrackerRepo, IssueNumber)>,
    ) -> StoreResult<Vec<(TrackerRepo, IssueNumber, PullHead)>> {
        let asked = pulls
            .iter()
            .map(|(repo, number)| Ok((repo.as_str(), int(number.get())?)))
            .collect::<StoreResult<Vec<(&str, i64)>>>()?;
        let statement = sqlx::query(
            "SELECT p.repo, p.number, p.head_sha, \
              CASE WHEN p.end_state IS NOT NULL THEN coalesce(p.merged_at, p.updated_at) END \
              AS merged_at \
             FROM json_each(?2) AS asked \
             JOIN tracker_forge_pulls p ON p.project_id = ?1 \
              AND p.repo = asked.value ->> 0 AND p.number = asked.value ->> 1 \
             WHERE p.end_state IS NULL OR p.end_state = ?3 ORDER BY p.repo, p.number",
        )
        .bind(int(project.get())?)
        .bind(json(&asked)?)
        .bind(PullEnd::Merged.key());
        self.all(statement)
            .await?
            .iter()
            .map(|row| {
                let f = Fields::of(row, PULLS);
                Ok((
                    f.parse("repo", TrackerRepo::parse)?,
                    IssueNumber::new(f.number("number")?)
                        .map_err(|error| f.bad("number", error))?,
                    PullHead {
                        commit: f.parse("head_sha", CommitSha::parse)?,
                        merged_at: f.opt_time("merged_at")?,
                    },
                ))
            })
            .collect()
    }

    async fn merged_forge_heads(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        merged: &ComparedBranch,
    ) -> StoreResult<Vec<CommitSha>> {
        let statement = sqlx::query(
            "SELECT head_sha FROM tracker_forge_pulls WHERE project_id = ?1 AND repo = ?2 \
             AND end_state = ?3 AND head_repo = repo AND head_ref = ?4 AND base_ref = ?5 \
             ORDER BY number",
        )
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned())
        .bind(PullEnd::Merged.key())
        .bind(merged.branch.as_str().to_owned())
        .bind(merged.base.as_str().to_owned());
        self.all(statement)
            .await?
            .iter()
            .map(|row| Fields::of(row, PULLS).parse("head_sha", CommitSha::parse))
            .collect()
    }

    async fn forge_statuses_on(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        sha: &CommitSha,
    ) -> StoreResult<Vec<CommitStatus>> {
        let statement = sqlx::query(
            "SELECT state, description, context FROM tracker_forge_statuses \
             WHERE project_id = ?1 AND repo = ?2 AND sha = ?3 ORDER BY context",
        )
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned())
        .bind(sha.as_str().to_owned());
        self.all(statement)
            .await?
            .iter()
            .map(|row| status(&Fields::of(row, STATUSES)))
            .collect()
    }

    async fn put_forge_status(
        &mut self,
        project: ProjectId,
        written: &WrittenStatus,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO tracker_forge_statuses (project_id, repo, sha, context, state, \
             description, written_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
             ON CONFLICT (project_id, repo, sha, context) DO UPDATE SET \
             state = excluded.state, description = excluded.description, \
             written_at = excluded.written_at",
        )
        .bind(int(project.get())?)
        .bind(written.repo.as_str().to_owned())
        .bind(written.sha.as_str().to_owned())
        .bind(written.status.context.as_str().to_owned())
        .bind(written.status.state.key())
        .bind(written.status.description.clone())
        .bind(nanos(written.written_at)?);
        self.run(statement).await?;
        Ok(())
    }

    async fn forget_forge_status(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        sha: &CommitSha,
        context: &StatusContext,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "DELETE FROM tracker_forge_statuses \
             WHERE project_id = ?1 AND repo = ?2 AND sha = ?3 AND context = ?4",
        )
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned())
        .bind(sha.as_str().to_owned())
        .bind(context.as_str().to_owned());
        self.run(statement).await?;
        Ok(())
    }

    async fn forget_forge_statuses_on(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        sha: &CommitSha,
    ) -> StoreResult<u64> {
        let statement = sqlx::query(
            "DELETE FROM tracker_forge_statuses WHERE project_id = ?1 AND repo = ?2 AND sha = ?3",
        )
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned())
        .bind(sha.as_str().to_owned());
        self.run(statement).await
    }

    async fn forge_statuses_since(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
    ) -> StoreResult<Vec<WrittenStatus>> {
        let statement = sqlx::query(
            "SELECT repo, sha, context, state, description, written_at \
             FROM tracker_forge_statuses WHERE project_id = ?1 AND written_at >= ?2 \
             ORDER BY written_at, repo, sha, context",
        )
        .bind(int(project.get())?)
        .bind(nanos(since)?);
        self.all(statement).await?.iter().map(written).collect()
    }

    async fn forge_comparison(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        compared: &ComparedBranch,
    ) -> StoreResult<Option<Etag>> {
        let statement = sqlx::query(
            "SELECT etag FROM tracker_forge_comparisons \
             WHERE project_id = ?1 AND repo = ?2 AND base = ?3 AND branch = ?4",
        )
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned())
        .bind(compared.base.as_str().to_owned())
        .bind(compared.branch.as_str().to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(|row| Fields::of(row, "tracker_forge_comparisons").parse("etag", Etag::parse))
            .transpose()
    }

    async fn put_forge_comparison(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        compared: &ComparedBranch,
        etag: &Etag,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO tracker_forge_comparisons (project_id, repo, base, branch, etag) \
             VALUES (?1, ?2, ?3, ?4, ?5) \
             ON CONFLICT (project_id, repo, base, branch) DO UPDATE SET etag = excluded.etag",
        )
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned())
        .bind(compared.base.as_str().to_owned())
        .bind(compared.branch.as_str().to_owned())
        .bind(etag.as_str().to_owned());
        self.run(statement).await?;
        Ok(())
    }

    async fn forget_forge_comparisons_except(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        kept: &[ComparedBranch],
    ) -> StoreResult<()> {
        let kept = json(
            &kept
                .iter()
                .map(|compared| [compared.base.as_str(), compared.branch.as_str()])
                .collect::<Vec<_>>(),
        )?;
        let statement = sqlx::query(
            "DELETE FROM tracker_forge_comparisons WHERE project_id = ?1 AND repo = ?2 \
             AND NOT EXISTS (SELECT 1 FROM json_each(?3) AS kept \
             WHERE kept.value ->> 0 = base AND kept.value ->> 1 = branch)",
        )
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned())
        .bind(kept);
        self.run(statement).await?;
        Ok(())
    }

    async fn forge_default_branch(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
    ) -> StoreResult<Option<DefaultBranch>> {
        let statement = sqlx::query(
            "SELECT default_branch, etag FROM tracker_forge_repos \
             WHERE project_id = ?1 AND repo = ?2",
        )
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(|row| {
                let f = Fields::of(row, "tracker_forge_repos");
                Ok(DefaultBranch {
                    name: f.parse("default_branch", BranchName::parse)?,
                    etag: f.opt_parse("etag", Etag::parse)?,
                })
            })
            .transpose()
    }

    async fn put_forge_default_branch(
        &mut self,
        project: ProjectId,
        repo: &TrackerRepo,
        branch: &DefaultBranch,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO tracker_forge_repos (project_id, repo, default_branch, etag) \
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT (project_id, repo) DO UPDATE SET \
             default_branch = excluded.default_branch, etag = excluded.etag",
        )
        .bind(int(project.get())?)
        .bind(repo.as_str().to_owned())
        .bind(branch.name.as_str().to_owned())
        .bind(branch.etag.as_ref().map(|etag| etag.as_str().to_owned()));
        self.run(statement).await?;
        Ok(())
    }

    async fn forge_commit(
        &mut self,
        project: ProjectId,
        named: &CommitSha,
    ) -> StoreResult<Option<ResolvedCommit>> {
        let statement = sqlx::query(
            "SELECT repo, full_sha FROM tracker_forge_commits \
             WHERE project_id = ?1 AND named_sha = ?2",
        )
        .bind(int(project.get())?)
        .bind(named.as_str().to_owned());
        self.optional(statement)
            .await?
            .as_ref()
            .map(|row| {
                let f = Fields::of(row, "tracker_forge_commits");
                Ok(ResolvedCommit {
                    repo: f.parse("repo", TrackerRepo::parse)?,
                    sha: f.parse("full_sha", CommitSha::parse)?,
                })
            })
            .transpose()
    }

    async fn put_forge_commit(
        &mut self,
        project: ProjectId,
        named: &CommitSha,
        resolved: &ResolvedCommit,
    ) -> StoreResult<()> {
        let statement = sqlx::query(
            "INSERT INTO tracker_forge_commits (project_id, named_sha, repo, full_sha) \
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT (project_id, named_sha) DO UPDATE SET \
             repo = excluded.repo, full_sha = excluded.full_sha",
        )
        .bind(int(project.get())?)
        .bind(named.as_str().to_owned())
        .bind(resolved.repo.as_str().to_owned())
        .bind(resolved.sha.as_str().to_owned());
        self.run(statement).await?;
        Ok(())
    }
}
