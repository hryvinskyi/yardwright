//! The stand-in's pull requests as GitHub's pulls interface shows them: a repository's listing by
//! state and update, one pull request with its branches, the commit its head stands at, its merge
//! and whether it merges cleanly, and the files one changed, a rename by both its paths.

use serde_json::{Value, json};

use super::{GitHubIssue, State};

/// What the stand-in keeps of a pull request beyond the issue GitHub lists it as.
#[derive(Debug, Clone)]
pub(super) struct PullParts {
    pub(super) repo: String,
    pub(super) number: u64,
    /// Whether it merges cleanly; `None` while GitHub is still working it out.
    pub(super) mergeable: Option<bool>,
    /// Each file it changed, with the path it had before when it was renamed.
    pub(super) files: Vec<(String, Option<String>)>,
    /// The commit its head stands at, when the test moved it from the first one.
    pub(super) head_sha: Option<String>,
    /// The branch it merges into, when the test named one other than `main`.
    pub(super) base: Option<String>,
}

/// The commit the head of pull request `number` stands at until the test moves it: forty
/// hexadecimal digits made of its number.
fn first_head(number: u64) -> String {
    format!("{number:040x}")
}

/// The commit the head of pull request `number` of `repo` stands at.
pub(super) fn head_of(state: &State, repo: &str, number: u64) -> String {
    state
        .pull_parts
        .iter()
        .find(|parts| parts.repo == repo && parts.number == number)
        .and_then(|parts| parts.head_sha.clone())
        .unwrap_or_else(|| first_head(number))
}

/// The branch pull request `number` of `repo` merges into: `main` unless the test named another.
pub(super) fn base_of(state: &State, repo: &str, number: u64) -> String {
    state
        .pull_parts
        .iter()
        .find(|parts| parts.repo == repo && parts.number == number)
        .and_then(|parts| parts.base.clone())
        .unwrap_or_else(|| "main".to_owned())
}

/// The name of the branch the pull request `issue` is opened from.
fn branch_of(issue: &GitHubIssue) -> String {
    format!("{}/{}", issue.author, issue.number)
}

/// The pull request opened from branch `name` of `repo`, if one was.
pub(super) fn from_branch<'a>(state: &'a State, repo: &str, name: &str) -> Option<&'a GitHubIssue> {
    state
        .issues
        .iter()
        .find(|issue| issue.pull_request && issue.repo == repo && branch_of(issue) == name)
}

/// The parts of pull request `number` of `repo`, made when it has none yet: it merges cleanly
/// and changed no file.
pub(super) fn parts<'a>(state: &'a mut State, repo: &str, number: u64) -> &'a mut PullParts {
    let repo = repo.to_ascii_lowercase();
    let at = match state
        .pull_parts
        .iter()
        .position(|parts| parts.repo == repo && parts.number == number)
    {
        Some(at) => at,
        None => {
            state.pull_parts.push(PullParts {
                repo,
                number,
                mergeable: Some(true),
                files: Vec::new(),
                head_sha: None,
                base: None,
            });
            state.pull_parts.len() - 1
        }
    };
    &mut state.pull_parts[at]
}

/// The pull request `issue` is, as JSON: from a branch named `<author>/<number>` of its own
/// repository into `main` unless the test named another base, and whether it merges cleanly when
/// `alone`, as GitHub says it only of a pull request read by itself.
fn pull_json(state: &State, issue: &GitHubIssue, alone: bool) -> Value {
    let merge = state
        .merges
        .iter()
        .find(|merge| merge.repo == issue.repo && merge.number == issue.number);
    let mut shown = json!({
        "number": issue.number,
        "title": issue.title,
        "state": issue.state,
        "merged": merge.is_some(),
        "merge_commit_sha": merge.map(|merge| merge.sha.clone()),
        "merged_at": merge.map(|merge| merge.at.clone()),
        "updated_at": issue.updated_at,
        "user": { "login": issue.author },
        "head": {
            "ref": branch_of(issue),
            "sha": head_of(state, &issue.repo, issue.number),
            "repo": { "full_name": issue.repo },
        },
        "base": { "ref": base_of(state, &issue.repo, issue.number) },
    });
    if alone {
        let mergeable = state
            .pull_parts
            .iter()
            .find(|parts| parts.repo == issue.repo && parts.number == issue.number)
            .map_or(Some(true), |parts| parts.mergeable);
        shown["mergeable"] = json!(mergeable);
    }
    shown
}

/// Pull request `number` of `repo` read by itself, as JSON.
pub(super) fn pull(state: &State, repo: &str, number: u64) -> Option<Value> {
    let found = state
        .issues
        .iter()
        .find(|issue| issue.repo == repo && issue.number == number && issue.pull_request)?;
    Some(pull_json(state, found, true))
}

/// The pull requests of `repo` in `wanted` (`open`, `closed` or `all`), the most recently
/// changed first, as JSON.
pub(super) fn pulls(state: &State, repo: &str, wanted: &str) -> Vec<Value> {
    let mut listed: Vec<&GitHubIssue> = state
        .issues
        .iter()
        .filter(|issue| issue.repo == repo && issue.pull_request)
        .filter(|issue| wanted == "all" || issue.state == wanted)
        .collect();
    listed.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then(b.number.cmp(&a.number))
    });
    listed
        .into_iter()
        .map(|issue| pull_json(state, issue, false))
        .collect()
}

/// The files pull request `number` of `repo` changed, as JSON; `None` for no such pull request.
pub(super) fn files(state: &State, repo: &str, number: u64) -> Option<Vec<Value>> {
    state
        .issues
        .iter()
        .find(|issue| issue.repo == repo && issue.number == number && issue.pull_request)?;
    Some(
        state
            .pull_parts
            .iter()
            .find(|parts| parts.repo == repo && parts.number == number)
            .map(|parts| {
                parts
                    .files
                    .iter()
                    .map(|(path, before)| match before {
                        Some(before) => json!({
                            "filename": path,
                            "status": "renamed",
                            "previous_filename": before,
                        }),
                        None => json!({ "filename": path, "status": "modified" }),
                    })
                    .collect()
            })
            .unwrap_or_default(),
    )
}
