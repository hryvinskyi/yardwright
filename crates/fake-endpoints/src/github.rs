//! A stand-in for GitHub's API: the signed-in user, and the issues, comments, deployments,
//! merges, branches, workflow runs and commit statuses of repositories, kept as GitHub keeps them
//! and answered as its REST interface answers them; its graph interface answers what the test
//! queued for it, or else from the boards the test made.

mod board;
mod deploys;
mod forge;
mod pulls;

use std::collections::VecDeque;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};

use crate::http::{FakeHttp, HttpAnswer, HttpRequest};
use crate::lock;

use board::FakeBoard;
pub use board::{BoardWrite, GitHubBoardRow};
use deploys::{FakeDeployment, FakeMerge};
use forge::ForgeState;
pub use forge::GitHubStatus;
use pulls::PullParts;

/// How many entries a page holds when the request names no size, as GitHub's default.
const DEFAULT_PAGE: usize = 30;

/// The most entries a page holds, whatever the request asks.
const LARGEST_PAGE: usize = 100;

/// The time every record is made at until the test sets another.
const START: &str = "2026-12-14T10:00:00Z";

/// What the stand-in says is left of every token's allowance until the test says otherwise.
const REMAINING: u32 = 4999;

/// How long after the stand-in's time it says every allowance starts again, in seconds.
const RESET_AFTER: i64 = 3600;

/// An issue or a pull request, as the stand-in keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubIssue {
    /// Its repository, `owner/name` in lower case.
    pub repo: String,
    /// Its number there.
    pub number: u64,
    /// Its title.
    pub title: String,
    /// Its body.
    pub body: String,
    /// The login that opened it.
    pub author: String,
    /// The logins it was assigned to as it was opened.
    pub assignees: Vec<String>,
    /// `open` or `closed`.
    pub state: String,
    /// Why it was closed, as GitHub names it, once it was.
    pub state_reason: Option<String>,
    /// When it was opened, `YYYY-MM-DDTHH:MM:SSZ`.
    pub created_at: String,
    /// When it last changed, in the same form.
    pub updated_at: String,
    /// Whether it is a pull request.
    pub pull_request: bool,
    /// The login whose token closed it, once a token did.
    pub closed_by: Option<String>,
}

/// A comment, as the stand-in keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitHubComment {
    /// Its id.
    pub id: u64,
    /// The repository of its issue.
    pub repo: String,
    /// The number of its issue.
    pub number: u64,
    /// Its text.
    pub body: String,
    /// The login that wrote it.
    pub author: String,
    /// When it was written.
    pub created_at: String,
}

/// A token the stand-in takes.
#[derive(Debug, Clone)]
struct User {
    token: String,
    login: String,
    scopes: Option<String>,
}

/// A failure the test queued for the next request of a method to a path.
#[derive(Debug, Clone)]
struct Failure {
    method: String,
    path: String,
    status: u16,
}

/// Everything the stand-in keeps.
#[derive(Debug)]
struct State {
    users: Vec<User>,
    issues: Vec<GitHubIssue>,
    comments: Vec<GitHubComment>,
    now: String,
    next_id: u64,
    stall_next_write: Option<Duration>,
    graphql: VecDeque<HttpAnswer>,
    base: String,
    boards: Vec<FakeBoard>,
    rows: Vec<GitHubBoardRow>,
    failures: Vec<Failure>,
    remaining: u32,
    deployments: Vec<FakeDeployment>,
    lines: Vec<(String, Vec<String>)>,
    merges: Vec<FakeMerge>,
    pull_parts: Vec<PullParts>,
    lose_next_write: bool,
    status_moves: Vec<StatusMove>,
    forge: ForgeState,
    private: Vec<PrivateRepo>,
}

/// A repository only some logins may read.
#[derive(Debug, Clone)]
struct PrivateRepo {
    repo: String,
    readers: Vec<String>,
}

/// A row someone moved from one column to another by hand.
#[derive(Debug, Clone)]
struct StatusMove {
    board: u64,
    repo: String,
    number: u64,
    login: String,
}

/// A stand-in for GitHub on an ephemeral port of the loopback address. It takes the tokens the
/// test names and refuses any other with a 401, hides a private repository from a token that
/// may not read it, opens and closes issues, posts and lists
/// comments, lists a repository's issues and comments by creator, state and time with GitHub's
/// paging, lists deployments and their statuses, compares commits, lists a repository's pull
/// requests and reads one with its merge, its branches, whether it merges cleanly and the files it
/// changed, reads a branch the test made and compares it with its base, resolves a commit by a
/// prefix of its name, lists a commit's workflow runs, keeps the commit statuses written, and
/// answers its graph interface from a queue, or else from the boards the test made: their
/// fields, their rows, the values written on them and who moved a row by hand. Every answer says
/// what is left of the allowance; every listing carries a version tag, and a read sent with the
/// tag of what it would answer now is answered `304` with no body. An answer queued with
/// [`FakeGitHub::then_answer`] is given to the next request, whatever it asks.
pub struct FakeGitHub {
    http: FakeHttp,
    state: Arc<Mutex<State>>,
}

impl FakeGitHub {
    /// A stand-in that knows no token, no issue and no comment yet.
    ///
    /// # Errors
    /// When no port can be bound.
    pub fn start() -> io::Result<Self> {
        let state = Arc::new(Mutex::new(State {
            users: Vec::new(),
            issues: Vec::new(),
            comments: Vec::new(),
            now: START.to_owned(),
            next_id: 1000,
            stall_next_write: None,
            graphql: VecDeque::new(),
            base: String::new(),
            boards: Vec::new(),
            rows: Vec::new(),
            failures: Vec::new(),
            remaining: REMAINING,
            deployments: Vec::new(),
            lines: Vec::new(),
            merges: Vec::new(),
            pull_parts: Vec::new(),
            lose_next_write: false,
            status_moves: Vec::new(),
            forge: ForgeState::default(),
            private: Vec::new(),
        }));
        let serving = Arc::clone(&state);
        let http = FakeHttp::responding(Arc::new(move |request: &HttpRequest| {
            answer(&mut lock(&serving), request)
        }))?;
        lock(&state).base = http.url();
        Ok(Self { http, state })
    }

    /// Its base URL, `http://127.0.0.1:<port>`, with no trailing slash.
    pub fn url(&self) -> String {
        self.http.url()
    }

    /// Takes `token` as signing in as `login`; `scopes` is the `X-OAuth-Scopes` header as GitHub
    /// writes it for a classic token (`repo, project`), and `None` sends no such header, as for a
    /// fine-grained token.
    pub fn user(&self, token: &str, login: &str, scopes: Option<&str>) {
        lock(&self.state).users.push(User {
            token: token.to_owned(),
            login: login.to_owned(),
            scopes: scopes.map(str::to_owned),
        });
    }

    /// Refuses `token` with a 401 from now on, as GitHub does a token its owner revoked.
    pub fn forget_user(&self, token: &str) {
        lock(&self.state).users.retain(|user| user.token != token);
    }

    /// Makes `repo` private, read only by the logins `readers`: a request under it with any other
    /// token is answered `404`, as GitHub answers a token that may not read a private repository.
    /// Named again, it is read by the new `readers` only.
    pub fn private_repo(&self, repo: &str, readers: &[&str]) {
        let repo = repo.to_ascii_lowercase();
        let mut state = lock(&self.state);
        state.private.retain(|private| private.repo != repo);
        state.private.push(PrivateRepo {
            repo,
            readers: readers.iter().map(|login| (*login).to_owned()).collect(),
        });
    }

    /// Makes board `number` of `owner` with `fields`, each a name and the options it offers (none
    /// for a field that takes any text); the first named `Status` holds its columns.
    pub fn board(&self, owner: &str, number: u64, fields: &[(&str, &[&str])]) {
        lock(&self.state)
            .boards
            .push(FakeBoard::new(owner, number, fields));
    }

    /// Every row of every board, in the order the issues were added.
    pub fn board_rows(&self) -> Vec<GitHubBoardRow> {
        lock(&self.state).rows.clone()
    }

    /// The next `POST` to `path` (the path alone, no query) is answered with `status` and
    /// changes nothing; each call queues one more such answer.
    pub fn fail_next_post(&self, path: &str, status: u16) {
        lock(&self.state).failures.push(Failure {
            method: "POST".to_owned(),
            path: path.to_owned(),
            status,
        });
    }

    /// The next `PATCH` of `path` (the path alone, no query) is answered with `status` and changes
    /// nothing; each call queues one more such answer.
    pub fn fail_next_patch(&self, path: &str, status: u16) {
        lock(&self.state).failures.push(Failure {
            method: "PATCH".to_owned(),
            path: path.to_owned(),
            status,
        });
    }

    /// The next `GET` of `path` (the path alone, no query) is answered with `status`; each call
    /// queues one more such answer.
    pub fn fail_next_get(&self, path: &str, status: u16) {
        lock(&self.state).failures.push(Failure {
            method: "GET".to_owned(),
            path: path.to_owned(),
            status,
        });
    }

    /// The time the next records are made at, `YYYY-MM-DDTHH:MM:SSZ`.
    pub fn set_now(&self, now: &str) {
        lock(&self.state).now = now.to_owned();
    }

    /// Opens an issue of `repo` by `author`, now, and answers its number.
    pub fn open_issue(&self, repo: &str, author: &str, title: &str, body: &str) -> u64 {
        open(&mut lock(&self.state), repo, author, title, body, false)
    }

    /// Opens a pull request of `repo` by `author`, now, and answers its number.
    pub fn open_pull_request(&self, repo: &str, author: &str, title: &str) -> u64 {
        open(&mut lock(&self.state), repo, author, title, "", true)
    }

    /// Closes issue `number` of `repo` as completed.
    pub fn close_issue(&self, repo: &str, number: u64) {
        let mut state = lock(&self.state);
        let now = state.now.clone();
        if let Some(issue) = find(&mut state.issues, repo, number) {
            issue.state = "closed".to_owned();
            issue.state_reason = Some("completed".to_owned());
            issue.updated_at = now;
        }
    }

    /// Opens issue `number` of `repo` again.
    pub fn reopen_issue(&self, repo: &str, number: u64) {
        let mut state = lock(&self.state);
        let now = state.now.clone();
        if let Some(issue) = find(&mut state.issues, repo, number) {
            issue.state = "open".to_owned();
            issue.state_reason = Some("reopened".to_owned());
            issue.updated_at = now;
        }
    }

    /// Posts `body` on issue or pull request `number` of `repo` as `author`, now, and answers the
    /// comment's id.
    pub fn comment_as(&self, repo: &str, number: u64, author: &str, body: &str) -> u64 {
        let mut state = lock(&self.state);
        state.next_id += 1;
        let comment = GitHubComment {
            id: state.next_id,
            repo: repo.to_ascii_lowercase(),
            number,
            body: body.to_owned(),
            author: author.to_owned(),
            created_at: state.now.clone(),
        };
        state.comments.push(comment);
        state.next_id
    }

    /// Lays down the commits of `repo` on one line, oldest first: a later one contains every
    /// earlier one.
    pub fn commits(&self, repo: &str, line: &[&str]) {
        let mut state = lock(&self.state);
        let repo = repo.to_ascii_lowercase();
        state.lines.retain(|(held, _)| *held != repo);
        state
            .lines
            .push((repo, line.iter().map(|sha| (*sha).to_owned()).collect()));
    }

    /// Records a deployment of commit `sha` of `repo` to `environment`, now, whose one status is
    /// `status` (`success`, `failure`, `pending`, …), and answers its id.
    pub fn deploy(&self, repo: &str, environment: &str, sha: &str, status: &str) -> u64 {
        let mut state = lock(&self.state);
        state.next_id += 1;
        let id = state.next_id;
        let now = state.now.clone();
        state.deployments.push(FakeDeployment {
            id,
            repo: repo.to_ascii_lowercase(),
            environment: environment.to_owned(),
            sha: sha.to_owned(),
            created_at: now.clone(),
            statuses: vec![(status.to_owned(), now)],
        });
        id
    }

    /// Gives deployment `id` one more status, now.
    pub fn deployment_status(&self, id: u64, status: &str) {
        let mut state = lock(&self.state);
        let now = state.now.clone();
        if let Some(deployment) = state.deployments.iter_mut().find(|known| known.id == id) {
            deployment.statuses.push((status.to_owned(), now));
        }
    }

    /// Merges pull request `number` of `repo` as commit `sha`, now.
    pub fn merge_pull_request(&self, repo: &str, number: u64, sha: &str) {
        let mut state = lock(&self.state);
        let repo = repo.to_ascii_lowercase();
        let now = state.now.clone();
        if let Some(issue) = find(&mut state.issues, &repo, number) {
            issue.state = "closed".to_owned();
            issue.updated_at.clone_from(&now);
        }
        state
            .merges
            .retain(|merge| merge.repo != repo || merge.number != number);
        state.merges.push(FakeMerge {
            repo,
            number,
            sha: sha.to_owned(),
            at: now,
        });
    }

    /// Says from now on whether pull request `number` of `repo` merges cleanly; `None` while
    /// GitHub is still working it out. A pull request is said to merge cleanly until this says
    /// otherwise.
    pub fn set_mergeable(&self, repo: &str, number: u64, mergeable: Option<bool>) {
        pulls::parts(&mut lock(&self.state), repo, number).mergeable = mergeable;
    }

    /// The files pull request `number` of `repo` changed from now on, each with the path it had
    /// before when it was renamed.
    pub fn pull_files(&self, repo: &str, number: u64, files: &[(&str, Option<&str>)]) {
        pulls::parts(&mut lock(&self.state), repo, number).files = files
            .iter()
            .map(|(path, before)| ((*path).to_owned(), before.map(str::to_owned)))
            .collect();
    }

    /// Every answer says from now on that `remaining` requests and points are left of the
    /// allowance.
    pub fn allowance_left(&self, remaining: u32) {
        lock(&self.state).remaining = remaining;
    }

    /// Puts issue `number` of `repo` on board `board` of `owner` in `column` of its status
    /// field, as `login` moving it by hand: the row is added when the board does not hold it, and
    /// the move is the newest status change of the issue's timeline.
    pub fn move_row(
        &self,
        owner: &str,
        board: u64,
        repo: &str,
        number: u64,
        column: &str,
        login: &str,
    ) {
        let mut state = lock(&self.state);
        let owner = owner.to_ascii_lowercase();
        let repo = repo.to_ascii_lowercase();
        board::move_row(&mut state, &owner, board, &repo, number, column);
        state.status_moves.push(StatusMove {
            board,
            repo,
            number,
            login: login.to_owned(),
        });
    }

    /// Sets field `field` of the row of issue `number` of `repo` on board `board` of `owner` to
    /// `value`, as someone does on the board itself; the row is added when the board does not
    /// hold it.
    pub fn set_row_value(
        &self,
        (owner, board): (&str, u64),
        (repo, number): (&str, u64),
        field: &str,
        value: &str,
    ) {
        let mut state = lock(&self.state);
        board::set_value(
            &mut state,
            (&owner.to_ascii_lowercase(), board),
            (&repo.to_ascii_lowercase(), number),
            field,
            value,
        );
    }

    /// The issues and pull requests of `repo`, oldest first.
    pub fn issues(&self, repo: &str) -> Vec<GitHubIssue> {
        let repo = repo.to_ascii_lowercase();
        lock(&self.state)
            .issues
            .iter()
            .filter(|issue| issue.repo == repo)
            .cloned()
            .collect()
    }

    /// The comments of issue `number` of `repo`, oldest first.
    pub fn comments(&self, repo: &str, number: u64) -> Vec<GitHubComment> {
        let repo = repo.to_ascii_lowercase();
        lock(&self.state)
            .comments
            .iter()
            .filter(|comment| comment.repo == repo && comment.number == number)
            .cloned()
            .collect()
    }

    /// The next write (a `POST` or a `PATCH` of the REST interface) is made, and its answer is
    /// written only after `delay`, as when the answer of a write that landed is lost.
    pub fn stall_next_write(&self, delay: Duration) {
        lock(&self.state).stall_next_write = Some(delay);
    }

    /// The next write (a `POST` or a `PATCH` of the REST interface) is made, and its answer is
    /// never written: the connection closes, as when the answer of a write that landed is lost.
    pub fn lose_next_write_answer(&self) {
        lock(&self.state).lose_next_write = true;
    }

    /// Queues `answer` for the next request, whatever it asks.
    pub fn then_answer(&self, answer: HttpAnswer) {
        self.http.then_answer(answer);
    }

    /// Queues `answer` for the next request to the graph interface.
    pub fn then_graphql(&self, answer: HttpAnswer) {
        lock(&self.state).graphql.push_back(answer);
    }

    /// Every request received so far, in the order they arrived.
    pub fn requests(&self) -> Vec<HttpRequest> {
        self.http.requests()
    }
}

/// Opens an issue or a pull request and answers its number.
fn open(
    state: &mut State,
    repo: &str,
    author: &str,
    title: &str,
    body: &str,
    pull_request: bool,
) -> u64 {
    let repo = repo.to_ascii_lowercase();
    let number = state
        .issues
        .iter()
        .filter(|issue| issue.repo == repo)
        .map(|issue| issue.number)
        .max()
        .unwrap_or(0)
        + 1;
    state.issues.push(GitHubIssue {
        repo,
        number,
        title: title.to_owned(),
        body: body.to_owned(),
        author: author.to_owned(),
        assignees: Vec::new(),
        state: "open".to_owned(),
        state_reason: None,
        created_at: state.now.clone(),
        updated_at: state.now.clone(),
        pull_request,
        closed_by: None,
    });
    number
}

fn find<'a>(issues: &'a mut [GitHubIssue], repo: &str, number: u64) -> Option<&'a mut GitHubIssue> {
    let repo = repo.to_ascii_lowercase();
    issues
        .iter_mut()
        .find(|issue| issue.repo == repo && issue.number == number)
}

/// The answer to `request`.
fn answer(state: &mut State, request: &HttpRequest) -> HttpAnswer {
    let (path, query) = request
        .path
        .split_once('?')
        .unwrap_or((request.path.as_str(), ""));
    let query = parse_query(query);
    if request.method == "POST" && path == "/graphql" {
        let Some(user) = signed_in(state, request) else {
            return refused_token();
        };
        let answer = match state.graphql.pop_front() {
            Some(queued) => queued,
            None => board::answer(state, &user, &parse_body(request)).unwrap_or_else(|| {
                HttpAnswer::new(
                    200,
                    r#"{"data":null,"errors":[{"message":"nothing queued"}]}"#,
                )
            }),
        };
        return answer
            .with_header("x-ratelimit-remaining", &state.remaining.to_string())
            .with_header("x-ratelimit-reset", &reset_at(&state.now));
    }
    let Some(user) = signed_in(state, request) else {
        return refused_token();
    };
    if let Some(at) = state
        .failures
        .iter()
        .position(|failure| failure.method == request.method && failure.path == path)
    {
        let failure = state.failures.remove(at);
        return HttpAnswer::new(failure.status, r#"{"message":"Server Error"}"#);
    }
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let mut answer = match (request.method.as_str(), segments.as_slice()) {
        (_, ["repos", owner, name, ..]) if hidden(state, &format!("{owner}/{name}"), &user) => {
            not_found()
        }
        ("GET", ["user"]) => {
            let mut answer = json_answer(200, &json!({ "login": user.login }));
            if let Some(scopes) = &user.scopes {
                answer = answer.with_header("x-oauth-scopes", scopes);
            }
            answer
        }
        ("POST", ["repos", owner, name, "issues"]) => {
            let body = parse_body(request);
            let title = text_of(&body, "title");
            let text = text_of(&body, "body");
            let repo = format!("{owner}/{name}");
            let number = open(state, &repo, &user.login, &title, &text, false);
            if let Some(opened) = find(&mut state.issues, &repo, number) {
                opened.assignees = logins_of(&body, "assignees");
            }
            let issue = state
                .issues
                .iter()
                .find(|issue| issue.repo == repo.to_ascii_lowercase() && issue.number == number)
                .map(|issue| issue_json(state, issue));
            stalled(state, json_answer(201, &issue.unwrap_or(Value::Null)))
        }
        ("GET", ["repos", owner, name, "issues"]) => {
            list_issues(state, &format!("{owner}/{name}"), path, &query)
        }
        ("GET", ["repos", owner, name, "issues", "comments"]) => {
            list_comments(state, &format!("{owner}/{name}"), path, &query)
        }
        ("GET", ["repos", owner, name, "deployments"]) => {
            let listed =
                deploys::deployments(state, &format!("{owner}/{name}").to_ascii_lowercase());
            paged(state, listed, path, &query)
        }
        ("GET", ["repos", owner, name, "deployments", id, "statuses"]) => {
            let repo = format!("{owner}/{name}").to_ascii_lowercase();
            match deploys::statuses(state, &repo, id.parse().unwrap_or(0)) {
                Some(listed) => paged(state, listed, path, &query),
                None => not_found(),
            }
        }
        ("GET", ["repos", owner, name]) => json_answer(
            200,
            &forge::repository(&format!("{owner}/{name}").to_ascii_lowercase()),
        ),
        ("GET", ["repos", owner, name, "branches", branch @ ..]) if !branch.is_empty() => {
            let repo = format!("{owner}/{name}").to_ascii_lowercase();
            match forge::branch_alone(state, &repo, &decode(&branch.join("/"))) {
                Some(shown) => json_answer(200, &shown),
                None => not_found(),
            }
        }
        ("GET", ["repos", owner, name, "compare", range @ ..]) if !range.is_empty() => {
            let repo = format!("{owner}/{name}").to_ascii_lowercase();
            let range = decode(&range.join("/"));
            let hex = |text: &str| !text.is_empty() && text.chars().all(|c| c.is_ascii_hexdigit());
            match range.split_once("...") {
                Some((base, head)) if hex(base) && hex(head) => {
                    deploys::compare(state, &repo, base, head)
                }
                Some((base, head)) => match forge::compare_branch(state, &repo, base, head) {
                    Some(shown) => json_answer(200, &shown),
                    None => not_found(),
                },
                None => not_found(),
            }
        }
        ("GET", ["repos", owner, name, "commits", sha]) => {
            forge::commit(state, &format!("{owner}/{name}").to_ascii_lowercase(), sha)
        }
        ("GET", ["repos", owner, name, "actions", "runs"]) => {
            let repo = format!("{owner}/{name}").to_ascii_lowercase();
            let head = query
                .iter()
                .find(|(key, _)| key == "head_sha")
                .map_or("", |(_, value)| value.as_str());
            json_answer(200, &forge::runs(state, &repo, head))
        }
        ("POST", ["repos", owner, name, "statuses", sha]) => {
            let repo = format!("{owner}/{name}").to_ascii_lowercase();
            let body = parse_body(request);
            let shown = forge::write_status(state, &repo, sha, &user.login, &body);
            stalled(state, json_answer(201, &shown))
        }
        ("GET", ["repos", owner, name, "pulls"]) => {
            let repo = format!("{owner}/{name}").to_ascii_lowercase();
            let wanted = query
                .iter()
                .find(|(key, _)| key == "state")
                .map_or("open", |(_, value)| value.as_str());
            let listed = pulls::pulls(state, &repo, wanted);
            paged(state, listed, path, &query)
        }
        ("GET", ["repos", owner, name, "pulls", number]) => {
            let repo = format!("{owner}/{name}").to_ascii_lowercase();
            match pulls::pull(state, &repo, number.parse().unwrap_or(0)) {
                Some(shown) => json_answer(200, &shown),
                None => not_found(),
            }
        }
        ("GET", ["repos", owner, name, "pulls", number, "files"]) => {
            let repo = format!("{owner}/{name}").to_ascii_lowercase();
            match pulls::files(state, &repo, number.parse().unwrap_or(0)) {
                Some(listed) => paged(state, listed, path, &query),
                None => not_found(),
            }
        }
        ("GET", ["repos", owner, name, "issues", number]) => {
            let repo = format!("{owner}/{name}");
            let number = number.parse().unwrap_or(0);
            match find(&mut state.issues, &repo, number).map(|issue| issue.clone()) {
                Some(issue) => json_answer(200, &issue_json(state, &issue)),
                None => not_found(),
            }
        }
        ("PATCH", ["repos", owner, name, "issues", number]) => {
            let body = parse_body(request);
            let repo = format!("{owner}/{name}");
            let number = number.parse().unwrap_or(0);
            let now = state.now.clone();
            let patched = find(&mut state.issues, &repo, number).map(|issue| {
                if let Some(wanted) = body.get("state").and_then(Value::as_str) {
                    if wanted == "closed" && issue.state != "closed" {
                        issue.closed_by = Some(user.login.clone());
                    }
                    issue.state = wanted.to_owned();
                }
                if let Some(reason) = body.get("state_reason").and_then(Value::as_str) {
                    issue.state_reason = Some(reason.to_owned());
                }
                issue.updated_at = now;
                issue.clone()
            });
            match patched {
                Some(issue) => {
                    let answer = json_answer(200, &issue_json(state, &issue));
                    stalled(state, answer)
                }
                None => not_found(),
            }
        }
        ("POST", ["repos", owner, name, "issues", number, "comments"]) => {
            let repo = format!("{owner}/{name}").to_ascii_lowercase();
            let number = number.parse().unwrap_or(0);
            if find(&mut state.issues, &repo, number).is_none() {
                return not_found();
            }
            let body = text_of(&parse_body(request), "body");
            state.next_id += 1;
            let comment = GitHubComment {
                id: state.next_id,
                repo,
                number,
                body,
                author: user.login.clone(),
                created_at: state.now.clone(),
            };
            let shown = comment_json(state, &comment);
            state.comments.push(comment);
            stalled(state, json_answer(201, &shown))
        }
        ("GET", ["repos", owner, name, "issues", number, "comments"]) => {
            let repo = format!("{owner}/{name}").to_ascii_lowercase();
            let number = number.parse().unwrap_or(0);
            let listed: Vec<Value> = state
                .comments
                .iter()
                .filter(|comment| comment.repo == repo && comment.number == number)
                .map(|comment| comment_json(state, comment))
                .collect();
            paged(state, listed, path, &query)
        }
        _ => not_found(),
    };
    if request.method == "GET" {
        answer = tagged(request, answer);
    }
    answer
        .with_header("x-ratelimit-remaining", &state.remaining.to_string())
        .with_header("x-ratelimit-reset", &reset_at(&state.now))
        .with_header("x-ratelimit-resource", "core")
}

/// `answer` with a version tag of what it says, or `304` with no body when the request carries
/// that tag already.
fn tagged(request: &HttpRequest, answer: HttpAnswer) -> HttpAnswer {
    if answer.status != 200 {
        return answer;
    }
    let mut hasher = DefaultHasher::new();
    answer.body.hash(&mut hasher);
    answer
        .headers
        .iter()
        .filter(|(name, _)| name == "link")
        .for_each(|header| header.hash(&mut hasher));
    let etag = format!("W/\"{:016x}\"", hasher.finish());
    if request.header("if-none-match") == Some(etag.as_str()) {
        return HttpAnswer::new(304, "").with_header("etag", &etag);
    }
    answer.with_header("etag", &etag)
}

/// The user whose token `request` carries, if the stand-in takes it.
fn signed_in(state: &State, request: &HttpRequest) -> Option<User> {
    let token = request
        .header("authorization")?
        .strip_prefix("Bearer ")?
        .to_owned();
    state.users.iter().find(|user| user.token == token).cloned()
}

/// Whether `repo` is private and `user` may not read it.
fn hidden(state: &State, repo: &str, user: &User) -> bool {
    let repo = repo.to_ascii_lowercase();
    state.private.iter().any(|private| {
        private.repo == repo
            && !private
                .readers
                .iter()
                .any(|reader| reader.eq_ignore_ascii_case(&user.login))
    })
}

/// `answer`, written late when the test asked for the next write to stall, and never written
/// when it asked for the next write's answer to be lost.
fn stalled(state: &mut State, answer: HttpAnswer) -> HttpAnswer {
    let answer = match state.stall_next_write.take() {
        Some(delay) => answer.delayed(delay),
        None => answer,
    };
    if std::mem::take(&mut state.lose_next_write) {
        return answer.unanswered();
    }
    answer
}

/// The issues of `repo` the query asks for, newest first when it asks so, one page of them.
fn list_issues(state: &State, repo: &str, path: &str, query: &[(String, String)]) -> HttpAnswer {
    let repo = repo.to_ascii_lowercase();
    let param = |name: &str| {
        query
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    let wanted_state = param("state").unwrap_or("open");
    let sort_updated = param("sort") == Some("updated");
    let mut listed: Vec<&GitHubIssue> = state
        .issues
        .iter()
        .filter(|issue| issue.repo == repo)
        .filter(|issue| param("creator").is_none_or(|creator| issue.author == creator))
        .filter(|issue| wanted_state == "all" || issue.state == wanted_state)
        .filter(|issue| param("since").is_none_or(|since| issue.updated_at.as_str() >= since))
        .collect();
    listed.sort_by(|a, b| {
        if sort_updated {
            a.updated_at
                .cmp(&b.updated_at)
                .then(a.number.cmp(&b.number))
        } else {
            a.created_at
                .cmp(&b.created_at)
                .then(a.number.cmp(&b.number))
        }
    });
    if param("direction") != Some("asc") {
        listed.reverse();
    }
    let shown = listed
        .into_iter()
        .map(|issue| issue_json(state, issue))
        .collect();
    paged(state, shown, path, query)
}

/// The comments on the issues and pull requests of `repo` changed at the query's `since` or
/// later, newest change first when it asks so, one page of them.
fn list_comments(state: &State, repo: &str, path: &str, query: &[(String, String)]) -> HttpAnswer {
    let repo = repo.to_ascii_lowercase();
    let since = query
        .iter()
        .find(|(key, _)| key == "since")
        .map(|(_, value)| value.as_str());
    let mut listed: Vec<&GitHubComment> = state
        .comments
        .iter()
        .filter(|comment| comment.repo == repo)
        .filter(|comment| since.is_none_or(|since| comment.created_at.as_str() >= since))
        .collect();
    listed.sort_by(|a, b| a.created_at.cmp(&b.created_at).then(a.id.cmp(&b.id)));
    let ascending = query
        .iter()
        .any(|(key, value)| key == "direction" && value == "asc");
    if !ascending {
        listed.reverse();
    }
    let shown = listed
        .into_iter()
        .map(|comment| comment_json(state, comment))
        .collect();
    paged(state, shown, path, query)
}

/// The page of `all` the query asks for, with a `Link` header naming the next one when there is
/// one.
fn paged(state: &State, all: Vec<Value>, path: &str, query: &[(String, String)]) -> HttpAnswer {
    let param = |name: &str| {
        query
            .iter()
            .find(|(key, _)| key == name)
            .and_then(|(_, value)| value.parse::<usize>().ok())
    };
    let size = param("per_page")
        .unwrap_or(DEFAULT_PAGE)
        .clamp(1, LARGEST_PAGE);
    let page = param("page").unwrap_or(1).max(1);
    let start = (page - 1) * size;
    let shown: Vec<Value> = all.iter().skip(start).take(size).cloned().collect();
    let mut answer = json_answer(200, &Value::Array(shown));
    if all.len() > start + size {
        let kept: Vec<String> = query
            .iter()
            .filter(|(key, _)| key != "page")
            .map(|(key, value)| format!("{key}={value}"))
            .chain([format!("page={}", page + 1)])
            .collect();
        let next = format!("<{}{path}?{}>; rel=\"next\"", state.base, kept.join("&"));
        answer = answer.with_header("link", &next);
    }
    answer
}

fn issue_json(state: &State, issue: &GitHubIssue) -> Value {
    let kind = if issue.pull_request { "pull" } else { "issues" };
    let mut shown = json!({
        "id": issue.number + 500_000,
        "number": issue.number,
        "title": issue.title,
        "body": issue.body,
        "user": { "login": issue.author },
        "assignees": issue.assignees.iter().map(|login| json!({ "login": login })).collect::<Vec<_>>(),
        "state": issue.state,
        "state_reason": issue.state_reason,
        "created_at": issue.created_at,
        "updated_at": issue.updated_at,
        "html_url": format!("{}/{}/{kind}/{}", state.base, issue.repo, issue.number),
    });
    if issue.pull_request {
        shown["pull_request"] =
            json!({ "url": format!("{}/repos/{}/pulls/{}", state.base, issue.repo, issue.number) });
    }
    shown
}

fn comment_json(state: &State, comment: &GitHubComment) -> Value {
    let on_pull = state.issues.iter().any(|issue| {
        issue.repo == comment.repo && issue.number == comment.number && issue.pull_request
    });
    let kind = if on_pull { "pull" } else { "issues" };
    json!({
        "id": comment.id,
        "body": comment.body,
        "user": { "login": comment.author },
        "created_at": comment.created_at,
        "updated_at": comment.created_at,
        "html_url": format!("{}/{}/{kind}/{}#issuecomment-{}", state.base, comment.repo, comment.number, comment.id),
        "issue_url": format!("{}/repos/{}/issues/{}", state.base, comment.repo, comment.number),
    })
}

fn json_answer(status: u16, body: &Value) -> HttpAnswer {
    HttpAnswer::new(status, &body.to_string())
}

fn not_found() -> HttpAnswer {
    HttpAnswer::new(404, r#"{"message":"Not Found"}"#)
}

fn refused_token() -> HttpAnswer {
    HttpAnswer::new(401, r#"{"message":"Bad credentials"}"#)
}

fn parse_body(request: &HttpRequest) -> Value {
    serde_json::from_slice(&request.body).unwrap_or(Value::Null)
}

fn text_of(body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// The logins field `name` of `body` lists; none when it is absent.
fn logins_of(body: &Value, name: &str) -> Vec<String> {
    body.get(name)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// The pairs of a query string, each value percent-decoded.
fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(key), decode(value))
        })
        .collect()
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match bytes[at] {
            b'%' if at + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[at + 1..at + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        at += 3;
                    }
                    Err(_) => {
                        out.push(b'%');
                        at += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                at += 1;
            }
            byte => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// When every allowance starts again, an hour after `now` (`YYYY-MM-DDTHH:MM:SSZ`), in seconds
/// since the epoch; the time of the stand-in's default `now` when `now` does not read so.
fn reset_at(now: &str) -> String {
    unix_seconds(now)
        .or_else(|| unix_seconds(START))
        .map_or_else(String::new, |at| (at + RESET_AFTER).to_string())
}

/// The seconds since the epoch of a UTC time written `YYYY-MM-DDTHH:MM:SSZ`.
fn unix_seconds(text: &str) -> Option<i64> {
    let number = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let of_era = shifted - era * 400;
    let month_index = (month + 9) % 12;
    let of_year = (153 * month_index + 2) / 5 + day - 1;
    let of_era_days = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    let days = era * 146_097 + of_era_days - 719_468;
    Some(days * 86_400 + hour * 3600 + minute * 60 + second)
}
