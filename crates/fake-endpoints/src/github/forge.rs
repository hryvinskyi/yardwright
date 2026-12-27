//! What the stand-in keeps for the forge beside the pull requests, answered as GitHub's REST
//! interface answers it: a repository read alone, its default branch `main`; the branches the test
//! made, each at the commit it stands at, compared with any base from the merge base the test
//! named, the base's tip beside it, as the merges into it moved it; a commit read by a prefix of
//! its name; the workflow runs of a commit, newest first; and the commit statuses written, kept
//! with the login whose token wrote them.

use serde_json::{Value, json};

use super::{FakeGitHub, State, pulls};
use crate::http::HttpAnswer;
use crate::lock;

/// The most files GitHub lists in a comparison.
const MOST_COMPARED_FILES: usize = 300;

/// A commit status written on a commit, as the stand-in keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubStatus {
    /// `success`, `failure`, `error` or `pending`.
    pub state: String,
    /// What it says.
    pub description: String,
    /// The name it is filed under.
    pub context: String,
    /// The login whose token wrote it.
    pub author: String,
}

/// A branch the test made: where it left its base, when that commit was made, and the files it
/// changed since, each with the path it had before when it was renamed.
#[derive(Debug, Clone)]
pub(super) struct FakeBranch {
    repo: String,
    name: String,
    merge_base: String,
    merge_base_at: String,
    files: Vec<(String, Option<String>)>,
    /// The commit it stands at, when the test pushed one.
    pushed: Option<String>,
}

/// A workflow run the test made.
#[derive(Debug, Clone)]
pub(super) struct FakeRun {
    id: u64,
    repo: String,
    path: String,
    name: String,
    head_sha: String,
    created_at: String,
    conclusion: Option<String>,
}

/// The forge's part of what the stand-in keeps.
#[derive(Debug, Default)]
pub(super) struct ForgeState {
    branches: Vec<FakeBranch>,
    runs: Vec<FakeRun>,
    statuses: Vec<(String, String, GitHubStatus)>,
}

impl FakeGitHub {
    /// The commit the head of pull request `number` of `repo` stands at.
    pub fn head_of(&self, repo: &str, number: u64) -> String {
        pulls::head_of(&lock(&self.state), &repo.to_ascii_lowercase(), number)
    }

    /// Pull request `number` of `repo` merges into `base` from now on.
    pub fn set_pull_base(&self, repo: &str, number: u64, base: &str) {
        pulls::parts(&mut lock(&self.state), repo, number).base = Some(base.to_owned());
    }

    /// Makes branch `name` of `repo`, or replaces it: compared with any base, it left it at
    /// commit `merge_base`, made at `merge_base_at` (`YYYY-MM-DDTHH:MM:SSZ`), and changed
    /// `files` since, each with the path it had before when it was renamed.
    pub fn branch(
        &self,
        repo: &str,
        name: &str,
        merge_base: &str,
        merge_base_at: &str,
        files: &[(&str, Option<&str>)],
    ) {
        let mut state = lock(&self.state);
        let repo = repo.to_ascii_lowercase();
        state
            .forge
            .branches
            .retain(|branch| branch.repo != repo || branch.name != name);
        state.forge.branches.push(FakeBranch {
            repo,
            name: name.to_owned(),
            merge_base: merge_base.to_owned(),
            merge_base_at: merge_base_at.to_owned(),
            files: files
                .iter()
                .map(|(path, before)| ((*path).to_owned(), before.map(str::to_owned)))
                .collect(),
            pushed: None,
        });
    }

    /// Branch `name` of `repo`, which the test made, stands at commit `sha` from now on, and so
    /// does the head of the pull request opened from it while that one is open.
    pub fn push(&self, repo: &str, name: &str, sha: &str) {
        let mut state = lock(&self.state);
        let repo = repo.to_ascii_lowercase();
        if let Some(branch) = state
            .forge
            .branches
            .iter_mut()
            .find(|branch| branch.repo == repo && branch.name == name)
        {
            branch.pushed = Some(sha.to_owned());
        }
        let open = pulls::from_branch(&state, &repo, name)
            .filter(|issue| issue.state == "open")
            .map(|issue| issue.number);
        if let Some(number) = open {
            pulls::parts(&mut state, &repo, number).head_sha = Some(sha.to_owned());
        }
    }

    /// Starts a run of the workflow at `path` (`.github/workflows/deploy.yml`), displayed as
    /// `name`, for commit `head_sha` of `repo`, now, and answers its id.
    pub fn workflow_run(&self, repo: &str, path: &str, name: &str, head_sha: &str) -> u64 {
        let mut state = lock(&self.state);
        state.next_id += 1;
        let id = state.next_id;
        let now = state.now.clone();
        state.forge.runs.push(FakeRun {
            id,
            repo: repo.to_ascii_lowercase(),
            path: path.to_owned(),
            name: name.to_owned(),
            head_sha: head_sha.to_owned(),
            created_at: now,
            conclusion: None,
        });
        id
    }

    /// Completes run `id`, concluding `conclusion` (`success`, `failure`, …).
    pub fn finish_run(&self, id: u64, conclusion: &str) {
        let mut state = lock(&self.state);
        if let Some(run) = state.forge.runs.iter_mut().find(|run| run.id == id) {
            run.conclusion = Some(conclusion.to_owned());
        }
    }

    /// The statuses written on commit `sha` of `repo`, oldest first.
    pub fn statuses(&self, repo: &str, sha: &str) -> Vec<GitHubStatus> {
        let repo = repo.to_ascii_lowercase();
        lock(&self.state)
            .forge
            .statuses
            .iter()
            .filter(|(held, on, _)| *held == repo && on == sha)
            .map(|(_, _, status)| status.clone())
            .collect()
    }
}

/// Repository `repo` read alone, as JSON.
pub(super) fn repository(repo: &str) -> Value {
    json!({ "full_name": repo, "default_branch": "main" })
}

/// The branch `name` of `repo` the test made, if it made one.
fn made_branch<'a>(state: &'a State, repo: &str, name: &str) -> Option<&'a FakeBranch> {
    state
        .forge
        .branches
        .iter()
        .find(|branch| branch.repo == repo && branch.name == name)
}

/// Branch `name` of `repo` read alone, as JSON, with the commit it stands at: the one the test
/// pushed last, or else the head of the pull request opened from it, or else, with none, its merge
/// base; `None` when the test made no such branch.
pub(super) fn branch_alone(state: &State, repo: &str, name: &str) -> Option<Value> {
    let branch = made_branch(state, repo, name)?;
    let head = branch
        .pushed
        .clone()
        .or_else(|| {
            pulls::from_branch(state, repo, name)
                .map(|issue| pulls::head_of(state, repo, issue.number))
        })
        .unwrap_or_else(|| branch.merge_base.clone());
    Some(json!({ "name": name, "commit": { "sha": head } }))
}

/// The commit branch `base` of `repo` stands at as a base: the last one a pull request was merged
/// into it as, or forty zeros before any was.
fn tip_of(state: &State, repo: &str, base: &str) -> String {
    state
        .merges
        .iter()
        .rev()
        .find(|merge| merge.repo == repo && pulls::base_of(state, repo, merge.number) == base)
        .map_or_else(|| "0".repeat(40), |merge| merge.sha.clone())
}

/// What branch `head` of `repo` changes against `base`, with the commit `base` stands at, so that
/// the answer changes whenever the base moves; `None` when the test made no such branch.
pub(super) fn compare_branch(state: &State, repo: &str, base: &str, head: &str) -> Option<Value> {
    if base.is_empty() {
        return None;
    }
    let branch = made_branch(state, repo, head)?;
    let files: Vec<Value> = branch
        .files
        .iter()
        .take(MOST_COMPARED_FILES)
        .map(|(path, before)| match before {
            Some(before) => json!({
                "filename": path,
                "status": "renamed",
                "previous_filename": before,
            }),
            None => json!({ "filename": path, "status": "modified" }),
        })
        .collect();
    Some(json!({
        "status": "ahead",
        "ahead_by": 1,
        "behind_by": 0,
        "base_commit": { "sha": tip_of(state, repo, base) },
        "merge_base_commit": {
            "sha": branch.merge_base,
            "commit": { "committer": { "date": branch.merge_base_at } },
        },
        "files": files,
    }))
}

/// The commit of `repo` whose name starts with `prefix`, as JSON: among the commits the test laid
/// down, the heads of its pull requests and the commits its runs ran for; `422` when no commit
/// or more than one has that prefix, as GitHub answers a name it cannot resolve.
pub(super) fn commit(state: &State, repo: &str, prefix: &str) -> HttpAnswer {
    let prefix = prefix.to_ascii_lowercase();
    let laid = state
        .lines
        .iter()
        .filter(|(held, _)| held == repo)
        .flat_map(|(_, line)| line.iter().cloned());
    let heads = state
        .issues
        .iter()
        .filter(|issue| issue.repo == repo && issue.pull_request)
        .map(|issue| pulls::head_of(state, repo, issue.number));
    let ran = state
        .forge
        .runs
        .iter()
        .filter(|run| run.repo == repo)
        .map(|run| run.head_sha.clone());
    let mut found: Vec<String> = laid
        .chain(heads)
        .chain(ran)
        .filter(|sha| sha.to_ascii_lowercase().starts_with(&prefix))
        .collect();
    found.sort();
    found.dedup();
    match found.as_slice() {
        [one] => HttpAnswer::new(200, &json!({ "sha": one }).to_string()),
        _ => HttpAnswer::new(
            422,
            &json!({ "message": format!("No commit found for SHA: {prefix}") }).to_string(),
        ),
    }
}

/// The workflow runs of `repo` for commit `head_sha`, newest first, as GitHub's page of them.
pub(super) fn runs(state: &State, repo: &str, head_sha: &str) -> Value {
    let mut listed: Vec<&FakeRun> = state
        .forge
        .runs
        .iter()
        .filter(|run| run.repo == repo && run.head_sha == head_sha)
        .collect();
    listed.sort_by(|a, b| b.created_at.cmp(&a.created_at).then(b.id.cmp(&a.id)));
    let shown: Vec<Value> = listed
        .into_iter()
        .map(|run| {
            json!({
                "id": run.id,
                "name": run.name,
                "path": run.path,
                "head_sha": run.head_sha,
                "status": if run.conclusion.is_some() { "completed" } else { "in_progress" },
                "conclusion": run.conclusion,
                "created_at": run.created_at,
            })
        })
        .collect();
    json!({ "total_count": shown.len(), "workflow_runs": shown })
}

/// Keeps a status written on commit `sha` of `repo` by `author`, as `body` says it, and answers
/// it as JSON.
pub(super) fn write_status(
    state: &mut State,
    repo: &str,
    sha: &str,
    author: &str,
    body: &Value,
) -> Value {
    let text = |name: &str| {
        body.get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let status = GitHubStatus {
        state: text("state"),
        description: text("description"),
        context: text("context"),
        author: author.to_owned(),
    };
    let shown = json!({
        "state": status.state,
        "description": status.description,
        "context": status.context,
    });
    state
        .forge
        .statuses
        .push((repo.to_owned(), sha.to_owned(), status));
    shown
}
