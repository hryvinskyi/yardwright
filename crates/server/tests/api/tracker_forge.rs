//! The forge inside the server, through the real router over a real SQLite file and the GitHub
//! adapter pointed at a stand-in for GitHub: each pass is the one the server runs on a schedule,
//! called directly with the clock the test moves. A pull request a claim in review waits for that
//! is merged on GitHub completes the claim once, however many passes see it, one that records the
//! pull request after its merge was seen included, and one closed unmerged sends the claim back to
//! work; whether it merges cleanly reaches yw when it changes. A
//! member's comment on a pull request is posted once, even when the answer to its first post was
//! lost. While the tracker owns the forge, an outside forge's reports are refused.
//!
//! The forge writes the commit status the server decides on the head of each open pull request a
//! member opened, once per change, under the reader's token and within that token's hour of
//! writes; it measures what each claimed branch changes against its base into the footprint of
//! every item claimed on it, asking again with the tag of the last answer; and it ends a hold that
//! waits for a workflow run once that run completed.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use time::Duration;

use yw_app::ports::{Clock, Store};
use yw_domain::member::Role;
use yw_domain::repo::RepoId;
use yw_fake_endpoints::{FakeGitHub, HttpAnswer};

use crate::support::{Person, World, assert_error, checkout_of};
use crate::ui_support::sign_in;

#[path = "tracker_label_filing.rs"]
mod labels;

const ALICE_TOKEN: &str = "ghp_madeUpAliceToken0000000000000000006";
const BOB_TOKEN: &str = "ghp_madeUpBobToken000000000000000000002";
const REPO: &str = "acme/widgets";
const COLUMNS: &[&str] = &["Todo", "In progress", "Code review", "Ready for QA", "Done"];
const C1: &str = "1111111111111111111111111111111111111111";
const C2: &str = "2222222222222222222222222222222222222222";

/// The tracker table of a project of one repository, `acme/widgets`, read by alice.
fn settings() -> Value {
    with_statuses(false)
}

/// The same project, whose repository wants a commit status on its pull requests when
/// `statuses`, with a slot that freezes `main` and one a deploy holds until its run ends.
fn with_statuses(statuses: bool) -> Value {
    json!({
        "stale_after": "1h",
        "release_after": "1d",
        "repos": [{"id": "widgets", "remote": "https://github.com/acme/widgets.git",
                   "pr_status": {"enabled": statuses}}],
        "slots": [{"name": "migrate", "max_hold": "1h", "freezes": ["widgets:refs/heads/main"]},
                  {"name": "deploy", "max_hold": "2h"}],
        "tracker": {
            "kind": "github",
            "board": {"owner": "acme", "number": 1, "owner_type": "organization"},
            "repos": [REPO],
            "default_repo": REPO,
            "reader": "alice",
            "publish": {"when": "claimed_or_severity", "min_severity": "S1"},
            "columns": {"published": "Todo", "claimed": "In progress",
                        "in_review": "Code review", "ready_for_qa": "Ready for QA"},
        },
    })
}

/// GitHub's stand-in with acme's board and the tokens of alice and bob; a project whose server
/// reaches it, with alice its admin and the tracker's reader and bob a member, both with their
/// tokens stored; and an item of bob's, published as issue 1 and claimed by him.
struct Hub {
    github: FakeGitHub,
    world: World,
    alice: Person,
    bob: Person,
    bob_session: u64,
    item: u64,
    minutes: i64,
}

impl Hub {
    async fn new() -> Self {
        Self::with(settings()).await
    }

    async fn with(settings: Value) -> Self {
        let github = FakeGitHub::start().unwrap();
        github.board("acme", 1, &[("Status", COLUMNS)]);
        github.user(ALICE_TOKEN, "alice-gh", Some("repo, project"));
        github.user(BOB_TOKEN, "bob-gh", Some("repo, project"));
        github.set_now("2026-03-02T09:00:00Z");
        let world = World::on_github(&github).await;
        let alice = world.project("widgets", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        let session = world.session(&bob, "laptop").await;
        for (who, token) in [(&alice, ALICE_TOKEN), (&bob, BOB_TOKEN)] {
            let stored = world.put_text(who, "/v1/tracker/token", token).await;
            assert_eq!(stored.status, StatusCode::OK, "{}", stored.body);
        }
        let applied = world.put(&alice, "/v1/admin/settings", settings).await;
        assert_eq!(applied.status, StatusCode::OK, "{}", applied.body);
        let created = world
            .post(&alice, "/v1/items", json!({"title": "Refund rounding"}))
            .await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
        let item = created.body["item"]["id"].as_u64().unwrap();
        let claimed = world
            .post(
                &bob,
                &format!("/v1/items/{item}/claim"),
                json!({"session_id": session}),
            )
            .await;
        assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
        let hub = Self {
            github,
            world,
            alice,
            bob,
            bob_session: session,
            item,
            minutes: 0,
        };
        hub.pass().await;
        hub
    }

    /// Moves the project's clock and GitHub's on by `minutes`, within the first day.
    fn later(&mut self, minutes: i64) {
        self.minutes += minutes;
        self.world.fakes.clock.advance(Duration::minutes(minutes));
        let hours = 9 + self.minutes / 60;
        let rest = self.minutes % 60;
        self.github
            .set_now(&format!("2026-03-02T{hours:02}:{rest:02}:00Z"));
    }

    /// One pass of the forge, as the server runs it.
    async fn forge(&self) {
        let report = self.world.app.tracker_forge.execute().await.unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
    }

    /// One pass of the worker, as the server runs it.
    async fn pass(&self) {
        let report = self.world.app.tracker_worker.execute().await.unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
    }

    /// Bob opens a pull request from his own branch into `main`, and his claim records it.
    async fn in_review(&self) -> u64 {
        let number = self
            .github
            .open_pull_request(REPO, "bob-gh", "Round refunds");
        self.record_on(self.item, json!({"pr": format!("{REPO}#{number}")}))
            .await;
        number
    }

    /// Bob records a pull request on his claim of `item`, as `body` names it.
    async fn record_on(&self, item: u64, body: Value) {
        let reviewed = self
            .world
            .post(&self.bob, &format!("/v1/items/{item}/review"), body)
            .await;
        assert_eq!(reviewed.status, StatusCode::OK, "{}", reviewed.body);
    }

    /// Another item, claimed by bob in the same session with his work on `branches`.
    async fn another_claim(&self, branches: Value) -> u64 {
        let created = self
            .world
            .post(
                &self.alice,
                "/v1/items",
                json!({"title": "Refund receipts"}),
            )
            .await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
        let item = created.body["item"]["id"].as_u64().unwrap();
        let claimed = self
            .world
            .post(
                &self.bob,
                &format!("/v1/items/{item}/claim"),
                json!({"session_id": self.bob_session, "branches": branches}),
            )
            .await;
        assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
        item
    }

    async fn shown(&self) -> Value {
        self.shown_item(self.item).await
    }

    async fn shown_item(&self, item: u64) -> Value {
        let shown = self
            .world
            .get(&self.alice, &format!("/v1/items/{item}"))
            .await;
        assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
        shown.body
    }

    /// The kinds of the project's events, oldest first.
    async fn kinds(&self) -> Vec<String> {
        let events = self.world.get(&self.alice, "/v1/events").await;
        events.body["events"]
            .as_array()
            .unwrap()
            .iter()
            .map(|event| event["kind"].as_str().unwrap().to_owned())
            .collect()
    }

    async fn count(&self, kind: &str) -> usize {
        self.kinds()
            .await
            .iter()
            .filter(|known| *known == kind)
            .count()
    }

    async fn status(&self) -> Value {
        let answer = self.world.get(&self.alice, "/v1/tracker/status").await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.body["tracker"].clone()
    }

    /// Whether somebody holds `slot`.
    async fn held(&self, slot: &str) -> bool {
        let shown = self
            .world
            .get(&self.alice, &format!("/v1/slots/{slot}"))
            .await;
        assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
        !shown.body["slot"]["hold"].is_null()
    }

    /// Bob's session works on `branch` of the repository, which his claim records.
    async fn on_branch(&self, branch: &str) {
        let beat = self
            .world
            .post(
                &self.bob,
                "/v1/heartbeat",
                json!({"session_id": self.bob_session, "checkout": checkout_of(self.bob_session),
                       "repo": "widgets", "branch": branch}),
            )
            .await;
        assert_eq!(beat.status, StatusCode::OK, "{}", beat.body);
    }

    /// Bob renews his claim of `item`, naming `branch` as the one its work is on.
    async fn name_branch(&self, item: u64, branch: &str) {
        let renewed = self
            .world
            .post(
                &self.bob,
                &format!("/v1/items/{item}/claim"),
                json!({"session_id": self.bob_session, "branches": {"widgets": branch}}),
            )
            .await;
        assert_eq!(renewed.status, StatusCode::OK, "{}", renewed.body);
    }

    /// The statuses on commit `sha` of the repository, oldest first, as `state: description`.
    fn statuses(&self, sha: &str) -> Vec<String> {
        self.github
            .statuses(REPO, sha)
            .iter()
            .map(|status| {
                assert_eq!(status.context, "dibs");
                assert_eq!(
                    status.author, "alice-gh",
                    "written under the reader's token"
                );
                format!("{}: {}", status.state, status.description)
            })
            .collect()
    }

    /// The paths of the item's footprint in the repository, and the merge base it is measured
    /// from.
    async fn footprint(&self) -> Option<(Vec<String>, String, String)> {
        self.footprint_of(self.item).await
    }

    async fn footprint_of(&self, item: u64) -> Option<(Vec<String>, String, String)> {
        let mut read = self.world.store.read().await.unwrap();
        let repo = RepoId::parse("widgets").unwrap();
        read.footprint(
            self.alice.actor.project,
            yw_domain::ids::ItemId(item),
            &repo,
        )
        .await
        .unwrap()
        .map(|(footprint, paths)| {
            (
                paths.iter().map(|path| path.as_str().to_owned()).collect(),
                footprint.base.branch.as_str().to_owned(),
                footprint.base.sha.as_str().to_owned(),
            )
        })
    }

    /// The requests for `path` of the repository made after the first `before`, with whether each
    /// was sent with the tag of an answer before it.
    fn asked_since(&self, before: usize, path: &str) -> Vec<bool> {
        let path = format!("/repos/{REPO}{path}");
        self.github.requests()[before..]
            .iter()
            .filter(|request| request.path.split('?').next() == Some(path.as_str()))
            .map(|request| request.header("if-none-match").is_some())
            .collect()
    }

    async fn comment(&self, number: u64, key: &str) -> crate::support::Answer {
        self.world
            .post(
                &self.alice,
                "/v1/tracker/comments",
                json!({"repo": REPO, "number": number, "key": key,
                       "body": "Shipped in release 7."}),
            )
            .await
    }
}

#[tokio::test]
async fn a_merge_the_forge_sees_completes_the_claim_waiting_for_it_once_however_many_passes_see_it()
{
    let mut hub = Hub::new().await;
    let number = hub.in_review().await;
    hub.forge().await;
    hub.later(5);
    hub.github.merge_pull_request(REPO, number, C1);

    hub.later(1);
    hub.forge().await;
    let after_first = hub.kinds().await;
    hub.later(2);
    hub.forge().await;

    let shown = hub.shown().await;
    assert_eq!(shown["item"]["status"], "done");
    assert_eq!(hub.count("completed_by_merge").await, 1);
    assert_eq!(hub.count("pr_merged").await, 1);
    assert_eq!(
        hub.kinds().await,
        after_first,
        "a pass over the same answers records nothing"
    );
    let status = hub.status().await;
    let forge = &status["passes"]["forge"];
    assert!(forge["last_ended_at"].is_string(), "{status}");
    assert!(forge["cursors"][REPO].is_string(), "{status}");
}

#[tokio::test]
async fn a_pull_request_titled_with_the_issue_of_its_authors_claim_is_recorded_on_it() {
    let hub = Hub::new().await;
    let other = hub.another_claim(json!({"widgets": "bob/receipts"})).await;
    let number = hub
        .github
        .open_pull_request(REPO, "bob-gh", "Round refunds (#1)");
    assert!(
        ![hub.item, other].contains(&number),
        "its branch, named by its own number, names no item"
    );
    hub.forge().await;
    let prs = |shown: Value| shown["claim"]["review"]["prs"].clone();
    assert_eq!(prs(hub.shown().await), json!([format!("{REPO}#{number}")]));
    assert_eq!(prs(hub.shown_item(other).await), Value::Null);
}

#[tokio::test]
async fn a_claim_that_records_a_pull_request_whose_merge_is_recorded_completes_at_the_next_pass() {
    let mut hub = Hub::new().await;
    let number = hub.in_review().await;
    hub.github.merge_pull_request(REPO, number, C1);
    hub.later(60);
    hub.forge().await;
    assert_eq!(hub.shown().await["item"]["status"], "done");
    let late = hub.another_claim(json!({})).await;
    hub.record_on(late, json!({"pr": format!("{REPO}#{number}")}))
        .await;
    let (alone, files) = (format!("/pulls/{number}"), format!("/pulls/{number}/files"));

    hub.later(2);
    let before = hub.github.requests().len();
    hub.forge().await;

    assert_eq!(hub.shown_item(late).await["item"]["status"], "done");
    assert_eq!(hub.count("pr_merged").await, 2);
    assert_eq!(hub.count("completed_by_merge").await, 2);
    assert_eq!(hub.asked_since(before, &alone).len(), 1);
    assert_eq!(hub.asked_since(before, &files).len(), 1);

    let settled = hub.kinds().await;
    hub.later(2);
    let before = hub.github.requests().len();
    hub.forge().await;
    assert_eq!(hub.kinds().await, settled);
    assert!(
        !hub.asked_since(before, &alone).contains(&false)
            && hub.asked_since(before, &files).is_empty(),
        "a merge no claim waits for is not read whole again"
    );
}

#[tokio::test]
async fn a_close_the_forge_sees_sends_the_claim_back_to_work() {
    let mut hub = Hub::new().await;
    let number = hub.in_review().await;
    hub.forge().await;
    hub.later(5);
    hub.github.close_issue(REPO, number);

    hub.later(1);
    hub.forge().await;

    let shown = hub.shown().await;
    assert_eq!(shown["item"]["status"], "claimed");
    assert_eq!(shown["claim"]["state"], "working", "{shown}");
    assert_eq!(hub.count("pr_closed").await, 1);
    assert_eq!(hub.count("review_ended").await, 1);
}

#[tokio::test]
async fn a_merge_made_while_no_forge_ran_completes_the_claim_at_the_first_pass() {
    let mut hub = Hub::new().await;
    let number = hub.in_review().await;
    hub.github.merge_pull_request(REPO, number, C1);
    hub.later(60);

    hub.forge().await;

    assert_eq!(hub.shown().await["item"]["status"], "done");
    assert_eq!(hub.count("completed_by_merge").await, 1);
}

#[tokio::test]
async fn mergeability_is_recorded_when_it_changes_and_an_answer_github_still_works_out_records_nothing()
 {
    let mut hub = Hub::new().await;
    let number = hub.in_review().await;
    hub.forge().await;
    assert_eq!(hub.count("pr_state_reported").await, 0);

    hub.github.set_mergeable(REPO, number, None);
    hub.later(2);
    hub.forge().await;
    assert_eq!(
        hub.count("pr_state_reported").await,
        0,
        "unknown is not a change"
    );

    hub.github.set_mergeable(REPO, number, Some(false));
    hub.later(2);
    hub.forge().await;
    hub.later(2);
    hub.forge().await;
    assert_eq!(hub.count("pr_state_reported").await, 1);
}

#[tokio::test]
async fn a_comment_filed_twice_whose_first_post_lost_its_answer_shows_once_on_the_pull_request() {
    let mut hub = Hub::new().await;
    let number = hub.github.open_pull_request(REPO, "carol-gh", "Release 7");

    let first = hub.comment(number, "release-7").await;
    let second = hub.comment(number, "release-7").await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);
    assert_eq!(second.status, StatusCode::OK, "{}", second.body);
    assert_eq!(first.body["action"]["id"], second.body["action"]["id"]);
    hub.github.lose_next_write_answer();
    hub.pass().await;
    hub.later(30);
    hub.pass().await;

    let comments = hub.github.comments(REPO, number);
    assert_eq!(comments.len(), 1, "{comments:?}");
    assert!(comments[0].body.starts_with("Shipped in release 7."));
    assert!(comments[0].body.contains("<!-- yw comment release-7 -->"));
    assert_eq!(comments[0].author, "alice-gh");
}

/// Files `body` as `who` on pull request `number` under the key `review:acme/widgets#42`.
async fn file_review(hub: &Hub, who: &Person, number: u64, body: &str) -> crate::support::Answer {
    hub.world
        .post(
            who,
            "/v1/tracker/comments",
            json!({"repo": REPO, "number": number, "key": "review:acme/widgets#42",
                   "body": body}),
        )
        .await
}

#[tokio::test]
async fn a_key_answers_only_its_own_filing_again_and_refuses_another_naming_the_key() {
    let hub = Hub::new().await;
    let number = hub.github.open_pull_request(REPO, "carol-gh", "Release 7");
    let first = file_review(&hub, &hub.bob, number, "Looks good.").await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);

    let by_another = file_review(&hub, &hub.alice, number, "Ship it.").await;
    let on_another = file_review(&hub, &hub.bob, number + 1, "Looks good.").await;
    let again = file_review(&hub, &hub.bob, number, "Looks good, with one nit.").await;

    for refused in [&by_another, &on_another] {
        assert_error(refused, StatusCode::CONFLICT, "comment_key_taken");
        assert_eq!(
            refused.body["error"]["details"]["key"],
            "review:acme/widgets#42"
        );
    }
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body["action"]["id"], first.body["action"]["id"]);
    assert_eq!(hub.status().await["actions"]["queued"], 1);
}

#[tokio::test]
async fn a_comment_reaches_only_a_repository_the_tracker_lists() {
    let hub = Hub::new().await;
    let unlisted = hub
        .world
        .post(
            &hub.alice,
            "/v1/tracker/comments",
            json!({"repo": "acme/gadgets", "number": 3, "key": "release-7", "body": "Shipped."}),
        )
        .await;
    assert_error(&unlisted, StatusCode::UNPROCESSABLE_ENTITY, "unknown_repo");
    let other = hub.world.project("gadgets", "carol").await;
    let off = hub
        .world
        .post(
            &other,
            "/v1/tracker/comments",
            json!({"repo": REPO, "number": 3, "key": "release-7", "body": "Shipped."}),
        )
        .await;
    assert_error(&off, StatusCode::CONFLICT, "tracker_off");
    assert_eq!(hub.status().await["actions"]["queued"], 0);
}

#[tokio::test]
async fn an_outside_forges_reports_are_refused_while_the_tracker_owns_the_forge() {
    let hub = Hub::new().await;
    let number = hub.in_review().await;
    let forge = hub.world.member(&hub.alice, "forge", Role::Importer).await;
    let pr = format!("{REPO}#{number}");
    let item = hub.item;
    let reports = [
        (
            "POST",
            "/v1/prs/merged".to_owned(),
            json!({"pr": pr, "base": "main", "merged_at": "2026-03-02T10:00:00Z"}),
        ),
        ("POST", "/v1/prs/closed".to_owned(), json!({"pr": pr})),
        (
            "POST",
            "/v1/prs/state".to_owned(),
            json!({"pr": pr, "mergeable": false}),
        ),
        (
            "GET",
            "/v1/pr-status?repo=widgets&base=main".to_owned(),
            Value::Null,
        ),
        (
            "PUT",
            format!("/v1/items/{item}/footprint"),
            json!({"repo": "widgets", "branch": "bob/1-refunds", "base": "main",
                   "base_sha": C1, "base_at": "2026-03-02T09:00:00Z",
                   "paths": ["src/refunds.rs"]}),
        ),
        (
            "POST",
            "/v1/slots/deploy/run-finished".to_owned(),
            json!({"workflow": "deploy.yml", "sha": C1, "conclusion": "success"}),
        ),
    ];
    let before = hub.kinds().await;

    for (method, path, body) in reports {
        let answer = match method {
            "POST" => hub.world.post(&forge, &path, body).await,
            "PUT" => hub.world.put(&forge, &path, body).await,
            _ => hub.world.get(&forge, &path).await,
        };
        assert_error(&answer, StatusCode::CONFLICT, "tracker_owns_forge");
        assert!(
            answer.body["error"]["message"]
                .as_str()
                .is_some_and(|message| message.contains("GitHub")),
            "{path}: {}",
            answer.body
        );
    }

    assert_eq!(hub.kinds().await, before, "nothing changed");
    assert_eq!(hub.shown().await["claim"]["state"], "in_review");
    let claims = hub.world.get(&forge, "/v1/review-claims").await;
    assert_eq!(claims.status, StatusCode::OK, "{}", claims.body);
}

#[tokio::test]
async fn the_forge_stops_once_the_readers_allowance_is_low_and_its_status_says_where() {
    let hub = Hub::new().await;
    hub.in_review().await;
    hub.github.allowance_left(900);
    let before = hub.github.requests().len();

    hub.forge().await;

    let read: Vec<String> = hub.github.requests()[before..]
        .iter()
        .map(|request| request.path.clone())
        .collect();
    assert!(
        !read.is_empty()
            && read
                .iter()
                .all(|path| path.starts_with("/repos/acme/widgets/pulls?")),
        "only the first step's listing is read: {read:?}"
    );
    let status = hub.status().await;
    let stopped = &status["passes"]["forge"]["stopped"];
    assert_eq!(stopped["reason"], "reader_allowance", "{status}");
    assert_eq!(stopped["resumes_at"], format!("reviews {REPO}"));
}

#[tokio::test]
async fn a_read_github_did_not_answer_is_named_in_the_status() {
    let hub = Hub::new().await;
    hub.github.then_answer(yw_fake_endpoints::HttpAnswer::new(
        502,
        r#"{"message":"Bad gateway"}"#,
    ));

    hub.forge().await;

    let status = hub.status().await;
    let unread = status["passes"]["forge"]["unread"].as_array().unwrap();
    assert_eq!(unread.len(), 1, "{status}");
    assert!(unread[0].as_str().unwrap().contains(REPO), "{status}");
}

#[tokio::test]
async fn a_members_pull_request_carries_the_status_the_server_decides_once_per_change_and_one_success_when_no_longer_wanted()
 {
    let mut hub = Hub::with(with_statuses(true)).await;
    let bobs = hub
        .github
        .open_pull_request(REPO, "bob-gh", "Round refunds");
    let carols = hub.github.open_pull_request(REPO, "carol-gh", "Fix a typo");
    let head = hub.github.head_of(REPO, bobs);

    hub.forge().await;
    hub.later(2);
    hub.forge().await;
    assert_eq!(
        hub.statuses(&head),
        ["success: Nothing freezes the base branch; it may be merged."]
    );
    assert!(
        hub.github
            .statuses(REPO, &hub.github.head_of(REPO, carols))
            .is_empty(),
        "a pull request no member opened gets none"
    );

    let desk = hub.world.session(&hub.alice, "desk").await;
    let taken = hub
        .world
        .post(
            &hub.alice,
            "/v1/slots/migrate/take",
            json!({"session_id": desk, "purpose": "rename the invoices table"}),
        )
        .await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    hub.later(2);
    hub.forge().await;
    hub.later(2);
    hub.forge().await;
    let written = hub.statuses(&head);
    assert_eq!(written.len(), 2, "{written:?}");
    assert!(
        written[1].starts_with("failure: A freezing action"),
        "{written:?}"
    );

    let status = hub.status().await;
    let shown = status["statuses"].as_array().unwrap();
    assert_eq!(shown.len(), 1, "{status}");
    assert_eq!(shown[0]["repo"], REPO);
    assert_eq!(shown[0]["sha"], head.as_str());
    assert_eq!(shown[0]["state"], "failure");
    let alices: Vec<&Value> = status["writes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|line| line["member"] == "alice")
        .collect();
    assert_eq!(
        alices,
        [&json!({"member": "alice", "last_hour": 2})],
        "{status}"
    );

    let off = hub
        .world
        .put(&hub.alice, "/v1/admin/settings", with_statuses(false))
        .await;
    assert_eq!(off.status, StatusCode::OK, "{}", off.body);
    hub.later(2);
    hub.forge().await;
    hub.later(2);
    hub.forge().await;
    let written = hub.statuses(&head);
    assert_eq!(written.len(), 3, "{written:?}");
    assert_eq!(written[2], "success: no longer checked by dibs");
}

#[tokio::test]
async fn a_readers_hour_that_holds_four_hundred_writes_leaves_the_statuses_for_a_later_hour() {
    let mut hub = Hub::with(with_statuses(true)).await;
    let bobs = hub
        .github
        .open_pull_request(REPO, "bob-gh", "Round refunds");
    let head = hub.github.head_of(REPO, bobs);
    let now = hub.world.fakes.clock.now();
    let mut work = hub.world.store.begin().await.unwrap();
    for _ in 0..400 {
        work.record_tracker_write(hub.alice.actor.project, hub.alice.actor.member, now)
            .await
            .unwrap();
    }
    work.commit().await.unwrap();

    hub.forge().await;
    assert!(hub.statuses(&head).is_empty());

    hub.later(61);
    hub.forge().await;
    assert_eq!(hub.statuses(&head).len(), 1);
}

#[tokio::test]
async fn a_pass_writes_twenty_statuses_and_the_rest_wait_for_the_next_pass() {
    let mut hub = Hub::with(with_statuses(true)).await;
    let heads: Vec<String> = (0..21)
        .map(|n| {
            let author = if n % 2 == 0 { "bob-gh" } else { "BOB-GH" };
            let number = hub
                .github
                .open_pull_request(REPO, author, &format!("Part {n}"));
            hub.github.head_of(REPO, number)
        })
        .collect();
    let carrying = |hub: &Hub| {
        heads
            .iter()
            .filter(|head| !hub.github.statuses(REPO, head).is_empty())
            .count()
    };

    hub.forge().await;
    assert_eq!(
        carrying(&hub),
        20,
        "bob's pull requests, his login written in any case"
    );
    hub.later(2);
    hub.forge().await;
    assert_eq!(carrying(&hub), 21);
}

const BASE_AT: &str = "2026-03-02T08:00:00Z";

#[tokio::test]
async fn a_claimed_branch_gives_the_item_its_footprint_and_an_unchanged_comparison_sends_nothing() {
    let mut hub = Hub::new().await;
    hub.on_branch("bob/1-refunds").await;
    hub.github.branch(
        REPO,
        "bob/1-refunds",
        C1,
        BASE_AT,
        &[
            ("src/refunds.rs", None),
            ("src/money.rs", Some("src/cents.rs")),
        ],
    );

    hub.forge().await;
    assert_eq!(
        hub.footprint().await,
        Some((
            vec![
                "src/cents.rs".to_owned(),
                "src/money.rs".to_owned(),
                "src/refunds.rs".to_owned()
            ],
            "main".to_owned(),
            C1.to_owned()
        ))
    );
    assert_eq!(hub.count("footprint_changed").await, 1);
    let browser = sign_in(&hub.world, &hub.alice).await;
    let page = browser
        .get(&hub.world, &format!("/ui/items/{}", hub.item))
        .await;
    assert!(
        page.text.contains("1 ahead of main, 0 behind"),
        "{}",
        page.text
    );

    hub.later(2);
    let before = hub.github.requests().len();
    hub.forge().await;
    let compared: Vec<_> = hub.github.requests()[before..]
        .iter()
        .filter(|request| request.path.contains("/compare/main...bob/1-refunds"))
        .cloned()
        .collect();
    assert_eq!(compared.len(), 1);
    assert!(
        compared[0].header("if-none-match").is_some(),
        "asked with the tag of the last answer"
    );
    assert_eq!(hub.count("footprint_changed").await, 1);

    hub.github.branch(
        REPO,
        "bob/1-refunds",
        C1,
        BASE_AT,
        &[("src/refunds.rs", None), ("src/rates.rs", None)],
    );
    hub.later(2);
    hub.forge().await;
    assert_eq!(hub.count("footprint_changed").await, 2);
    assert_eq!(
        hub.footprint().await.map(|(paths, _, _)| paths),
        Some(vec!["src/rates.rs".to_owned(), "src/refunds.rs".to_owned()])
    );
}

#[tokio::test]
async fn a_claim_that_joins_a_measured_branch_gets_its_footprint_too() {
    let mut hub = Hub::new().await;
    let branch = "bob/1-refunds";
    let compare = format!("/compare/main...{branch}");
    hub.on_branch(branch).await;
    hub.github
        .branch(REPO, branch, C1, BASE_AT, &[("src/refunds.rs", None)]);
    hub.forge().await;
    let measured = hub.footprint().await;
    assert!(measured.is_some());
    let second = hub.another_claim(json!({"widgets": branch})).await;

    hub.later(2);
    hub.forge().await;

    assert_eq!(hub.footprint_of(second).await, measured);
    assert_eq!(hub.footprint().await, measured);
    let recorded = hub.kinds().await;

    hub.later(2);
    let before = hub.github.requests().len();
    hub.forge().await;
    assert_eq!(
        hub.asked_since(before, &compare),
        [true],
        "asked once for both claims, with the tag of the last answer"
    );
    assert_eq!(hub.kinds().await, recorded);
}

#[tokio::test]
async fn a_claim_that_goes_on_after_its_branch_merged_is_not_given_that_branchs_footprint_again() {
    let mut hub = Hub::new().await;
    let number = hub
        .github
        .open_pull_request(REPO, "bob-gh", "Round refunds");
    let branch = format!("bob-gh/{number}");
    hub.github
        .branch(REPO, &branch, C1, BASE_AT, &[("src/refunds.rs", None)]);
    let pr = json!({"pr": format!("{REPO}#{number}"), "head": branch, "more": true});
    hub.record_on(hub.item, pr).await;
    hub.forge().await;
    assert!(hub.footprint().await.is_some());

    hub.later(5);
    hub.github.merge_pull_request(REPO, number, C1);
    hub.later(1);
    hub.forge().await;
    assert_eq!(hub.shown().await["claim"]["state"], "working");
    assert_eq!(hub.footprint().await, None);
    hub.name_branch(hub.item, &branch).await;
    hub.later(2);
    let before = hub.github.requests().len();
    hub.forge().await;

    assert_eq!(
        hub.asked_since(before, &format!("/branches/{branch}"))
            .len(),
        1,
        "where the branch the claim still records stands is asked"
    );
    assert_eq!(hub.footprint().await, None);
}

#[tokio::test]
async fn a_branch_that_stands_where_it_was_merged_is_not_compared_and_no_claim_on_it_has_a_footprint()
 {
    let mut hub = Hub::new().await;
    let number = hub
        .github
        .open_pull_request(REPO, "bob-gh", "Round refunds");
    let branch = format!("bob-gh/{number}");
    hub.github
        .branch(REPO, &branch, C1, BASE_AT, &[("src/refunds.rs", None)]);
    let pr = json!({"pr": format!("{REPO}#{number}"), "head": branch, "more": true});
    hub.record_on(hub.item, pr).await;
    let beside = hub.another_claim(json!({"widgets": branch})).await;
    hub.forge().await;
    let measured = hub.footprint().await;
    assert!(measured.is_some());
    assert_eq!(hub.footprint_of(beside).await, measured);

    hub.later(5);
    hub.github.merge_pull_request(REPO, number, C1);
    let joined = hub.another_claim(json!({"widgets": branch})).await;
    hub.later(1);
    let before = hub.github.requests().len();
    hub.forge().await;

    assert!(
        hub.asked_since(before, &format!("/compare/main...{branch}"))
            .is_empty()
    );
    assert_eq!(hub.footprint().await, None);
    assert_eq!(hub.footprint_of(joined).await, None);
    assert_eq!(
        hub.footprint_of(beside).await,
        None,
        "the claim did not record the pull request, and its branch's work is in the base all the same"
    );
}

#[tokio::test]
async fn new_commits_on_a_merged_branch_give_each_claim_the_merge_left_on_it_a_footprint() {
    let mut hub = Hub::new().await;
    let number = hub
        .github
        .open_pull_request(REPO, "bob-gh", "Round refunds");
    let branch = format!("bob-gh/{number}");
    hub.github
        .branch(REPO, &branch, C1, BASE_AT, &[("src/refunds.rs", None)]);
    let left = [hub.item, hub.another_claim(json!({})).await];
    for item in left {
        let pr = json!({"pr": format!("{REPO}#{number}"), "head": branch, "more": true});
        hub.record_on(item, pr).await;
    }
    hub.github.merge_pull_request(REPO, number, C1);

    hub.later(1);
    let before = hub.github.requests().len();
    hub.forge().await;
    assert_eq!(
        hub.asked_since(before, &format!("/branches/{branch}"))
            .len(),
        1,
        "asked once for both claims"
    );
    for item in left {
        assert_eq!(hub.shown_item(item).await["claim"]["state"], "working");
        assert_eq!(
            hub.footprint_of(item).await,
            None,
            "its work is in the base"
        );
    }

    hub.github
        .branch(REPO, &branch, C1, BASE_AT, &[("src/rates.rs", None)]);
    hub.github.push(REPO, &branch, C2);
    hub.later(2);
    hub.forge().await;
    for item in left {
        assert_eq!(
            hub.footprint_of(item).await.map(|(paths, _, _)| paths),
            Some(vec!["src/rates.rs".to_owned()])
        );
    }
}

#[tokio::test]
async fn a_claim_on_a_merged_branch_waits_for_the_next_pass_when_github_does_not_say_where_it_stands()
 {
    let mut hub = Hub::new().await;
    let number = hub
        .github
        .open_pull_request(REPO, "bob-gh", "Round refunds");
    let branch = format!("bob-gh/{number}");
    hub.github
        .branch(REPO, &branch, C1, BASE_AT, &[("src/refunds.rs", None)]);
    let pr = json!({"pr": format!("{REPO}#{number}"), "head": branch, "more": true});
    hub.record_on(hub.item, pr).await;
    hub.github.merge_pull_request(REPO, number, C1);
    hub.github
        .fail_next_get(&format!("/repos/{REPO}/branches/{branch}"), 502);

    hub.later(1);
    hub.forge().await;

    assert_eq!(hub.shown().await["claim"]["state"], "working");
    assert_eq!(hub.footprint().await, None);
    assert_eq!(
        hub.status().await["passes"]["forge"]["unread"],
        json!([format!("branch {REPO} {branch}")])
    );
}

/// Bob's pull request from a branch whose one claim was measured and then released, and what that
/// claim's footprint was.
async fn left_by_its_measured_claim(hub: &mut Hub) -> (u64, String, (Vec<String>, String, String)) {
    let number = hub
        .github
        .open_pull_request(REPO, "bob-gh", "Round refunds");
    let branch = format!("bob-gh/{number}");
    hub.on_branch(&branch).await;
    hub.github
        .branch(REPO, &branch, C1, BASE_AT, &[("src/refunds.rs", None)]);
    hub.forge().await;
    let measured = hub.footprint().await.unwrap();
    let released = hub
        .world
        .post(
            &hub.bob,
            &format!("/v1/items/{}/release", hub.item),
            json!({}),
        )
        .await;
    assert_eq!(released.status, StatusCode::OK, "{}", released.body);
    assert_eq!(hub.footprint().await, None);
    hub.later(1);
    (number, branch, measured)
}

#[tokio::test]
async fn a_claim_that_takes_a_branch_its_measured_claim_left_gets_the_footprint() {
    let mut hub = Hub::new().await;
    let (_, branch, measured) = left_by_its_measured_claim(&mut hub).await;
    let next = hub.another_claim(json!({"widgets": branch})).await;

    hub.forge().await;

    assert_eq!(hub.footprint_of(next).await, Some(measured));
}

#[tokio::test]
async fn a_claim_whose_branchs_pull_request_closed_unmerged_gets_the_footprint() {
    let mut hub = Hub::new().await;
    let (number, branch, measured) = left_by_its_measured_claim(&mut hub).await;
    let next = hub.another_claim(json!({})).await;
    let pr = json!({"pr": format!("{REPO}#{number}"), "head": branch});
    hub.record_on(next, pr).await;
    hub.github.close_issue(REPO, number);

    hub.forge().await;

    assert_eq!(hub.shown_item(next).await["claim"]["state"], "working");
    assert_eq!(hub.footprint_of(next).await, Some(measured));
}

#[tokio::test]
async fn a_branch_with_its_own_open_pull_request_is_measured_against_that_pull_requests_base() {
    let hub = Hub::new().await;
    let number = hub
        .github
        .open_pull_request(REPO, "bob-gh", "Round refunds");
    hub.github.set_pull_base(REPO, number, "release");
    let branch = format!("bob-gh/{number}");
    hub.on_branch(&branch).await;
    hub.record_on(hub.item, json!({"pr": format!("{REPO}#{number}")}))
        .await;
    hub.github
        .branch(REPO, &branch, C1, BASE_AT, &[("src/refunds.rs", None)]);
    let before = hub.github.requests().len();

    hub.forge().await;

    assert_eq!(
        hub.footprint().await.map(|(_, base, _)| base),
        Some("release".to_owned())
    );
    assert!(
        !hub.github.requests()[before..]
            .iter()
            .any(|request| request.path == "/repos/acme/widgets"),
        "the repository's default branch is not asked"
    );
}

#[tokio::test]
async fn a_hold_until_a_run_ends_once_the_latest_run_of_its_workflow_for_its_commit_completed() {
    let mut hub = Hub::with(with_statuses(false)).await;
    let full = "abc1234def0000000000000000000000000000ff";
    hub.github.commits(REPO, &[C1, full]);
    let desk = hub.world.session(&hub.alice, "desk").await;
    let taken = hub
        .world
        .post(
            &hub.alice,
            "/v1/slots/deploy/take",
            json!({"session_id": desk, "purpose": "ship 2.4", "mode": "until_run",
                   "workflow": "deploy.yml", "sha": "abc1234"}),
        )
        .await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    let run = hub
        .github
        .workflow_run(REPO, ".github/workflows/deploy.yml", "Deploy", full);

    hub.forge().await;
    assert!(hub.held("deploy").await, "the run still runs");

    hub.github.finish_run(run, "success");
    hub.later(2);
    hub.forge().await;
    assert!(!hub.held("deploy").await);
    hub.later(2);
    hub.forge().await;
    assert_eq!(hub.count("slot_released").await, 1);
    let resolved = hub
        .github
        .requests()
        .iter()
        .filter(|request| {
            request
                .path
                .starts_with("/repos/acme/widgets/commits/abc1234")
        })
        .count();
    assert_eq!(resolved, 1, "the commit a hold names is resolved once");
}

#[tokio::test]
async fn the_browser_of_a_runs_member_is_given_what_reviewers_said_at_its_lines() {
    let hub = Hub::new().await;
    let number = hub.in_review().await;
    let claimed_at = hub.shown().await["claim"]["claimed_at"].clone();
    let report = json!({
        "seq": 1, "items": [{"item": hub.item, "claimed_at": claimed_at}],
        "state": "waiting_for_person", "round": 1,
    });
    let told = hub
        .world
        .put(&hub.bob, "/v1/runs/r-0123456789ab", report)
        .await;
    assert_eq!(told.status, StatusCode::OK, "{}", told.body);
    let url = format!("https://github.com/{REPO}/pull/{number}#discussion_r1");
    let threads = json!({ "data": { "repository": { "pullRequest": { "reviewThreads": {
        "pageInfo": { "hasPreviousPage": false },
        "nodes": [{
            "isResolved": false, "path": "src/bill.rs", "line": 4, "originalLine": 4,
            "diffSide": "RIGHT",
            "comments": { "pageInfo": { "hasNextPage": false }, "nodes": [{
                "body": "Up or down?", "url": url, "createdAt": "2026-03-02T09:00:00Z",
                "diffHunk": "@@ -3,0 +4 @@\n+    round(total)", "author": { "login": "alice-gh" },
            }] },
        }],
    } } } } });
    hub.github
        .then_graphql(HttpAnswer::new(200, &threads.to_string()));
    let page = sign_in(&hub.world, &hub.bob).await;
    let path = "/ui/api/runs/r-0123456789ab/reviewers";
    let read = page.script(&hub.world, Method::GET, path, None).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(
        read.body,
        json!({
            "status": "said", "pr": format!("{REPO}#{number}"), "more": false,
            "talks": [{
                "path": "src/bill.rs", "side": "now", "line": 4, "quote": "    round(total)",
                "settled": false,
                "comments": [{
                    "author": "alice-gh", "text": "Up or down?", "cut": false,
                    "at": "2026-03-02T09:00:00Z", "url": url,
                }],
            }],
        })
    );
}
