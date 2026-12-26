//! Stand-ins for the outside tracker's reads by the ingest and the forge. Each answers from what
//! the test put in, filtered and ordered as the real adapter promises (by state, by time, newest
//! first), records every call with the token's text, gives every answer the allowance the test
//! set, and answers the next call with the failure the test queued. The version tag of a listing or
//! a comparison changes whenever the test changes what it tells, so a read sent with the current tag
//! is answered unchanged.

use std::collections::VecDeque;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::sync::{Mutex, PoisonError};

use async_trait::async_trait;
use time::{Duration, OffsetDateTime};

use yw_domain::commit::CommitSha;
use yw_domain::member::ExternalLogin;
use yw_domain::radar::BranchName;
use yw_domain::settings::Board;
use yw_domain::tracker::{CommitStatus, TrackerRepo, WorkflowRun};

use crate::fakes::Gate;
use crate::ports::{
    Allowance, BoardRow, BranchMeasure, Conditional, ConditionalRead, Deployment, DeploymentStatus,
    Etag, ForgePull, IssueAt, IssueListing, IssueState, ListedState, MOST_PULL_FILES, MOST_RUNS,
    PullRead, Read, ReviewReader, ReviewTalks, TrackedComment, TrackedIssue, TrackerError,
    TrackerForge, TrackerIngest,
};
use crate::tracker_token::TrackerToken;

/// A read made of a stand-in, with the token's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadCall {
    /// The token.
    pub token: String,
    /// What was read, such as `issues acme/widgets`.
    pub what: String,
    /// The version tag it was sent with.
    pub etag: Option<String>,
}

/// What the ingest's stand-in holds.
#[derive(Debug, Default)]
struct IngestState {
    issues: Vec<(TrackerRepo, TrackedIssue)>,
    comments: Vec<(TrackerRepo, TrackedComment)>,
    rows: Vec<BoardRow>,
    actors: Vec<(IssueAt, ExternalLogin)>,
    deployments: Vec<(TrackerRepo, Deployment)>,
    statuses: Vec<(u64, Vec<DeploymentStatus>)>,
    contained: Vec<(CommitSha, CommitSha)>,
    merged: Vec<(IssueAt, CommitSha)>,
    failures: VecDeque<TrackerError>,
    allowance: Allowance,
    version: u64,
    calls: Vec<ReadCall>,
}

/// The stand-in for what the ingest reads.
#[derive(Debug, Default)]
pub struct FakeIngest {
    state: Mutex<IngestState>,
}

impl FakeIngest {
    fn with<T>(&self, change: impl FnOnce(&mut IngestState) -> T) -> T {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.version += 1;
        change(&mut state)
    }

    /// `repo` holds `issue`, in place of the one of its number.
    pub fn issue(&self, repo: &TrackerRepo, issue: TrackedIssue) {
        self.with(|state| {
            state
                .issues
                .retain(|(held, kept)| held != repo || kept.number != issue.number);
            state.issues.push((repo.clone(), issue));
        });
    }

    /// `repo` holds `comment`.
    pub fn comment(&self, repo: &TrackerRepo, comment: TrackedComment) {
        self.with(|state| state.comments.push((repo.clone(), comment)));
    }

    /// The board holds `row`.
    pub fn row(&self, row: BoardRow) {
        self.with(|state| state.rows.push(row));
    }

    /// `login` last moved the row of `issue`.
    pub fn moved_by(&self, issue: IssueAt, login: ExternalLogin) {
        self.with(|state| {
            state.actors.retain(|(held, _)| *held != issue);
            state.actors.push((issue, login));
        });
    }

    /// `repo` holds `deployment`, with `statuses`, newest first.
    pub fn deployment(
        &self,
        repo: &TrackerRepo,
        deployment: Deployment,
        statuses: Vec<DeploymentStatus>,
    ) {
        self.with(|state| {
            state.statuses.push((deployment.id, statuses));
            state.deployments.push((repo.clone(), deployment));
        });
    }

    /// `commit` is contained in `within`.
    pub fn contains_commit(&self, commit: CommitSha, within: CommitSha) {
        self.with(|state| state.contained.push((commit, within)));
    }

    /// Pull request `pull` was merged as `commit`.
    pub fn merged(&self, pull: IssueAt, commit: CommitSha) {
        self.with(|state| {
            state.merged.retain(|(held, _)| *held != pull);
            state.merged.push((pull, commit));
        });
    }

    /// The next call answers `failure`.
    pub fn fail_next(&self, failure: TrackerError) {
        self.with(|state| state.failures.push_back(failure));
    }

    /// Every answer reports `allowance`.
    pub fn allowance(&self, allowance: Allowance) {
        self.with(|state| state.allowance = allowance);
    }

    /// Every call so far.
    pub fn calls(&self) -> Vec<ReadCall> {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .calls
            .clone()
    }

    /// Records the call and answers its failure, if one is queued, or what `answer` reads.
    fn call<T>(
        &self,
        token: &TrackerToken,
        what: String,
        etag: Option<&Etag>,
        answer: impl FnOnce(&IngestState) -> T,
    ) -> Result<(Read<T>, String), TrackerError> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.calls.push(ReadCall {
            token: token.expose().to_owned(),
            what,
            etag: etag.map(|etag| etag.as_str().to_owned()),
        });
        if let Some(failure) = state.failures.pop_front() {
            return Err(failure);
        }
        let read = Read {
            value: answer(&state),
            allowance: state.allowance,
        };
        Ok((read, format!("v{}", state.version)))
    }
}

/// `read` as a conditional answer under the tag `current`.
fn conditional<T>(
    read: Result<(Read<T>, String), TrackerError>,
    etag: Option<&Etag>,
) -> ConditionalRead<T> {
    let (read, current) = read?;
    if etag.is_some_and(|etag| etag.as_str() == current) {
        return Ok(Read {
            value: Conditional::Unchanged,
            allowance: read.allowance,
        });
    }
    Ok(Read {
        value: Conditional::Changed {
            value: read.value,
            etag: Etag::parse(&current).ok(),
        },
        allowance: read.allowance,
    })
}

/// The tag of a comparison, another one for another measure.
fn tag_of(measure: &BranchMeasure) -> Option<Etag> {
    let mut hasher = DefaultHasher::new();
    format!("{measure:?}").hash(&mut hasher);
    Etag::parse(&format!("m{:x}", hasher.finish())).ok()
}

fn since_ok(at: OffsetDateTime, since: Option<OffsetDateTime>) -> bool {
    since.is_none_or(|since| at >= since)
}

#[async_trait]
impl TrackerIngest for FakeIngest {
    async fn issues(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        listing: &IssueListing,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<TrackedIssue>> {
        let read = self.call(token, format!("issues {repo}"), etag, |state| {
            let mut issues: Vec<TrackedIssue> = state
                .issues
                .iter()
                .filter(|(held, _)| held == repo)
                .map(|(_, issue)| issue)
                .filter(|issue| match listing.state {
                    ListedState::All => true,
                    ListedState::Open => issue.state == IssueState::Open,
                    ListedState::Closed => issue.state == IssueState::Closed,
                })
                .filter(|issue| since_ok(issue.updated_at, listing.since))
                .cloned()
                .collect();
            issues.sort_by_key(|entry| std::cmp::Reverse(entry.updated_at));
            issues
        });
        conditional(read, etag)
    }

    async fn comments(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        since: OffsetDateTime,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<TrackedComment>> {
        let read = self.call(token, format!("comments {repo}"), etag, |state| {
            let mut comments: Vec<TrackedComment> = state
                .comments
                .iter()
                .filter(|(held, comment)| held == repo && comment.updated_at >= since)
                .map(|(_, comment)| comment.clone())
                .collect();
            comments.sort_by_key(|entry| std::cmp::Reverse(entry.updated_at));
            comments
        });
        conditional(read, etag)
    }

    async fn board_rows(
        &self,
        token: &TrackerToken,
        board: &Board,
    ) -> Result<Read<Vec<BoardRow>>, TrackerError> {
        let what = format!("rows {}/{}", board.owner, board.number);
        self.call(token, what, None, |state| state.rows.clone())
            .map(|(read, _)| read)
    }

    async fn status_actor(
        &self,
        token: &TrackerToken,
        _board: &Board,
        issue: &IssueAt,
    ) -> Result<Read<Option<ExternalLogin>>, TrackerError> {
        let what = format!("actor {}#{}", issue.repo, issue.number);
        self.call(token, what, None, |state| {
            state
                .actors
                .iter()
                .find(|(held, _)| held == issue)
                .map(|(_, login)| login.clone())
        })
        .map(|(read, _)| read)
    }

    async fn deployments(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        since: OffsetDateTime,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<Deployment>> {
        let read = self.call(token, format!("deployments {repo}"), etag, |state| {
            let mut deployments: Vec<Deployment> = state
                .deployments
                .iter()
                .filter(|(held, deployment)| held == repo && deployment.created_at >= since)
                .map(|(_, deployment)| deployment.clone())
                .collect();
            deployments.sort_by_key(|entry| std::cmp::Reverse(entry.created_at));
            deployments
        });
        conditional(read, etag)
    }

    async fn deployment_statuses(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        deployment: u64,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<DeploymentStatus>> {
        let what = format!("statuses {repo} {deployment}");
        let read = self.call(token, what, etag, |state| {
            state
                .statuses
                .iter()
                .find(|(id, _)| *id == deployment)
                .map(|(_, statuses)| statuses.clone())
                .unwrap_or_default()
        });
        conditional(read, etag)
    }

    async fn merge_commit(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Option<CommitSha>> {
        let what = format!("pull {}#{}", pull.repo, pull.number);
        let read = self.call(token, what, etag, |state| {
            state
                .merged
                .iter()
                .find(|(held, _)| held == pull)
                .map(|(_, commit)| commit.clone())
        });
        conditional(read, etag)
    }

    async fn contains(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
        within: &CommitSha,
    ) -> Result<Read<bool>, TrackerError> {
        let what = format!("compare {repo} {commit}...{within}");
        self.call(token, what, None, |state| {
            commit == within
                || state
                    .contained
                    .iter()
                    .any(|(held, around)| held == commit && around == within)
        })
        .map(|(read, _)| read)
    }
}

/// A branch the forge's stand-in measures.
type Measured = (TrackerRepo, BranchName, BranchName, BranchMeasure);

/// What the forge's stand-in holds.
#[derive(Debug, Default)]
struct ForgeState {
    pulls: Vec<PullRead>,
    files: Vec<(IssueAt, Vec<String>)>,
    talks: Vec<(IssueAt, ReviewTalks)>,
    measures: Vec<Measured>,
    deleted: Vec<(TrackerRepo, BranchName)>,
    commits: Vec<(TrackerRepo, CommitSha)>,
    runs: Vec<(TrackerRepo, WorkflowRun)>,
    statuses: Vec<(TrackerRepo, CommitSha, CommitStatus)>,
    failures: VecDeque<TrackerError>,
    calls: Vec<ReadCall>,
    left: Allowance,
    gate: Option<Gate>,
}

impl ForgeState {
    fn has_deleted(&self, repo: &TrackerRepo, branch: &BranchName) -> bool {
        self.deleted.iter().any(|(r, n)| (r, n) == (repo, branch))
    }
}

/// The stand-in for what the forge reads and writes. Pull requests, their files, branches'
/// measures, commits and workflow runs are answered as the test put them, never unchanged; a branch
/// stands at the head of the pull request opened from it until the test deletes it; every
/// repository's default branch is `main`; a status it is asked to write is kept.
#[derive(Debug, Default)]
pub struct FakeForge {
    state: Mutex<ForgeState>,
}

impl FakeForge {
    fn lock(&self) -> std::sync::MutexGuard<'_, ForgeState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The next call answers `failure`.
    pub fn fail_next(&self, failure: TrackerError) {
        self.lock().failures.push_back(failure);
    }

    /// Keeps `pull` in place of the pull request of its repository and number.
    pub fn put_pull(&self, pull: PullRead) {
        let mut state = self.lock();
        state.pulls.retain(|held| {
            (&held.pull.repo, held.pull.number) != (&pull.pull.repo, pull.pull.number)
        });
        state.pulls.push(pull);
    }

    /// Keeps `files` as the paths pull request `pull` changed.
    pub fn put_files(&self, pull: &IssueAt, files: Vec<String>) {
        let mut state = self.lock();
        state.files.retain(|(held, _)| held != pull);
        state.files.push((pull.clone(), files));
    }

    /// What is left of the token's allowance, as the answers about reviewers say from now on.
    pub fn leaves(&self, left: Allowance) {
        self.lock().left = left;
    }

    /// Holds the next call that asks for a default branch until the gate answered is released.
    pub fn hold_next_default_branch(&self) -> Gate {
        let gate = Gate::closed();
        self.lock().gate = Some(gate.clone());
        gate
    }

    /// Keeps `talks` as the conversations at the lines of pull request `pull`.
    pub fn put_talks(&self, pull: &IssueAt, talks: ReviewTalks) {
        let mut state = self.lock();
        state.talks.retain(|(held, _)| held != pull);
        state.talks.push((pull.clone(), talks));
    }

    /// Keeps `measure` as what `branch` of `repo` changes against `base`.
    pub fn put_measure(
        &self,
        repo: &TrackerRepo,
        base: &BranchName,
        branch: &BranchName,
        measure: BranchMeasure,
    ) {
        let mut state = self.lock();
        state
            .measures
            .retain(|(r, b, n, _)| (r, b, n) != (repo, base, branch));
        state
            .measures
            .push((repo.clone(), base.clone(), branch.clone(), measure));
    }

    /// `repo` holds `branch` no more.
    pub fn delete_branch(&self, repo: &TrackerRepo, branch: &BranchName) {
        self.lock().deleted.push((repo.clone(), branch.clone()));
    }

    /// Keeps `commit`, by its full name, as one `repo` holds.
    pub fn put_commit(&self, repo: &TrackerRepo, commit: CommitSha) {
        self.lock().commits.push((repo.clone(), commit));
    }

    /// Keeps `run` as one of `repo`'s, in place of the one of its id.
    pub fn put_run(&self, repo: &TrackerRepo, run: WorkflowRun) {
        let mut state = self.lock();
        state.runs.retain(|(_, held)| held.id != run.id);
        state.runs.push((repo.clone(), run));
    }

    /// The statuses written, oldest first, each with its repository and commit.
    pub fn statuses(&self) -> Vec<(TrackerRepo, CommitSha, CommitStatus)> {
        self.lock().statuses.clone()
    }

    /// Every call so far.
    pub fn calls(&self) -> Vec<ReadCall> {
        self.lock().calls.clone()
    }

    fn record(
        &self,
        token: &TrackerToken,
        what: String,
        etag: Option<&Etag>,
    ) -> Result<std::sync::MutexGuard<'_, ForgeState>, TrackerError> {
        let mut state = self.lock();
        state.calls.push(ReadCall {
            token: token.expose().to_owned(),
            what,
            etag: etag.map(|etag| etag.as_str().to_owned()),
        });
        match state.failures.pop_front() {
            Some(failure) => Err(failure),
            None => Ok(state),
        }
    }
}

/// An answer of the forge's stand-in, which reports no allowance.
fn answered<T>(value: T) -> Read<T> {
    Read {
        value,
        allowance: Allowance::default(),
    }
}

#[async_trait]
impl ReviewReader for FakeForge {
    async fn review_talks(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
        _: Duration,
    ) -> Result<Read<ReviewTalks>, TrackerError> {
        let held = self.record(token, format!("talks {}#{}", pull.repo, pull.number), None)?;
        let talks = held.talks.iter().find(|(at, _)| at == pull);
        Ok(Read {
            value: talks.map(|(_, talks)| talks.clone()).unwrap_or_default(),
            allowance: held.left,
        })
    }
}

#[async_trait]
impl TrackerForge for FakeForge {
    async fn pull_requests(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        state: ListedState,
        floor: Option<OffsetDateTime>,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Vec<ForgePull>> {
        let held = self.record(token, format!("pulls {repo}"), etag)?;
        let mut pulls: Vec<ForgePull> = held
            .pulls
            .iter()
            .map(|read| read.pull.clone())
            .filter(|pull| &pull.repo == repo)
            .filter(|pull| match state {
                ListedState::Open => pull.end.is_none(),
                ListedState::Closed => pull.end.is_some(),
                ListedState::All => true,
            })
            .filter(|pull| floor.is_none_or(|floor| pull.updated_at >= floor))
            .collect();
        pulls.sort_by_key(|pull| std::cmp::Reverse(pull.updated_at));
        Ok(answered(Conditional::Changed {
            value: pulls,
            etag: None,
        }))
    }

    async fn pull_request(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
        etag: Option<&Etag>,
    ) -> ConditionalRead<PullRead> {
        let held = self.record(token, format!("pull {}#{}", pull.repo, pull.number), etag)?;
        let found = held
            .pulls
            .iter()
            .find(|read| read.pull.repo == pull.repo && read.pull.number == pull.number)
            .cloned()
            .ok_or_else(|| TrackerError::Refused {
                reason: "no such pull request".to_owned(),
            })?;
        Ok(answered(Conditional::Changed {
            value: found,
            etag: None,
        }))
    }

    async fn pull_files(
        &self,
        token: &TrackerToken,
        pull: &IssueAt,
    ) -> Result<Read<Vec<String>>, TrackerError> {
        let held = self.record(token, format!("files {}#{}", pull.repo, pull.number), None)?;
        let files = held
            .files
            .iter()
            .find(|(at, _)| at == pull)
            .map(|(_, files)| files.iter().take(MOST_PULL_FILES).cloned().collect())
            .unwrap_or_default();
        Ok(answered(files))
    }

    async fn default_branch(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        etag: Option<&Etag>,
    ) -> ConditionalRead<BranchName> {
        let gate = self.lock().gate.take();
        if let Some(gate) = gate {
            gate.pass().await;
        }
        drop(self.record(token, format!("default branch {repo}"), etag)?);
        let main = BranchName::parse("main").map_err(|_| TrackerError::Transient {
            reason: "no default branch".to_owned(),
        })?;
        Ok(answered(Conditional::Changed {
            value: main,
            etag: None,
        }))
    }

    async fn compare(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        base: &BranchName,
        branch: &BranchName,
        etag: Option<&Etag>,
    ) -> ConditionalRead<Option<BranchMeasure>> {
        let held = self.record(token, format!("compare {repo} {base}...{branch}"), etag)?;
        let measure = held
            .measures
            .iter()
            .find(|(r, b, n, _)| (r, b, n) == (repo, base, branch))
            .filter(|_| !held.has_deleted(repo, branch))
            .map(|(.., measure)| measure.clone());
        let tag = measure.as_ref().and_then(tag_of);
        if tag.is_some() && tag.as_ref() == etag {
            return Ok(answered(Conditional::Unchanged));
        }
        Ok(answered(Conditional::Changed {
            value: measure,
            etag: tag,
        }))
    }

    async fn branch_head(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        branch: &BranchName,
    ) -> Result<Read<Option<CommitSha>>, TrackerError> {
        let held = self.record(token, format!("branch {repo} {branch}"), None)?;
        let head = held
            .pulls
            .iter()
            .map(|read| &read.pull)
            .find(|pull| pull.repo == *repo && pull.own_branch().as_ref() == Some(branch))
            .filter(|_| !held.has_deleted(repo, branch))
            .map(|pull| pull.head_sha.clone());
        Ok(answered(head))
    }

    async fn resolve_commit(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
    ) -> Result<Read<Option<CommitSha>>, TrackerError> {
        let held = self.record(token, format!("commit {repo}@{commit}"), None)?;
        let found = held
            .commits
            .iter()
            .find(|(r, full)| r == repo && full.as_str().starts_with(commit.as_str()))
            .map(|(_, full)| full.clone());
        Ok(answered(found))
    }

    async fn workflow_runs(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
    ) -> Result<Read<Vec<WorkflowRun>>, TrackerError> {
        let held = self.record(token, format!("runs {repo}@{commit}"), None)?;
        let mut runs: Vec<WorkflowRun> = held
            .runs
            .iter()
            .filter(|(r, run)| r == repo && run.head_sha == *commit)
            .map(|(_, run)| run.clone())
            .collect();
        runs.sort_by_key(|run| std::cmp::Reverse((run.created_at, run.id)));
        runs.truncate(MOST_RUNS);
        Ok(answered(runs))
    }

    async fn write_status(
        &self,
        token: &TrackerToken,
        repo: &TrackerRepo,
        commit: &CommitSha,
        status: &CommitStatus,
    ) -> Result<Read<()>, TrackerError> {
        let mut state = self.record(token, format!("status {repo}@{commit}"), None)?;
        state
            .statuses
            .push((repo.clone(), commit.clone(), status.clone()));
        Ok(answered(()))
    }
}
