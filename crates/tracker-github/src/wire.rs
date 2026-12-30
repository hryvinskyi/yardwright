//! GitHub's answers as they arrive, before they are read into yw's values, and the form GitHub
//! takes a time in.

use serde::Deserialize;
use serde_json::Value;
use time::format_description::well_known::Rfc3339;
use time::{OffsetDateTime, UtcOffset};

use yw_app::ports::TrackerError;
use yw_domain::member::ExternalLogin;

use crate::transport::unexpected;

/// An account, as an answer names it.
#[derive(Debug, Deserialize)]
pub(crate) struct WireUser {
    pub login: String,
}

/// An issue or a pull request, as a listing or a read of the issues interface shows it.
#[derive(Debug, Deserialize)]
pub(crate) struct WireIssue {
    pub id: u64,
    pub number: u64,
    #[serde(default)]
    pub title: String,
    pub body: Option<String>,
    pub user: Option<WireUser>,
    pub state: String,
    pub created_at: String,
    pub updated_at: String,
    pub pull_request: Option<Value>,
}

/// A comment, as a listing of a repository's comments shows it.
#[derive(Debug, Deserialize)]
pub(crate) struct WireComment {
    pub id: u64,
    pub body: Option<String>,
    pub user: Option<WireUser>,
    pub created_at: String,
    pub updated_at: String,
    pub html_url: String,
    pub issue_url: String,
}

/// A comment, as a listing of one issue's comments shows it: its text and who wrote it.
#[derive(Debug, Deserialize)]
pub(crate) struct WireBody {
    pub body: Option<String>,
    pub user: Option<WireUser>,
}

/// The number of an issue just opened.
#[derive(Debug, Deserialize)]
pub(crate) struct WireNumber {
    pub number: u64,
}

/// An issue's state, and whether it is a pull request.
#[derive(Debug, Deserialize)]
pub(crate) struct WireState {
    pub state: String,
    pub pull_request: Option<Value>,
}

/// A deployment.
#[derive(Debug, Deserialize)]
pub(crate) struct WireDeployment {
    pub id: u64,
    pub sha: String,
    pub environment: String,
    pub created_at: String,
}

/// A status of a deployment.
#[derive(Debug, Deserialize)]
pub(crate) struct WireDeploymentStatus {
    pub state: String,
    pub created_at: String,
}

/// How one commit stands to another.
#[derive(Debug, Deserialize)]
pub(crate) struct WireCompare {
    pub status: String,
}

/// A pull request's merge.
#[derive(Debug, Deserialize)]
pub(crate) struct WirePull {
    #[serde(default)]
    pub merged: bool,
    pub merge_commit_sha: Option<String>,
}

/// A branch end of a pull request: its name, the commit it stands at, and the repository it lives
/// in, gone when that repository was deleted.
#[derive(Debug, Deserialize)]
pub(crate) struct WireBranch {
    #[serde(rename = "ref")]
    pub name: String,
    pub sha: String,
    pub repo: Option<WireRepo>,
}

/// A repository, as a pull request's branch names it.
#[derive(Debug, Deserialize)]
pub(crate) struct WireRepo {
    pub full_name: String,
}

/// The base a pull request merges into.
#[derive(Debug, Deserialize)]
pub(crate) struct WireBase {
    #[serde(rename = "ref")]
    pub name: String,
}

/// A pull request, as the pulls interface lists or reads it; `mergeable` only a read of one says.
#[derive(Debug, Deserialize)]
pub(crate) struct WireForgePull {
    pub number: u64,
    pub title: String,
    pub state: String,
    #[serde(default)]
    pub draft: bool,
    pub merged_at: Option<String>,
    pub updated_at: String,
    pub user: Option<WireUser>,
    pub head: WireBranch,
    pub base: WireBase,
    #[serde(default)]
    pub mergeable: Option<bool>,
}

/// What a branch changes against its base: how many commits each has that the other does not, where
/// the branch left the base, and the files it changed, which GitHub leaves out of an answer it could
/// not work out.
#[derive(Debug, Deserialize)]
pub(crate) struct WireBranchCompare {
    pub ahead_by: u64,
    pub behind_by: u64,
    pub merge_base_commit: WireCommit,
    pub files: Option<Vec<WireFile>>,
}

/// A branch read alone: the commit it stands at.
#[derive(Debug, Deserialize)]
pub(crate) struct WireBranchAlone {
    pub commit: WireCommit,
}

/// A commit: its full name and, where GitHub gives them, its details.
#[derive(Debug, Deserialize)]
pub(crate) struct WireCommit {
    pub sha: String,
    pub commit: Option<WireCommitDetail>,
}

/// A commit's details: who committed it, and when.
#[derive(Debug, Deserialize)]
pub(crate) struct WireCommitDetail {
    pub committer: Option<WireCommitter>,
}

/// Who committed a commit, and when.
#[derive(Debug, Deserialize)]
pub(crate) struct WireCommitter {
    pub date: Option<String>,
}

/// A repository, as GitHub shows it alone.
#[derive(Debug, Deserialize)]
pub(crate) struct WireRepository {
    pub default_branch: String,
}

/// A page of a commit's workflow runs.
#[derive(Debug, Deserialize)]
pub(crate) struct WireRuns {
    pub workflow_runs: Vec<WireRun>,
}

/// One workflow run.
#[derive(Debug, Deserialize)]
pub(crate) struct WireRun {
    pub id: u64,
    pub name: Option<String>,
    pub path: Option<String>,
    pub status: Option<String>,
    pub conclusion: Option<String>,
    pub created_at: String,
    pub head_sha: String,
}

/// A file a pull request changed, with the path it had before when it was renamed.
#[derive(Debug, Deserialize)]
pub(crate) struct WireFile {
    pub filename: String,
    pub previous_filename: Option<String>,
}

/// The time `text` names, as GitHub writes it (`2026-12-14T10:00:00Z`).
///
/// # Errors
/// [`TrackerError::Transient`] for a text that is not such a time.
pub(crate) fn time(text: &str) -> Result<OffsetDateTime, TrackerError> {
    OffsetDateTime::parse(text, &Rfc3339).map_err(|_| unexpected("a time"))
}

/// `at` as GitHub takes a time: in UTC, to the second.
pub(crate) fn github_time(at: OffsetDateTime) -> String {
    let at = at
        .to_offset(UtcOffset::UTC)
        .replace_nanosecond(0)
        .unwrap_or(at);
    at.format(&Rfc3339).unwrap_or_default()
}

/// The login of `user`, when it is one yw keeps.
pub(crate) fn login(user: Option<&WireUser>) -> Option<ExternalLogin> {
    user.and_then(|user| ExternalLogin::parse(&user.login).ok())
}
