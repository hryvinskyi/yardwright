//! What the forge reads and writes through GitHub's REST interface: a repository's pull requests by
//! update, one pull request with whether it merges cleanly, and the files one changed; a repository's
//! default branch; what a branch changes against its base, measured from their merge base; the commit a
//! branch stands at; the full name of a commit, perhaps abbreviated; the workflow runs of a commit; and
//! a commit status, written. A read sent with a version tag that still holds is answered unchanged.

use std::collections::BTreeSet;

use async_trait::async_trait;
use reqwest::Method;
use serde::de::DeserializeOwned;
use serde_json::json;
use time::OffsetDateTime;

use yw_app::ports::{
    BranchMeasure, Conditional, ConditionalRead, Etag, ForgePull, IssueAt, ListedState,
    MOST_PULL_FILES, MOST_RUNS, PullRead, Read, TrackerError, TrackerForge,
};
use yw_app::tracker_token::TrackerToken;
use yw_domain::commit::CommitSha;
use yw_domain::paths::RelPath;
use yw_domain::radar::{BaseDistance, BranchName, FootprintReport};
use yw_domain::run::foreign_line::ForeignLine;
use yw_domain::slot::EndWord;
use yw_domain::tracker::{CommitStatus, IssueNumber, PullEnd, TrackerRepo, WorkflowRun};

use crate::GitHubTracker;
use crate::issues::PAGE;
use crate::reads::{conditional, latest_change_first, state_name};
use crate::transport::{Answer, Call, Fetched, Flow, Found, Listed, decode, unexpected};
use crate::wire::{
    WireBranchAlone, WireBranchCompare, WireCommit, WireFile, WireForgePull, WireRepository,
    WireRun, WireRuns, login, time,
};

/// The most files GitHub lists in a comparison; a comparison that lists this many may have more.
const MOST_COMPARED_FILES: usize = 300;

/// The statuses GitHub answers a read of a branch or a commit it does not hold with.
const NOT_FOUND: u16 = 404;
const UNPROCESSABLE: u16 = 422;

/// `name`, a branch's or a commit's, as it is written into a path: every character but letters,
/// digits, `-`, `.`, `_`, `~` and `/` escaped.
fn in_path(name: &str) -> String {
    let mut written = String::with_capacity(name.len());
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            written.push(char::from(byte));
        } else {
            written.push_str(&format!("%{byte:02X}"));
        }
    }
    written
}

/// What a comparison of a branch with its base says it changes.
fn measure_of(compared: WireBranchCompare) -> Result<BranchMeasure, TrackerError> {
    let files = compared.files.ok_or_else(|| TrackerError::Transient {
        reason: "GitHub answered a comparison without its files".to_owned(),
    })?;
    let base = compared.merge_base_commit;
    let base_at = base
        .commit
        .and_then(|detail| detail.committer)
        .and_then(|committer| committer.date)
        .ok_or_else(|| unexpected("a merge base's time"))?;
    let listed = files.len();
    let mut paths = BTreeSet::new();
    for file in files {
        for path in std::iter::once(file.filename).chain(file.previous_filename) {
            if paths.len() == FootprintReport::MAX_PATHS {
                break;
            }
            if let Ok(path) = RelPath::parse(&path) {
                paths.insert(path);
            }
        }
    }
    Ok(BranchMeasure {
        base_sha: CommitSha::parse(&base.sha).map_err(|_| unexpected("a merge base"))?,
        base_at: time(&base_at)?,
        distance: BaseDistance {
            ahead: compared.ahead_by,
            behind: compared.behind_by,
        },
        paths,
        truncated: listed >= MOST_COMPARED_FILES,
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

/// A run as yw reads it.
fn run_of(wire: WireRun) -> Result<WorkflowRun, TrackerError> {
    Ok(WorkflowRun {
        id: wire.id,
        path: wire.path,
        name: wire.name,
        completed: wire.status.as_deref() == Some("completed"),
        conclusion: wire
            .conclusion
            .as_deref()
            .and_then(|word| EndWord::parse(word).ok()),
        created_at: time(&wire.created_at)?,
        head_sha: CommitSha::parse(&wire.head_sha).map_err(|_| unexpected("a run's commit"))?,
    })
}

/// The commit whose full name `sha_of` finds in what was read, if anything was there; `what` names
/// it when GitHub wrote none.
fn named<T>(
    read: Read<Option<T>>,
    sha_of: impl FnOnce(T) -> String,
    what: &str,
) -> Result<Read<Option<CommitSha>>, TrackerError> {
    let value = read
        .value
        .map(|shown| CommitSha::parse(&sha_of(shown)).map_err(|_| unexpected(what)))
        .transpose()?;
    Ok(Read {
        value,
        allowance: read.allowance,
    })
}

/// A conditional answer of what `answer` reads as `T`.
fn changed<T>(answer: Answer, value: T) -> Read<Conditional<T>> {
    Read {
        value: Conditional::Changed {
            value,
            etag: answer.etag,
        },
        allowance: answer.allowance,
    }
}

impl GitHubTracker {
    /// What GitHub answers a read of `path` with, as `T`, described as `what`; `None` when it
    /// answers with one of the statuses in `absent`.
    async fn read_there<T: DeserializeOwned>(
        &self,
        token: &TrackerToken,
        path: &str,
        absent: &[u16],
        what: &str,
    ) -> Result<Read<Option<T>>, TrackerError> {
        let call = Call::read(self.transport.url(path, &[]));
        match self.transport.fetch_or_absent(token, call, absent).await? {
            Found::Absent(allowance) => Ok(Read {
                value: None,
                allowance,
            }),
            Found::There(Fetched::Unchanged(_)) => Err(TrackerError::Transient {
                reason: "GitHub answered unchanged to a read that sent no version tag".to_owned(),
            }),
            Found::There(Fetched::Changed(answer)) => Ok(Read {
                value: Some(decode(&answer.body, what)?),
                allowance: answer.allowance,
            }),
        }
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
        let query = latest_change_first([("state", state_name(state).to_owned())]);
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
        let read = PullRead {
            pull: read,
            mergeable,
        };
        Ok(changed(answer, read))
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
        let mut call = Call::read(self.transport.url(&format!("/repos/{repo}"), &[]));
        call.etag = etag;
        match self.transport.fetch(token, call).await? {
            Fetched::Unchanged(allowance) => Ok(Read {
                value: Conditional::Unchanged,
                allowance,
            }),
            Fetched::Changed(answer) => {
                let shown: WireRepository = decode(&answer.body, "a repository")?;
                let name = BranchName::parse(&shown.default_branch)
                    .map_err(|_| unexpected("a repository's default branch"))?;
                Ok(changed(answer, name))
            }
        }
    }

    async fn compare(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        base: &BranchName,
        branch: &BranchName,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Option<BranchMeasure>> {
        let path = format!(
            "/repos/{repo}/compare/{}...{}",
            in_path(base.as_str()),
            in_path(branch.as_str())
        );
        let mut call = Call::read(self.transport.url(&path, &[("per_page", "1".to_owned())]));
        call.etag = etag;
        match self
            .transport
            .fetch_or_absent(token, call, &[NOT_FOUND])
            .await?
        {
            Found::Absent(allowance) => Ok(Read {
                value: Conditional::Changed {
                    value: None,
                    etag: None,
                },
                allowance,
            }),
            Found::There(Fetched::Unchanged(allowance)) => Ok(Read {
                value: Conditional::Unchanged,
                allowance,
            }),
            Found::There(Fetched::Changed(answer)) => {
                let compared: WireBranchCompare = decode(&answer.body, "a comparison of a branch")?;
                let measure = measure_of(compared)?;
                Ok(changed(answer, Some(measure)))
            }
        }
    }

    async fn branch_head(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        branch: &BranchName,
    ) -> Result<Read<Option<CommitSha>>, TrackerError> {
        let path = format!("/repos/{repo}/branches/{}", in_path(branch.as_str()));
        let read = self
            .read_there(token, &path, &[NOT_FOUND], "a branch")
            .await?;
        named(
            read,
            |shown: WireBranchAlone| shown.commit.sha,
            "a branch's commit",
        )
    }

    async fn resolve_commit(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
    ) -> Result<Read<Option<CommitSha>>, TrackerError> {
        let path = format!("/repos/{repo}/commits/{}", in_path(commit.as_str()));
        let read = self
            .read_there(token, &path, &[NOT_FOUND, UNPROCESSABLE], "a commit")
            .await?;
        named(read, |shown: WireCommit| shown.sha, "a commit")
    }

    async fn workflow_runs(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
    ) -> Result<Read<Vec<WorkflowRun>>, TrackerError> {
        let url = self.transport.url(
            &format!("/repos/{repo}/actions/runs"),
            &[
                ("head_sha", commit.as_str().to_owned()),
                ("per_page", MOST_RUNS.to_string()),
            ],
        );
        let answer = self.transport.rest(token, Call::read(url)).await?;
        let page: WireRuns = decode(&answer.body, "a commit's workflow runs")?;
        let runs = page
            .workflow_runs
            .into_iter()
            .map(run_of)
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Read {
            value: runs,
            allowance: answer.allowance,
        })
    }

    async fn write_status(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
        status: &CommitStatus,
    ) -> Result<Read<()>, TrackerError> {
        let url = self.transport.url(
            &format!("/repos/{repo}/statuses/{}", in_path(commit.as_str())),
            &[],
        );
        let body = json!({
            "state": status.state.key(),
            "description": status.description,
            "context": status.context.as_str(),
        });
        let answer = self
            .transport
            .rest(token, Call::write(Method::POST, url, body))
            .await?;
        Ok(Read {
            value: (),
            allowance: answer.allowance,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::in_path;

    #[test]
    fn a_name_is_written_into_a_path_with_only_its_unsafe_characters_escaped() {
        assert_eq!(in_path("bob/1-refunds_v2.x~"), "bob/1-refunds_v2.x~");
        assert_eq!(in_path("fix#1%"), "fix%231%25");
    }
}
