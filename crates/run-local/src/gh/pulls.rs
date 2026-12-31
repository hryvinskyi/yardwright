//! The pull requests of a repository: one that is open for a branch, a new one, and what became of it.

use std::time::SystemTime;

use serde::Deserialize;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_domain::review::PrRef;
use yw_run::{Forge, ForgeError, NewPullRequest, PrState};

use super::transport::{Response, query_value, whole_seconds};
use super::{CheckedPrStatus, GhForge, MAX_PAGES};

impl Forge for GhForge {
    fn open_pull_request(&self, branch: &BranchName) -> Result<Option<PrRef>, ForgeError> {
        let (repo, base) = self.target()?;
        let (owner, _) = repo.split_once('/').ok_or_else(|| self.target_error())?;
        let head = query_value(&format!("{owner}:{branch}"));
        let base_filter = query_value(base);
        let budget = self.budget();
        let mut found = None;
        for page in 1..=MAX_PAGES {
            // Keep the request on the original authenticated endpoint even when a Link is supplied.
            let endpoint = format!(
                "repos/{repo}/pulls?state=open&head={head}&base={base_filter}&per_page=100&page={page}"
            );
            let (pulls, more): (Vec<Pull>, _) = self.get(budget, &endpoint)?;
            for pull in pulls {
                if pull.matches(repo, base, branch.as_str()) && pull.state() == Some(PrState::Open)
                {
                    let reference = self.reference(repo, pull.number)?;
                    if found.as_ref().is_some_and(|seen| seen != &reference) {
                        return Err(self
                            .refused("multiple open pull requests match the same base and head"));
                    }
                    found = Some(reference);
                }
            }
            if !more {
                return Ok(found);
            }
        }
        Err(self.unreadable("pull request search exceeded its page limit"))
    }

    fn open(&self, request: &NewPullRequest<'_>) -> Result<PrRef, ForgeError> {
        let pull = self.create(request)?;
        self.reference(self.target()?.0, pull.number)
    }

    fn state(&self, pull_request: &PrRef) -> Result<PrState, ForgeError> {
        self.pull(pull_request)?
            .state()
            .ok_or_else(|| self.unreadable("unrecognized pull request state"))
    }
}

impl GhForge {
    pub(super) fn create(&self, request: &NewPullRequest<'_>) -> Result<Pull, ForgeError> {
        let (repo, base) = self.target()?;
        if base != request.base {
            return Err(self.target_error());
        }
        let endpoint = format!("repos/{repo}/pulls");
        let fields = [
            format!("head={}", request.head),
            format!("base={base}"),
            format!("title={}", request.title),
            format!("body={}", request.body),
        ];
        let mut command = self.request("POST", &endpoint);
        for field in &fields {
            command.args(["--raw-field", field]);
        }
        if request.draft {
            command.args(["--field", "draft=true"]);
        }
        let output = self.sent(command, self.budget(), "POST", None)?;
        let response = Response::parse(&output.stdout);
        if let Some(reply) = response
            .as_ref()
            .filter(|reply| matches!(reply.status, 401 | 403 | 404 | 422 | 429))
        {
            return Err(ForgeError::CreateRefused {
                status: reply.status,
                retry_after: reply.retry_delay(1, SystemTime::now()).map(whole_seconds),
            });
        }
        let Some(reply) = response
            .as_ref()
            .filter(|r| output.success && r.status == 201)
        else {
            return Err(self.failed(response.as_ref()));
        };
        let pull: Pull = self.decode(reply)?;
        if !pull.matches(repo, base, request.head.as_str()) || pull.state() != Some(PrState::Open) {
            return Err(
                self.unreadable("created pull request did not match the requested base and head")
            );
        }
        Ok(pull)
    }

    pub(super) fn pull(&self, pull_request: &PrRef) -> Result<Pull, ForgeError> {
        let repo = pull_request.repo_path();
        let number = pull_request.number();
        if repo.split('/').count() != 2 {
            return Err(self.unreadable("invalid GitHub pull request repository"));
        }
        let endpoint = format!("repos/{repo}/pulls/{number}");
        let (pull, _): (Pull, _) = self.get(self.budget(), &endpoint)?;
        if !pull.is(repo, number) {
            return Err(
                self.unreadable("pull request response did not match the requested reference")
            );
        }
        Ok(pull)
    }

    pub(super) fn reference(&self, repo: &str, number: u64) -> Result<PrRef, ForgeError> {
        PrRef::parse(&format!("{repo}#{number}"))
            .map_err(|_| self.unreadable("invalid pull request reference"))
    }
}

#[derive(Deserialize)]
pub(super) struct Pull {
    pub(super) number: u64,
    state: String,
    #[serde(deserialize_with = "Deserialize::deserialize")]
    merged_at: Option<String>,
    pub(super) base: PullBranch,
    pub(super) head: PullBranch,
    #[serde(default)]
    pub(super) draft: bool,
}

impl Pull {
    pub(super) fn state(&self) -> Option<PrState> {
        self.checked_status().map(CheckedPrStatus::state)
    }

    pub(super) fn checked_status(&self) -> Option<CheckedPrStatus> {
        match (self.state.as_str(), self.merged_at.as_deref()) {
            ("open", None) => Some(CheckedPrStatus::Open),
            ("closed", None) => Some(CheckedPrStatus::Closed),
            ("closed", Some(time)) => OffsetDateTime::parse(time, &Rfc3339)
                .ok()
                .map(CheckedPrStatus::Merged),
            _ => None,
        }
    }

    pub(super) fn is(&self, repo: &str, number: u64) -> bool {
        self.number == number && self.base.in_repository(repo)
    }

    pub(super) fn matches(&self, repo: &str, base: &str, head: &str) -> bool {
        self.base.branch == base
            && self.head.branch == head
            && self.base.in_repository(repo)
            && self.head.in_repository(repo)
    }
}

#[derive(Deserialize)]
pub(super) struct PullBranch {
    #[serde(rename = "ref")]
    pub(super) branch: String,
    pub(super) sha: Option<CommitSha>,
    pub(super) repo: Option<PullRepository>,
}

impl PullBranch {
    pub(super) fn in_repository(&self, path: &str) -> bool {
        self.repo
            .as_ref()
            .is_some_and(|repo| repo.full_name.eq_ignore_ascii_case(path))
    }
}

#[derive(Deserialize)]
pub(super) struct PullRepository {
    pub(super) full_name: String,
    /// Left out where only the repository is named.
    #[serde(default)]
    pub(super) default_branch: Option<String>,
}
