//! The tracker worker, through the real router over a real SQLite file and the GitHub adapter
//! pointed at a stand-in for GitHub: each pass is the one the server runs every 30 seconds,
//! called directly with the clock the test moves. What members do reaches GitHub under their own
//! token (the board row, the comment, the close), in the order an item's writes need; what
//! cannot be written ends blocked or failed and is listed by `GET /v1/tracker/status`; a token
//! that is missing or refused holds back only its own member's writes; and a project whose
//! tracker writes its items refuses an importer's batch.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use time::Duration;

use yw_domain::ids::ItemId;
use yw_domain::member::Role;
use yw_domain::settings::SettingsDocument;
use yw_domain::tracker::{Action, ActionKind, ActionState, issue_marker};
use yw_fake_endpoints::FakeGitHub;

use crate::support::{Person, World, assert_error};

#[path = "tracker_label_worker.rs"]
mod labels;

const ALICE_TOKEN: &str = "ghp_madeUpAliceToken0000000000000000006";
const BOB_TOKEN: &str = "ghp_madeUpBobToken000000000000000000002";
const CAROL_TOKEN: &str = "ghp_madeUpToken0000000000000000000000004";
const COLUMNS: &[&str] = &["Todo", "In progress", "Code review", "Ready for QA", "Done"];

/// The tracker table of a project of one repository, `acme/widgets`, whose board is acme's
/// board 1 with its columns mapped, read by alice, publishing as `publish` says.
fn settings(publish: &Value) -> Value {
    json!({
        "stale_after": "1h",
        "release_after": "1d",
        "repos": [{"id": "widgets", "remote": "https://github.com/acme/widgets.git"}],
        "tracker": {
            "kind": "github",
            "board": {"owner": "acme", "number": 1, "owner_type": "organization"},
            "repos": ["acme/widgets"],
            "default_repo": "acme/widgets",
            "reader": "alice",
            "publish": publish,
            "columns": {"published": "Todo", "claimed": "In progress",
                        "in_review": "Code review", "ready_for_qa": "Ready for QA"},
        },
    })
}

fn claimed_or_severity() -> Value {
    json!({"when": "claimed_or_severity", "min_severity": "S3"})
}

/// GitHub's stand-in with acme's board and the tokens of alice, bob and carol; a project whose
/// server reaches it, with alice its admin and the tracker's reader, bob and carol members with
/// a session each. Alice and bob store their tokens; carol has stored none.
struct Hub {
    github: FakeGitHub,
    world: World,
    alice: Person,
    bob: Person,
    carol: Person,
    alice_session: u64,
    bob_session: u64,
}

impl Hub {
    async fn new(publish: &Value) -> Self {
        let hub = Self::without_tracker().await;
        let applied = hub
            .world
            .put(&hub.alice, "/v1/admin/settings", settings(publish))
            .await;
        assert_eq!(applied.status, StatusCode::OK, "{}", applied.body);
        hub
    }

    /// The same, the project's tracker not turned on yet.
    async fn without_tracker() -> Self {
        let github = FakeGitHub::start().unwrap();
        github.board("acme", 1, &[("Status", COLUMNS)]);
        for (token, login) in [
            (ALICE_TOKEN, "alice-gh"),
            (BOB_TOKEN, "bob-gh"),
            (CAROL_TOKEN, "carol-gh"),
        ] {
            github.user(token, login, Some("repo, project"));
        }
        let world = World::on_github(&github).await;
        let alice = world.project("widgets", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        let carol = world.member(&alice, "carol", Role::Member).await;
        let hub = Self {
            alice_session: world.session(&alice, "studio").await,
            bob_session: world.session(&bob, "laptop").await,
            github,
            world,
            alice,
            bob,
            carol,
        };
        hub.store_token(&hub.alice, ALICE_TOKEN).await;
        hub.store_token(&hub.bob, BOB_TOKEN).await;
        hub
    }

    async fn store_token(&self, who: &Person, token: &str) {
        let stored = self.world.put_text(who, "/v1/tracker/token", token).await;
        assert_eq!(stored.status, StatusCode::OK, "{}", stored.body);
    }

    /// One pass of the worker, as the server runs it.
    async fn pass(&self) {
        let report = self.world.app.tracker_worker.execute().await.unwrap();
        assert!(report.failed.is_empty(), "{:?}", report.failed);
    }

    /// Creates an item as `who` with `fields` besides its title, and answers its id.
    async fn create(&self, who: &Person, title: &str, fields: Value) -> u64 {
        let mut body = fields;
        body["title"] = Value::from(title);
        let created = self.world.post(who, "/v1/items", body).await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
        created.body["item"]["id"].as_u64().unwrap()
    }

    /// Creates an item as alice and opens its issue at once; its first board row is written by
    /// a pass.
    async fn published(&self, title: &str) -> u64 {
        let item = self.create(&self.alice, title, json!({})).await;
        let published = self
            .world
            .post(&self.alice, &format!("/v1/items/{item}/publish"), json!({}))
            .await;
        assert_eq!(published.status, StatusCode::OK, "{}", published.body);
        self.pass().await;
        item
    }

    /// Creates an item as `who`, whose issue the worker is to open at its next pass.
    async fn asked_for(&self, who: &Person, title: &str) -> u64 {
        let item = self.create(who, title, json!({"severity": "S4"})).await;
        let edited = self
            .world
            .call(
                Method::PATCH,
                &format!("/v1/items/{item}"),
                Some(&who.token),
                Some(json!({"severity": "S1", "reason": "Every invoice is wrong."})),
            )
            .await;
        assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
        item
    }

    async fn claim(&self, who: &Person, session: u64, item: u64) -> crate::support::Answer {
        self.world
            .post(
                who,
                &format!("/v1/items/{item}/claim"),
                json!({"session_id": session}),
            )
            .await
    }

    async fn ok(&self, who: &Person, path: &str, body: Value) -> Value {
        let answer = self.world.post(who, path, body).await;
        assert!(answer.status.is_success(), "{path}: {}", answer.body);
        answer.body
    }

    async fn note(&self, who: &Person, item: u64, text: &str) {
        self.ok(
            who,
            &format!("/v1/items/{item}/notes"),
            json!({"text": text, "publish": true}),
        )
        .await;
    }

    /// The item's reference, as `GET /v1/items/{id}` shows it.
    async fn reference(&self, item: u64) -> Value {
        let shown = self
            .world
            .get(&self.alice, &format!("/v1/items/{item}"))
            .await;
        assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
        shown.body["item"]["ref"].clone()
    }

    /// The column of the issue's row on acme's board, and the logins that wrote it in order.
    fn row(&self, number: u64) -> (Option<String>, Vec<String>) {
        let row = self
            .github
            .board_rows()
            .into_iter()
            .find(|row| row.repo == "acme/widgets" && row.number == number);
        match row {
            Some(row) => (
                row.values
                    .iter()
                    .find(|(field, _)| field == "Status")
                    .map(|(_, value)| value.clone()),
                row.writes.iter().map(|write| write.login.clone()).collect(),
            ),
            None => (None, Vec::new()),
        }
    }

    async fn actions(&self, item: u64) -> Vec<Action> {
        let mut tx = yw_app::ports::Store::read(&*self.world.store)
            .await
            .unwrap();
        tx.tracker_actions_of(self.alice.actor.project, ItemId(item))
            .await
            .unwrap()
    }

    async fn of_kind(&self, item: u64, kind: ActionKind) -> Vec<Action> {
        self.actions(item)
            .await
            .into_iter()
            .filter(|action| action.payload.kind() == kind)
            .collect()
    }

    /// Maps the column of a claimed item to `column` in the stored settings, without the check
    /// of applying them: as when the board lost that option after the settings were applied.
    async fn map_claimed_to(&self, column: &str) {
        let mut changed = settings(&claimed_or_severity());
        changed["tracker"]["columns"]["claimed"] = json!(column);
        let document: SettingsDocument = serde_json::from_value(changed).unwrap();
        let mut tx = yw_app::ports::Store::begin(&*self.world.store)
            .await
            .unwrap();
        tx.put_settings(self.alice.actor.project, &document)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    async fn status(&self, who: &Person) -> Value {
        let answer = self.world.get(who, "/v1/tracker/status").await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.body["tracker"].clone()
    }

    /// The subjects of the threads `who` was sent about their token.
    async fn told(&self, who: &Person) -> usize {
        let answer = self.world.get(who, "/v1/threads").await;
        answer.body["threads"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|summary| {
                summary["thread"]["subject"]
                    .as_str()
                    .is_some_and(|subject| subject.contains("token"))
            })
            .count()
    }
}

#[tokio::test]
async fn a_claim_opens_the_items_issue_on_github_and_the_claim_names_its_number() {
    let hub = Hub::new(&claimed_or_severity()).await;
    let item = hub
        .create(&hub.bob, "Refund rounding", json!({"severity": "S4"}))
        .await;

    let claimed = hub.claim(&hub.bob, hub.bob_session, item).await;

    assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
    let issues = hub.github.issues("acme/widgets");
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].author, "bob-gh");
    assert_eq!(issues[0].assignees, ["bob-gh"], "assigned to who opened it");
    assert!(issues[0].body.contains(&issue_marker(ItemId(item))));
    assert_eq!(claimed.body["issue"]["number"], issues[0].number);
    assert_eq!(
        hub.reference(item).await,
        format!("gh:acme/widgets#{}", issues[0].number)
    );
}

#[tokio::test]
async fn a_severe_item_gets_its_issue_when_created_and_a_minor_one_not_even_after_a_pass() {
    let hub = Hub::new(&claimed_or_severity()).await;
    let severe = hub
        .create(&hub.bob, "Totals are wrong", json!({"severity": "S2"}))
        .await;
    assert_eq!(hub.github.issues("acme/widgets").len(), 1);
    assert_eq!(hub.reference(severe).await, "gh:acme/widgets#1");

    let minor = hub
        .create(&hub.bob, "A typo", json!({"severity": "S4"}))
        .await;
    hub.pass().await;
    assert_eq!(hub.github.issues("acme/widgets").len(), 1);
    assert_eq!(hub.reference(minor).await, Value::Null);
}

#[tokio::test]
async fn switching_to_always_publishes_the_waiting_items_through_the_worker_and_back_removes_nothing()
 {
    let hub = Hub::new(&claimed_or_severity()).await;
    let waiting = hub
        .create(&hub.bob, "A typo", json!({"severity": "S4"}))
        .await;
    let applied = hub
        .world
        .put(
            &hub.alice,
            "/v1/admin/settings",
            settings(&json!({"when": "always"})),
        )
        .await;
    assert_eq!(applied.status, StatusCode::OK, "{}", applied.body);
    assert!(
        hub.github.issues("acme/widgets").is_empty(),
        "nothing is opened while applying"
    );

    hub.pass().await;
    let issues = hub.github.issues("acme/widgets");
    assert_eq!(issues.len(), 1);
    assert!(issues[0].body.contains(&issue_marker(ItemId(waiting))));
    assert_eq!(
        issues[0].assignees,
        [issues[0].author.clone()],
        "assigned to who opened it"
    );
    assert_eq!(hub.reference(waiting).await, "gh:acme/widgets#1");
    let created = hub
        .create(&hub.bob, "Another", json!({"severity": "S4"}))
        .await;
    assert_eq!(
        hub.reference(created).await,
        "gh:acme/widgets#2",
        "opened at once"
    );

    let back = hub
        .world
        .put(
            &hub.alice,
            "/v1/admin/settings",
            settings(&claimed_or_severity()),
        )
        .await;
    assert_eq!(back.status, StatusCode::OK, "{}", back.body);
    hub.pass().await;
    let issues = hub.github.issues("acme/widgets");
    assert_eq!(issues.len(), 2);
    assert!(issues.iter().all(|issue| issue.state == "open"));
    assert_eq!(hub.reference(waiting).await, "gh:acme/widgets#1");
}

#[tokio::test]
async fn settings_naming_a_column_the_github_board_lacks_are_refused_with_its_options() {
    let hub = Hub::without_tracker().await;
    let mut wrong = settings(&claimed_or_severity());
    wrong["tracker"]["columns"]["claimed"] = json!("Shipping");

    let refused = hub.world.put(&hub.alice, "/v1/admin/settings", wrong).await;

    assert_error(
        &refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "unknown_board_option",
    );
    let message = refused.body["error"]["message"].as_str().unwrap();
    assert!(message.contains("Shipping"), "{message}");
    assert!(message.contains("In progress"), "{message}");
    let me = hub.world.get(&hub.alice, "/v1/me").await;
    assert_eq!(
        me.body["settings"]["tracker"],
        Value::Null,
        "nothing is saved"
    );
}

#[tokio::test]
async fn settings_tracking_a_repository_the_admins_own_token_cannot_read_are_refused_naming_it() {
    let hub = Hub::without_tracker().await;
    hub.github.private_repo("bob-gh/notes", &["bob-gh"]);
    let mut aimed = settings(&claimed_or_severity());
    aimed["repos"] = json!([
        {"id": "widgets", "remote": "https://github.com/acme/widgets.git"},
        {"id": "notes", "remote": "https://github.com/bob-gh/notes.git"},
    ]);
    aimed["tracker"]["repos"] = json!(["acme/widgets", "bob-gh/notes"]);
    aimed["tracker"]["reader"] = json!("bob");

    let refused = hub.world.put(&hub.alice, "/v1/admin/settings", aimed).await;

    assert_error(
        &refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "repo_unreadable",
    );
    assert_eq!(refused.body["error"]["details"]["repo"], "bob-gh/notes");
    let message = refused.body["error"]["message"].as_str().unwrap();
    assert!(message.contains("bob-gh/notes"), "{message}");
    let me = hub.world.get(&hub.alice, "/v1/me").await;
    assert_eq!(
        me.body["settings"]["tracker"],
        Value::Null,
        "nothing is saved"
    );
}

#[tokio::test]
async fn the_board_row_follows_the_items_stage_and_its_evidence_is_posted_before_the_issue_closes()
{
    let hub = Hub::new(&claimed_or_severity()).await;
    let item = hub.published("Refund rounding").await;
    assert_eq!(hub.row(1).0.as_deref(), Some("Todo"));

    assert_eq!(
        hub.claim(&hub.bob, hub.bob_session, item).await.status,
        StatusCode::OK
    );
    hub.pass().await;
    assert_eq!(hub.row(1).0.as_deref(), Some("In progress"));
    hub.ok(
        &hub.bob,
        &format!("/v1/items/{item}/review"),
        json!({"pr": "acme/widgets#9"}),
    )
    .await;
    hub.pass().await;
    assert_eq!(hub.row(1).0.as_deref(), Some("Code review"));
    hub.ok(
        &hub.bob,
        &format!("/v1/items/{item}/stage"),
        json!({"stage": "ready_for_qa", "reason": "deployed to staging"}),
    )
    .await;
    hub.pass().await;
    assert_eq!(hub.row(1).0.as_deref(), Some("Ready for QA"));

    hub.ok(
        &hub.bob,
        &format!("/v1/items/{item}/done"),
        json!({"evidence": "Verified on staging: totals match."}),
    )
    .await;
    hub.pass().await;
    hub.pass().await;

    let comments = hub.github.comments("acme/widgets", 1);
    assert_eq!(comments.len(), 1);
    assert!(comments[0].body.contains("Verified on staging"));
    let issue = &hub.github.issues("acme/widgets")[0];
    assert_eq!(issue.state, "closed");
    assert_eq!(issue.state_reason.as_deref(), Some("completed"));
    let closed_after: Vec<&str> = hub
        .github
        .requests()
        .iter()
        .filter_map(
            |request| match (request.method.as_str(), request.path.as_str()) {
                ("POST", "/repos/acme/widgets/issues/1/comments") => Some("comment"),
                ("PATCH", "/repos/acme/widgets/issues/1") => Some("close"),
                _ => None,
            },
        )
        .collect();
    assert_eq!(closed_after, ["comment", "close"]);
    let written: Vec<Option<String>> = hub
        .github
        .board_rows()
        .iter()
        .flat_map(|row| row.writes.iter().map(|write| write.value.clone()))
        .collect();
    assert!(!written.contains(&Some("Done".to_owned())), "{written:?}");
}

#[tokio::test]
async fn closing_on_evidence_a_merged_claims_issue_stays_open_until_its_evidence_is_posted_and_then_closes()
 {
    let hub = Hub::without_tracker().await;
    let mut closing_on_evidence = settings(&claimed_or_severity());
    closing_on_evidence["tracker"]["close"] = json!({"on": "evidence"});
    let applied = hub
        .world
        .put(&hub.alice, "/v1/admin/settings", closing_on_evidence)
        .await;
    assert_eq!(applied.status, StatusCode::OK, "{}", applied.body);
    let item = hub.published("Refund rounding").await;
    let claimed = hub.claim(&hub.bob, hub.bob_session, item).await;
    assert_eq!(claimed.status, StatusCode::OK);
    let pull = hub
        .github
        .open_pull_request("acme/widgets", "bob-gh", "Round refunds");
    hub.ok(
        &hub.bob,
        &format!("/v1/items/{item}/review"),
        json!({"pr": format!("acme/widgets#{pull}")}),
    )
    .await;
    hub.github.merge_pull_request(
        "acme/widgets",
        pull,
        "1111111111111111111111111111111111111111",
    );

    hub.world.fakes.clock.advance(Duration::minutes(1));
    let forged = hub.world.app.tracker_forge.execute().await.unwrap();
    assert!(forged.failed.is_empty(), "{:?}", forged.failed);
    hub.pass().await;
    hub.pass().await;

    let shown = hub
        .world
        .get(&hub.alice, &format!("/v1/items/{item}"))
        .await;
    assert_eq!(shown.body["item"]["status"], "done", "{}", shown.body);
    assert_eq!(hub.github.issues("acme/widgets")[0].state, "open");
    assert!(hub.of_kind(item, ActionKind::Close).await.is_empty());

    hub.ok(
        &hub.bob,
        &format!("/v1/items/{item}/review/run/settle"),
        json!({
            "claimed_at": claimed.body["claim"]["claimed_at"],
            "pr": format!("acme/widgets#{pull}"),
            "state": "merged", "base": "main",
            "evidence": "Checked commit 1111111111111111111111111111111111111111."
        }),
    )
    .await;
    hub.pass().await;
    assert_eq!(hub.github.issues("acme/widgets")[0].state, "open");
    assert!(hub.of_kind(item, ActionKind::Close).await.is_empty());

    for recorded in [true, false] {
        let accepted = hub
            .world
            .post(
                &hub.alice,
                &format!("/v1/items/{item}/evidence"),
                json!({"evidence": "Checked commit 1111111111111111111111111111111111111111."}),
            )
            .await;
        assert_eq!(accepted.status, StatusCode::OK, "{}", accepted.body);
        assert_eq!(accepted.body["recorded"], recorded, "{}", accepted.body);
    }
    let attested = hub
        .world
        .get(&hub.alice, &format!("/v1/items/{item}"))
        .await;
    let evidence = attested.body["context"]["evidence"].as_array().unwrap();
    assert_eq!(evidence.len(), 1);
    assert_eq!(evidence[0]["by"], "alice");
    hub.pass().await;
    hub.pass().await;

    let comments = hub.github.comments("acme/widgets", 1);
    assert_eq!(comments.len(), 1);
    assert!(
        comments[0]
            .body
            .contains("Checked commit 1111111111111111111111111111111111111111.")
    );
    let issue = &hub.github.issues("acme/widgets")[0];
    assert_eq!(issue.state, "closed");
    assert_eq!(issue.state_reason.as_deref(), Some("completed"));
    let in_order: Vec<&str> = hub
        .github
        .requests()
        .iter()
        .filter_map(
            |request| match (request.method.as_str(), request.path.as_str()) {
                ("POST", "/repos/acme/widgets/issues/1/comments") => Some("comment"),
                ("PATCH", "/repos/acme/widgets/issues/1") => Some("close"),
                _ => None,
            },
        )
        .collect();
    assert_eq!(in_order, ["comment", "close"]);
}

#[tokio::test]
async fn a_write_github_refuses_ends_blocked_and_one_failing_for_now_is_tried_five_times_then_failed()
 {
    let hub = Hub::new(&claimed_or_severity()).await;
    let pull = hub
        .github
        .open_pull_request("acme/widgets", "bob-gh", "Fix totals");
    let on_pull = hub
        .create(
            &hub.alice,
            "Totals",
            json!({"ref": format!("gh:acme/widgets#{pull}")}),
        )
        .await;
    assert_eq!(
        hub.claim(&hub.bob, hub.bob_session, on_pull).await.status,
        StatusCode::OK
    );
    let item = hub.published("Refund rounding").await;
    let issue = hub.github.issues("acme/widgets").last().unwrap().number;
    let unoffered = hub.published("Totals again").await;
    hub.map_claimed_to("Shipping").await;
    assert_eq!(
        hub.claim(&hub.bob, hub.bob_session, unoffered).await.status,
        StatusCode::OK
    );
    hub.note(&hub.bob, item, "Seen again in production.").await;
    for _ in 0..5 {
        hub.github
            .fail_next_post(&format!("/repos/acme/widgets/issues/{issue}/comments"), 502);
    }

    hub.pass().await;
    let blocked = hub.of_kind(on_pull, ActionKind::SetFields).await;
    assert_eq!(blocked[0].state, ActionState::Blocked);
    let refused_column = hub.of_kind(unoffered, ActionKind::SetFields).await;
    assert_eq!(refused_column.last().unwrap().state, ActionState::Blocked);
    let mut comment = hub.of_kind(item, ActionKind::Comment).await.remove(0);
    assert_eq!((comment.state, comment.attempts), (ActionState::Queued, 1));
    for wait in [30, 60, 120, 240] {
        hub.world.fakes.clock.advance(Duration::seconds(wait - 1));
        hub.pass().await;
        let early = hub.of_kind(item, ActionKind::Comment).await.remove(0);
        assert_eq!(
            early.attempts, comment.attempts,
            "not tried before its wait ends"
        );
        hub.world.fakes.clock.advance(Duration::seconds(1));
        hub.pass().await;
        comment = hub.of_kind(item, ActionKind::Comment).await.remove(0);
    }
    assert_eq!((comment.state, comment.attempts), (ActionState::Failed, 5));
    assert!(hub.github.comments("acme/widgets", issue).is_empty());

    let status = hub.status(&hub.bob).await;
    assert_eq!(status["actions"]["blocked"], 2);
    assert_eq!(status["actions"]["failed"], 1);
    let listed = status["needs_attention"].as_array().unwrap();
    let shown = |id: u64| {
        listed
            .iter()
            .find(|action| action["id"] == id)
            .unwrap_or_else(|| panic!("{status}"))
            .clone()
    };
    let blocked = shown(blocked[0].id.0);
    assert_eq!(blocked["state"], "blocked");
    assert_eq!(blocked["kind"], "set_fields");
    assert_eq!(blocked["item"]["id"], on_pull);
    assert!(
        blocked["reason"].as_str().unwrap().contains("no issue"),
        "{blocked}"
    );
    let unoffered_shown = shown(refused_column.last().unwrap().id.0);
    assert_eq!(unoffered_shown["state"], "blocked");
    assert_eq!(unoffered_shown["kind"], "set_fields");
    assert_eq!(unoffered_shown["item"]["id"], unoffered);
    let reason = unoffered_shown["reason"].as_str().unwrap();
    assert!(reason.contains("Shipping"), "{unoffered_shown}");
    assert!(reason.contains("In progress"), "{unoffered_shown}");
    let failed = shown(comment.id.0);
    assert_eq!(failed["state"], "failed");
    assert_eq!(failed["item"]["id"], item);
    assert_eq!(failed["attempts"], 5);
    assert!(
        failed["reason"].as_str().unwrap().contains("502"),
        "{failed}"
    );
}

#[tokio::test]
async fn a_comment_whose_first_post_landed_but_lost_its_answer_is_found_on_the_retry_and_shows_once()
 {
    let hub = Hub::new(&claimed_or_severity()).await;
    let item = hub.published("Refund rounding").await;
    hub.note(&hub.bob, item, "Seen again in production.").await;
    hub.github.lose_next_write_answer();

    hub.pass().await;
    let waiting = hub.of_kind(item, ActionKind::Comment).await.remove(0);
    assert_eq!(waiting.state, ActionState::Unknown);
    assert_eq!(waiting.attempts, 1);
    assert_eq!(
        hub.github.comments("acme/widgets", 1).len(),
        1,
        "GitHub kept it all the same"
    );
    hub.world.fakes.clock.advance(Duration::seconds(30));
    hub.pass().await;

    let comments = hub.github.comments("acme/widgets", 1);
    assert_eq!(comments.len(), 1, "{comments:?}");
    assert!(comments[0].body.contains("Seen again in production"));
    assert_eq!(comments[0].author, "bob-gh");
    let posts = hub
        .github
        .requests()
        .iter()
        .filter(|request| {
            request.method == "POST" && request.path == "/repos/acme/widgets/issues/1/comments"
        })
        .count();
    assert_eq!(posts, 1, "the retry posted nothing");
    let done = hub.of_kind(item, ActionKind::Comment).await.remove(0);
    assert_eq!(done.state, ActionState::Done);
}

#[tokio::test]
async fn a_comment_that_landed_as_its_attempts_ran_out_is_found_when_its_author_tries_it_again() {
    let hub = Hub::new(&claimed_or_severity()).await;
    let item = hub.published("Refund rounding").await;
    hub.note(&hub.bob, item, "Seen again in production.").await;
    for _ in 0..4 {
        hub.github
            .fail_next_post("/repos/acme/widgets/issues/1/comments", 502);
    }
    for wait in [30, 60, 120, 240] {
        hub.pass().await;
        hub.world.fakes.clock.advance(Duration::seconds(wait));
    }
    hub.github.lose_next_write_answer();
    hub.pass().await;
    let failed = hub.of_kind(item, ActionKind::Comment).await.remove(0);
    assert_eq!(failed.state, ActionState::Failed, "{failed:?}");
    assert_eq!(hub.github.comments("acme/widgets", 1).len(), 1);

    let retry = format!("/v1/admin/tracker/actions/{}/retry", failed.id);
    hub.ok(&hub.bob, &retry, json!({})).await;
    hub.pass().await;

    assert_eq!(hub.github.comments("acme/widgets", 1).len(), 1);
    let done = hub.of_kind(item, ActionKind::Comment).await.remove(0);
    assert_eq!(done.state, ActionState::Done);
}

#[tokio::test]
async fn the_comment_of_a_close_that_github_put_off_is_not_posted_again_with_the_close() {
    let hub = Hub::new(&claimed_or_severity()).await;
    let kept = hub
        .create(&hub.alice, "Rounding of totals", json!({}))
        .await;
    let item = hub.published("Refund rounding").await;
    let links = format!("/v1/items/{item}/links");
    let linked = hub
        .ok(&hub.alice, &links, json!({"to": kept, "kind": "same"}))
        .await;
    assert_eq!(linked["dropped"], item);
    hub.github
        .fail_next_patch("/repos/acme/widgets/issues/1", 429);
    hub.pass().await;
    assert_eq!(hub.github.comments("acme/widgets", 1).len(), 1);
    assert_eq!(hub.github.issues("acme/widgets")[0].state, "open");

    hub.world.fakes.clock.advance(Duration::minutes(10));
    hub.pass().await;

    assert_eq!(hub.github.issues("acme/widgets")[0].state, "closed");
    assert_eq!(hub.github.comments("acme/widgets", 1).len(), 1);
}

#[tokio::test]
async fn a_claim_whose_issue_was_opened_without_an_answer_gets_that_issue_from_the_worker_and_no_second()
 {
    let hub = Hub::new(&claimed_or_severity()).await;
    let item = hub
        .create(&hub.bob, "Refund rounding", json!({"severity": "S4"}))
        .await;
    hub.github
        .stall_next_write(std::time::Duration::from_secs(4));

    let claimed = hub.claim(&hub.bob, hub.bob_session, item).await;
    assert_error(
        &claimed,
        StatusCode::SERVICE_UNAVAILABLE,
        "tracker_unavailable",
    );
    assert_eq!(
        hub.github.issues("acme/widgets").len(),
        1,
        "GitHub opened it all the same"
    );
    assert_eq!(hub.reference(item).await, Value::Null);

    hub.pass().await;

    assert_eq!(hub.reference(item).await, "gh:acme/widgets#1");
    assert_eq!(hub.github.issues("acme/widgets").len(), 1);
    let opening = hub.of_kind(item, ActionKind::CreateIssue).await.remove(0);
    assert_eq!(opening.state, ActionState::Done);
}

#[tokio::test]
async fn an_importers_batch_is_refused_while_the_tracker_owns_the_projects_items() {
    let hub = Hub::new(&claimed_or_severity()).await;
    let importer = hub.world.member(&hub.alice, "board", Role::Importer).await;
    let before = hub.world.get(&hub.alice, "/v1/items").await.body;

    let refused = hub
        .world
        .put(
            &importer,
            "/v1/items",
            json!({"source": "board", "items": [{"ref": "gh:acme/widgets#5", "title": "Imported"}]}),
        )
        .await;

    assert_error(&refused, StatusCode::CONFLICT, "tracker_owns_items");
    assert_eq!(hub.world.get(&hub.alice, "/v1/items").await.body, before);
}

#[tokio::test]
async fn each_members_writes_reach_github_under_their_own_token_and_a_tokenless_member_waits() {
    let hub = Hub::new(&claimed_or_severity()).await;
    let first = hub.published("Refund rounding").await;
    let second = hub.published("Totals").await;
    assert_eq!(
        hub.claim(&hub.alice, hub.alice_session, first).await.status,
        StatusCode::OK
    );
    assert_eq!(
        hub.claim(&hub.bob, hub.bob_session, second).await.status,
        StatusCode::OK
    );
    hub.ok(
        &hub.bob,
        &format!("/v1/items/{second}/done"),
        json!({"evidence": "Verified on staging."}),
    )
    .await;
    hub.note(&hub.carol, first, "Reproduced it.").await;

    hub.pass().await;
    hub.pass().await;

    assert_eq!(
        hub.row(1),
        (
            Some("In progress".to_owned()),
            vec!["alice-gh".to_owned(), "alice-gh".to_owned()]
        )
    );
    let comments = hub.github.comments("acme/widgets", 2);
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].author, "bob-gh");
    assert_eq!(
        hub.github.issues("acme/widgets")[1].closed_by.as_deref(),
        Some("bob-gh")
    );
    let carols: Vec<Action> = hub
        .actions(first)
        .await
        .into_iter()
        .filter(|action| action.author == Some(hub.carol.actor.member))
        .collect();
    assert_eq!(carols.len(), 1);
    assert_eq!(
        (carols[0].state, carols[0].attempts),
        (ActionState::WaitingForToken, 0)
    );
    assert!(hub.github.comments("acme/widgets", 1).is_empty());

    hub.store_token(&hub.carol, CAROL_TOKEN).await;
    hub.pass().await;
    let comments = hub.github.comments("acme/widgets", 1);
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].author, "carol-gh");
}

#[tokio::test]
async fn a_token_github_starts_refusing_holds_its_writes_spending_no_attempt_and_tells_its_member_once()
 {
    let hub = Hub::new(&claimed_or_severity()).await;
    let item = hub.published("Refund rounding").await;
    hub.github.forget_user(BOB_TOKEN);
    hub.note(&hub.bob, item, "First.").await;
    hub.note(&hub.bob, item, "Second.").await;

    hub.pass().await;
    hub.pass().await;

    for comment in hub.of_kind(item, ActionKind::Comment).await {
        assert_eq!(comment.state, ActionState::WaitingForToken);
        assert_eq!(comment.attempts, 0);
    }
    assert_eq!(hub.told(&hub.bob).await, 1);
    assert!(hub.github.comments("acme/widgets", 1).is_empty());
}

#[tokio::test]
async fn a_tokenless_members_waiting_comment_holds_back_neither_anothers_evidence_and_close_nor_the_row()
 {
    let hub = Hub::new(&claimed_or_severity()).await;
    let item = hub.published("Refund rounding").await;
    hub.note(&hub.carol, item, "Reproduced it.").await;
    assert_eq!(
        hub.claim(&hub.bob, hub.bob_session, item).await.status,
        StatusCode::OK
    );
    hub.pass().await;
    assert_eq!(
        hub.row(1),
        (
            Some("In progress".to_owned()),
            vec!["alice-gh".to_owned(), "bob-gh".to_owned()]
        )
    );
    hub.ok(
        &hub.bob,
        &format!("/v1/items/{item}/done"),
        json!({"evidence": "Verified on staging."}),
    )
    .await;

    hub.pass().await;
    hub.pass().await;

    let comments = hub.github.comments("acme/widgets", 1);
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].author, "bob-gh");
    assert_eq!(hub.github.issues("acme/widgets")[0].state, "closed");
    let carols = hub.of_kind(item, ActionKind::Comment).await;
    let carols: Vec<&Action> = carols
        .iter()
        .filter(|action| action.author == Some(hub.carol.actor.member))
        .collect();
    assert_eq!(carols[0].state, ActionState::WaitingForToken);
}

#[tokio::test]
async fn the_sweeps_release_of_a_stale_claim_moves_the_row_under_the_readers_token() {
    let hub = Hub::new(&claimed_or_severity()).await;
    let item = hub.published("Refund rounding").await;
    assert_eq!(
        hub.claim(&hub.bob, hub.bob_session, item).await.status,
        StatusCode::OK
    );
    hub.pass().await;
    assert_eq!(
        hub.row(1),
        (
            Some("In progress".to_owned()),
            vec!["alice-gh".to_owned(), "bob-gh".to_owned()]
        )
    );

    hub.world.fakes.clock.advance(Duration::hours(25));
    hub.world.app.tick_claims.execute().await.unwrap();
    hub.pass().await;

    let (column, writers) = hub.row(1);
    assert_eq!(column.as_deref(), Some("Todo"));
    assert_eq!(writers.last().map(String::as_str), Some("alice-gh"));
}

#[tokio::test]
async fn an_admin_retries_a_removed_members_blocked_comment_under_their_own_token_or_cancels_it() {
    let hub = Hub::new(&claimed_or_severity()).await;
    let item = hub.published("Refund rounding").await;
    hub.note(&hub.bob, item, "Seen again in production.").await;
    hub.note(&hub.bob, item, "And on staging.").await;
    let removed = hub.world.delete(&hub.alice, "/v1/admin/members/bob").await;
    assert!(removed.status.is_success(), "{}", removed.body);
    let comments = hub.of_kind(item, ActionKind::Comment).await;
    assert!(
        comments
            .iter()
            .all(|comment| comment.state == ActionState::Blocked)
    );
    let listed = hub.status(&hub.alice).await;
    assert_eq!(listed["needs_attention"][0]["reason"], "member_removed");
    let retry = format!("/v1/admin/tracker/actions/{}/retry", comments[0].id);
    let cancel = format!("/v1/admin/tracker/actions/{}/cancel", comments[1].id);

    let refused = hub.world.post(&hub.carol, &retry, json!({})).await;
    assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
    let retried = hub.ok(&hub.alice, &retry, json!({})).await;
    assert_eq!(retried["action"]["state"], "queued");
    let cancelled = hub.ok(&hub.alice, &cancel, json!({})).await;
    assert_eq!(cancelled["action"]["state"], "cancelled");
    hub.pass().await;

    let posted = hub.github.comments("acme/widgets", 1);
    assert_eq!(posted.len(), 1);
    assert_eq!(posted[0].author, "alice-gh");
    assert!(posted[0].body.contains("Seen again in production"));
    assert_eq!(hub.status(&hub.alice).await["needs_attention"], json!([]));
    let again = hub.world.post(&hub.alice, &retry, json!({})).await;
    assert_error(&again, StatusCode::CONFLICT, "tracker_action_state");
}

#[tokio::test]
async fn an_admin_who_retries_a_departed_members_writes_finds_what_these_already_made_on_github() {
    let hub = Hub::new(&claimed_or_severity()).await;
    let noted = hub.published("Refund rounding").await;
    hub.note(&hub.bob, noted, "Seen again in production.").await;
    hub.github.lose_next_write_answer();
    hub.pass().await;
    let opened = hub.asked_for(&hub.bob, "Totals are wrong").await;
    hub.github.lose_next_write_answer();
    hub.pass().await;
    let comment = hub.of_kind(noted, ActionKind::Comment).await.remove(0);
    let opening = hub.of_kind(opened, ActionKind::CreateIssue).await.remove(0);
    for lost in [&comment, &opening] {
        assert_eq!(lost.state, ActionState::Unknown, "{lost:?}");
    }
    let removed = hub.world.delete(&hub.alice, "/v1/admin/members/bob").await;
    assert!(removed.status.is_success(), "{}", removed.body);

    for blocked in [&comment, &opening] {
        let retry = format!("/v1/admin/tracker/actions/{}/retry", blocked.id);
        let retried = hub.ok(&hub.alice, &retry, json!({})).await;
        assert_eq!(
            retried["action"]["reason"],
            Value::Null,
            "nothing stopped it yet"
        );
    }
    hub.pass().await;

    assert_eq!(hub.github.comments("acme/widgets", 1).len(), 1);
    assert_eq!(hub.github.issues("acme/widgets").len(), 2);
    assert_eq!(hub.reference(opened).await, "gh:acme/widgets#2");
}

#[tokio::test]
async fn an_opening_that_an_admin_took_over_is_theirs_and_is_found_when_its_answer_is_lost_again() {
    let hub = Hub::new(&claimed_or_severity()).await;
    let item = hub
        .create(&hub.bob, "Refund rounding", json!({"severity": "S4"}))
        .await;
    hub.github.fail_next_post("/repos/acme/widgets/issues", 502);
    let claimed = hub.claim(&hub.bob, hub.bob_session, item).await;
    assert!(!claimed.status.is_success(), "{}", claimed.body);
    assert!(hub.github.issues("acme/widgets").is_empty());
    let removed = hub.world.delete(&hub.alice, "/v1/admin/members/bob").await;
    assert!(removed.status.is_success(), "{}", removed.body);
    let opening = hub.of_kind(item, ActionKind::CreateIssue).await.remove(0);
    assert_eq!(opening.state, ActionState::Blocked, "{opening:?}");
    let retry = format!("/v1/admin/tracker/actions/{}/retry", opening.id);
    hub.ok(&hub.alice, &retry, json!({})).await;
    hub.github.lose_next_write_answer();
    hub.pass().await;

    hub.world.fakes.clock.advance(Duration::seconds(30));
    hub.pass().await;

    let issues = hub.github.issues("acme/widgets");
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].assignees, ["alice-gh"]);
    assert_eq!(hub.reference(item).await, "gh:acme/widgets#1");
}

#[tokio::test]
async fn an_opening_is_found_on_github_when_the_admin_who_took_it_over_has_left_as_well() {
    let hub = Hub::new(&claimed_or_severity()).await;
    let item = hub.asked_for(&hub.bob, "Refund rounding").await;
    hub.github.fail_next_post("/repos/acme/widgets/issues", 502);
    hub.pass().await;
    hub.store_token(&hub.carol, CAROL_TOKEN).await;
    let role = json!({"role": "admin", "was": "member"});
    let promoted = hub.world.call(
        Method::PATCH,
        "/v1/admin/members/carol",
        Some(&hub.alice.token),
        Some(role),
    );
    assert!(promoted.await.status.is_success());
    for (leaves, by) in [("bob", &hub.alice), ("alice", &hub.carol)] {
        let removed = hub
            .world
            .delete(by, &format!("/v1/admin/members/{leaves}"))
            .await;
        assert!(removed.status.is_success(), "{}", removed.body);
        let opening = hub.of_kind(item, ActionKind::CreateIssue).await.remove(0);
        assert_eq!(opening.state, ActionState::Blocked, "{opening:?}");
        let retry = format!("/v1/admin/tracker/actions/{}/retry", opening.id);
        hub.ok(by, &retry, json!({})).await;
        // The first of the two opens the issue and never hears of it.
        hub.github.lose_next_write_answer();
        hub.pass().await;
    }

    let issues = hub.github.issues("acme/widgets");
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].assignees, ["alice-gh"]);
    let shown = hub
        .world
        .get(&hub.carol, &format!("/v1/items/{item}"))
        .await;
    assert_eq!(shown.body["item"]["ref"], "gh:acme/widgets#1");
}

#[tokio::test]
async fn an_opening_tried_again_is_found_on_github_while_its_authors_token_is_refused() {
    let hub = Hub::new(&claimed_or_severity()).await;
    let noted = hub.published("Refund rounding").await;
    let item = hub.asked_for(&hub.bob, "Totals are wrong").await;
    hub.github.lose_next_write_answer();
    hub.pass().await;
    for wait in [30, 60, 120, 240] {
        hub.github.fail_next_get("/repos/acme/widgets/issues", 502);
        hub.world.fakes.clock.advance(Duration::seconds(wait));
        hub.pass().await;
    }
    let opening = hub.of_kind(item, ActionKind::CreateIssue).await.remove(0);
    assert_eq!(opening.state, ActionState::Failed, "{opening:?}");
    hub.github.forget_user(BOB_TOKEN);
    hub.note(&hub.bob, noted, "Seen again in production.").await;
    hub.pass().await;
    let comment = hub.of_kind(noted, ActionKind::Comment).await.remove(0);
    assert_eq!(comment.state, ActionState::WaitingForToken);

    let retry = format!("/v1/admin/tracker/actions/{}/retry", opening.id);
    hub.ok(&hub.bob, &retry, json!({})).await;
    // The first look is refused, and the next one is made all the same.
    hub.github.fail_next_get("/repos/acme/widgets/issues", 502);
    hub.pass().await;
    hub.world.fakes.clock.advance(Duration::seconds(30));
    hub.pass().await;

    assert_eq!(hub.reference(item).await, "gh:acme/widgets#2");
}

#[tokio::test]
async fn a_member_retries_their_own_writes_github_refused_once_their_token_reaches_the_repository_or_cancels_them()
 {
    let hub = Hub::new(&claimed_or_severity()).await;
    let item = hub.published("Refund rounding").await;
    hub.github.private_repo("acme/widgets", &["alice-gh"]);
    hub.note(&hub.bob, item, "Seen again in production.").await;
    hub.note(&hub.bob, item, "And on staging.").await;
    hub.pass().await;
    let comments = hub.of_kind(item, ActionKind::Comment).await;
    assert_eq!(comments.len(), 2);
    for comment in &comments {
        assert_eq!(comment.state, ActionState::Blocked, "{comment:?}");
    }
    let retry = format!("/v1/admin/tracker/actions/{}/retry", comments[0].id);
    let cancel = format!("/v1/admin/tracker/actions/{}/cancel", comments[1].id);
    for path in [&retry, &cancel] {
        let refused = hub.world.post(&hub.carol, path, json!({})).await;
        assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
    }

    hub.github
        .private_repo("acme/widgets", &["alice-gh", "bob-gh"]);
    let retried = hub.ok(&hub.bob, &retry, json!({})).await;
    assert_eq!(retried["action"]["state"], "queued");
    let cancelled = hub.ok(&hub.bob, &cancel, json!({})).await;
    assert_eq!(cancelled["action"]["state"], "cancelled");
    hub.pass().await;

    let posted = hub.github.comments("acme/widgets", 1);
    assert_eq!(posted.len(), 1);
    assert_eq!(posted[0].author, "bob-gh");
    assert!(posted[0].body.contains("Seen again in production"));
    assert_eq!(hub.status(&hub.bob).await["needs_attention"], json!([]));
}
