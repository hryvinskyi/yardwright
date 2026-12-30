//! The reads of the ingest and the forge through GitHub's REST interface: a repository's issues
//! and comments since a time, newest change first, with pull requests marked, since GitHub lists
//! them among the issues; its deployments and their statuses; whether one commit is in another;
//! a pull request's merge commit; and a repository's pull requests by update, one pull request
//! with whether it merges cleanly, and the files one changed. A listing sent with a version tag
//! that still holds is answered unchanged.

use std::collections::BTreeSet;

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_app::ports::{
    BoardRow, BranchMeasure, Conditional, ConditionalRead, Deployment, DeploymentState,
    DeploymentStatus, Etag, ForgePull, IssueAt, IssueListing, IssueState, ListedState,
    MOST_PULL_FILES, PullRead, Read, TrackedComment, TrackedIssue, TrackerError, TrackerForge,
    TrackerIngest,
};
use yw_app::tracker_token::TrackerToken;
use yw_domain::commit::CommitSha;
use yw_domain::member::ExternalLogin;
use yw_domain::radar::BranchName;
use yw_domain::run::foreign_line::ForeignLine;
use yw_domain::settings::Board;
use yw_domain::tracker::{CommitStatus, IssueNumber, PullEnd, TrackerRepo, WorkflowRun};

use crate::GitHubTracker;
use crate::issues::PAGE;
use crate::transport::{Call, Fetched, Flow, Listed, decode, unexpected};
use crate::wire::{
    WireComment, WireCompare, WireDeployment, WireDeploymentStatus, WireFile, WireForgePull,
    WireIssue, WirePull, github_time, login, time,
};

/// The name of a listing's state as GitHub takes it.
const fn state_name(state: ListedState) -> &'static str {
    match state {
        ListedState::Open => "open",
        ListedState::Closed => "closed",
        ListedState::All => "all",
    }
}

/// The deployment state GitHub names `name`.
fn deployment_state(name: &str) -> Result<DeploymentState, TrackerError> {
    Ok(match name {
        "success" => DeploymentState::Success,
        "failure" => DeploymentState::Failure,
        "error" => DeploymentState::Error,
        "inactive" => DeploymentState::Inactive,
        "in_progress" => DeploymentState::InProgress,
        "queued" => DeploymentState::Queued,
        "pending" => DeploymentState::Pending,
        _ => return Err(unexpected("a deployment's state")),
    })
}

/// Whether a commit is in another, by how GitHub compares the two: the second is ahead of the
/// first, or the same commit.
fn contained(status: &str) -> Result<bool, TrackerError> {
    match status {
        "ahead" | "identical" => Ok(true),
        "behind" | "diverged" => Ok(false),
        _ => Err(unexpected("a comparison of commits")),
    }
}

/// The number at the end of an issue's address.
fn number_in(url: &str) -> Result<IssueNumber, TrackerError> {
    url.rsplit('/')
        .next()
        .and_then(|number| number.parse().ok())
        .and_then(|number| IssueNumber::new(number).ok())
        .ok_or_else(|| unexpected("a comment's issue"))
}

fn issue_of(wire: WireIssue) -> Result<TrackedIssue, TrackerError> {
    Ok(TrackedIssue {
        id: wire.id,
        number: IssueNumber::new(wire.number).map_err(|_| unexpected("an issue's number"))?,
        author: login(wire.user.as_ref()),
        state: if wire.state == "closed" {
            IssueState::Closed
        } else {
            IssueState::Open
        },
        created_at: time(&wire.created_at)?,
        updated_at: time(&wire.updated_at)?,
        pull_request: wire.pull_request.is_some(),
        title: wire.title,
        body: wire.body.unwrap_or_default(),
    })
}

fn comment_of(wire: WireComment) -> Result<TrackedComment, TrackerError> {
    Ok(TrackedComment {
        id: wire.id,
        number: number_in(&wire.issue_url)?,
        author: login(wire.user.as_ref()),
        created_at: time(&wire.created_at)?,
        updated_at: time(&wire.updated_at)?,
        on_pull_request: wire.html_url.contains("/pull/"),
        body: wire.body.unwrap_or_default(),
    })
}

/// A pull request of `repo` as yw reads it, and whether it merges cleanly when the answer says.
fn pull_of(
    repo: &TrackerRepo,
    wire: WireForgePull,
) -> Result<(ForgePull, Option<bool>), TrackerError> {
    let merged_at = wire.merged_at.as_deref().map(time).transpose()?;
    let end = match (wire.state.as_str(), merged_at) {
        ("open", _) => None,
        ("closed", Some(_)) => Some(PullEnd::Merged),
        ("closed", None) => Some(PullEnd::Closed),
        _ => return Err(unexpected("a pull request's state")),
    };
    let pull = ForgePull {
        repo: repo.clone(),
        number: IssueNumber::new(wire.number).map_err(|_| unexpected("a pull request's number"))?,
        title: Some(ForeignLine::of(&wire.title)),
        end,
        draft: wire.draft,
        merged_at,
        updated_at: time(&wire.updated_at)?,
        author: login(wire.user.as_ref()),
        head_ref: wire.head.name,
        head_sha: CommitSha::parse(&wire.head.sha)
            .map_err(|_| unexpected("a pull request's head"))?,
        head_repo: wire
            .head
            .repo
            .and_then(|head| TrackerRepo::parse(&head.full_name).ok()),
        base_ref: wire.base.name,
    };
    Ok((pull, wire.mergeable))
}

/// What a listing read, as the answer to a conditional read.
fn conditional<T>(listed: Listed, value: T) -> Read<Conditional<T>> {
    match listed {
        Listed::Unchanged(allowance) => Read {
            value: Conditional::Unchanged,
            allowance,
        },
        Listed::Read { etag, allowance } => Read {
            value: Conditional::Changed { value, etag },
            allowance,
        },
    }
}

impl GitHubTracker {
    /// The listing of `path` with `query`, sent with `etag`, each page read as entries of `T`
    /// and handed to `keep` until it stops.
    async fn list<T: serde::de::DeserializeOwned>(
        &self,
        token: &TrackerToken,
        path: &str,
        query: &[(&str, String)],
        etag: Option<&Etag>,
        what: &str,
        mut keep: impl FnMut(T) -> Result<Flow, TrackerError> + Send,
    ) -> Result<Listed, TrackerError> {
        let mut first = Call::read(self.transport.url(path, query));
        first.etag = etag;
        self.transport
            .listing(token, first, |body| {
                for entry in decode::<Vec<T>>(body, what)? {
                    if keep(entry)? == Flow::Stop {
                        return Ok(Flow::Stop);
                    }
                }
                Ok(Flow::More)
            })
            .await
    }
}

#[async_trait]
impl TrackerIngest for GitHubTracker {
    async fn issues(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        listing: &IssueListing,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<TrackedIssue>> {
        let mut query = vec![
            ("state", state_name(listing.state).to_owned()),
            ("sort", "updated".to_owned()),
            ("direction", "desc".to_owned()),
            ("per_page", PAGE.to_owned()),
        ];
        if let Some(since) = listing.since {
            query.push(("since", github_time(since)));
        }
        let mut issues = Vec::new();
        let listed = self
            .list(
                token,
                &format!("/repos/{repo}/issues"),
                &query,
                etag,
                "a repository's issues",
                |wire: WireIssue| {
                    issues.push(issue_of(wire)?);
                    Ok(Flow::More)
                },
            )
            .await?;
        Ok(conditional(listed, issues))
    }

    async fn comments(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        since: OffsetDateTime,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<TrackedComment>> {
        let query = [
            ("sort", "updated".to_owned()),
            ("direction", "desc".to_owned()),
            ("since", github_time(since)),
            ("per_page", PAGE.to_owned()),
        ];
        let mut comments = Vec::new();
        let listed = self
            .list(
                token,
                &format!("/repos/{repo}/issues/comments"),
                &query,
                etag,
                "a repository's comments",
                |wire: WireComment| {
                    comments.push(comment_of(wire)?);
                    Ok(Flow::More)
                },
            )
            .await?;
        Ok(conditional(listed, comments))
    }

    async fn board_rows(
        &self,
        token: &TrackerToken,
        board: &Board,
    ) -> Result<Read<Vec<BoardRow>>, TrackerError> {
        self.read_rows(token, board).await
    }

    async fn status_actor(
        &self,
        token: &TrackerToken,
        board: &Board,
        issue: &IssueAt,
    ) -> Result<Read<Option<ExternalLogin>>, TrackerError> {
        self.read_status_actor(token, board, issue).await
    }

    async fn deployments(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        since: OffsetDateTime,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<Deployment>> {
        let mut deployments = Vec::new();
        let listed = self
            .list(
                token,
                &format!("/repos/{repo}/deployments"),
                &[("per_page", PAGE.to_owned())],
                etag,
                "a repository's deployments",
                |wire: WireDeployment| {
                    let created_at = time(&wire.created_at)?;
                    if created_at < since {
                        return Ok(Flow::Stop);
                    }
                    deployments.push(Deployment {
                        id: wire.id,
                        environment: wire.environment,
                        sha: CommitSha::parse(&wire.sha).map_err(|_| unexpected("a commit"))?,
                        created_at,
                    });
                    Ok(Flow::More)
                },
            )
            .await?;
        Ok(conditional(listed, deployments))
    }

    async fn deployment_statuses(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        deployment: u64,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<DeploymentStatus>> {
        let mut statuses = Vec::new();
        let listed = self
            .list(
                token,
                &format!("/repos/{repo}/deployments/{deployment}/statuses"),
                &[("per_page", PAGE.to_owned())],
                etag,
                "a deployment's statuses",
                |wire: WireDeploymentStatus| {
                    statuses.push(DeploymentStatus {
                        state: deployment_state(&wire.state)?,
                        created_at: time(&wire.created_at)?,
                    });
                    Ok(Flow::More)
                },
            )
            .await?;
        Ok(conditional(listed, statuses))
    }

    async fn merge_commit(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Option<CommitSha>> {
        let url = self
            .transport
            .url(&format!("/repos/{}/pulls/{}", pull.repo, pull.number), &[]);
        let mut call = Call::read(url);
        call.etag = etag;
        let answer = match self.transport.fetch(token, call).await? {
            Fetched::Unchanged(allowance) => {
                return Ok(Read {
                    value: Conditional::Unchanged,
                    allowance,
                });
            }
            Fetched::Changed(answer) => answer,
        };
        let read: WirePull = decode(&answer.body, "a pull request")?;
        let commit = match (read.merged, read.merge_commit_sha) {
            (true, Some(sha)) => {
                Some(CommitSha::parse(&sha).map_err(|_| unexpected("a merge commit"))?)
            }
            _ => None,
        };
        Ok(Read {
            value: Conditional::Changed {
                value: commit,
                etag: answer.etag,
            },
            allowance: answer.allowance,
        })
    }

    async fn contains(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
        within: &CommitSha,
    ) -> Result<Read<bool>, TrackerError> {
        let url = self.transport.url(
            &format!("/repos/{repo}/compare/{commit}...{within}"),
            &[("per_page", "1".to_owned())],
        );
        let answer = self.transport.rest(token, Call::read(url)).await?;
        let compared: WireCompare = decode(&answer.body, "a comparison of commits")?;
        Ok(Read {
            value: contained(&compared.status)?,
            allowance: answer.allowance,
        })
    }
}

#[async_trait]
impl TrackerForge for GitHubTracker {
    async fn pull_requests(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        state: ListedState,
        floor: Option<OffsetDateTime>,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<ForgePull>> {
        let query = [
            ("state", state_name(state).to_owned()),
            ("sort", "updated".to_owned()),
            ("direction", "desc".to_owned()),
            ("per_page", PAGE.to_owned()),
        ];
        let mut pulls = Vec::new();
        let listed = self
            .list(
                token,
                &format!("/repos/{repo}/pulls"),
                &query,
                etag,
                "a repository's pull requests",
                |wire: WireForgePull| {
                    let (pull, _) = pull_of(repo, wire)?;
                    if floor.is_some_and(|floor| pull.updated_at < floor) {
                        return Ok(Flow::Stop);
                    }
                    pulls.push(pull);
                    Ok(Flow::More)
                },
            )
            .await?;
        Ok(conditional(listed, pulls))
    }

    async fn pull_request(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
        etag: Option<&Etag>,
    ) -> ConditionalRead<PullRead> {
        let url = self
            .transport
            .url(&format!("/repos/{}/pulls/{}", pull.repo, pull.number), &[]);
        let mut call = Call::read(url);
        call.etag = etag;
        let answer = match self.transport.fetch(token, call).await? {
            Fetched::Unchanged(allowance) => {
                return Ok(Read {
                    value: Conditional::Unchanged,
                    allowance,
                });
            }
            Fetched::Changed(answer) => answer,
        };
        let wire: WireForgePull = decode(&answer.body, "a pull request")?;
        let (read, mergeable) = pull_of(&pull.repo, wire)?;
        Ok(Read {
            value: Conditional::Changed {
                value: PullRead {
                    pull: read,
                    mergeable,
                },
                etag: answer.etag,
            },
            allowance: answer.allowance,
        })
    }

    async fn pull_files(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
    ) -> Result<Read<Vec<String>>, TrackerError> {
        let query = [("per_page", PAGE.to_owned())];
        let mut seen = BTreeSet::new();
        let mut files = Vec::new();
        let listed = self
            .list(
                token,
                &format!("/repos/{}/pulls/{}/files", pull.repo, pull.number),
                &query,
                None,
                "a pull request's files",
                |wire: WireFile| {
                    for path in std::iter::once(wire.filename).chain(wire.previous_filename) {
                        if files.len() == MOST_PULL_FILES {
                            return Ok(Flow::Stop);
                        }
                        if seen.insert(path.clone()) {
                            files.push(path);
                        }
                    }
                    Ok(Flow::More)
                },
            )
            .await?;
        let allowance = match listed {
            Listed::Read { allowance, .. } | Listed::Unchanged(allowance) => allowance,
        };
        Ok(Read {
            value: files,
            allowance,
        })
    }

    async fn default_branch(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        etag: Option<&Etag>,
    ) -> ConditionalRead<BranchName> {
        self.read_default_branch(token, repo, etag).await
    }

    async fn compare(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        base: &BranchName,
        branch: &BranchName,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Option<BranchMeasure>> {
        self.read_comparison(token, repo, base, branch, etag).await
    }

    async fn branch_head(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        branch: &BranchName,
    ) -> Result<Read<Option<CommitSha>>, TrackerError> {
        self.read_branch_head(token, repo, branch).await
    }

    async fn resolve_commit(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
    ) -> Result<Read<Option<CommitSha>>, TrackerError> {
        self.read_commit(token, repo, commit).await
    }

    async fn workflow_runs(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
    ) -> Result<Read<Vec<WorkflowRun>>, TrackerError> {
        self.read_runs(token, repo, commit).await
    }

    async fn write_status(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
        status: &CommitStatus,
    ) -> Result<Read<()>, TrackerError> {
        self.post_status(token, repo, commit, status).await
    }
}
