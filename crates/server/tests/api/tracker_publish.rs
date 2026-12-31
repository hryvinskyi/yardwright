//! Publishing items in the tracker, through the real router over a real SQLite file and a
//! stand-in for GitHub: a member's claim, creation and explicit publish open the item's issue at
//! once under the member's own token, in three steps (an intent, the call outside any
//! transaction, the outcome), and every way the call can go wrong leaves only the intent behind;
//! applying tracker settings checks the board first and saves nothing it refuses; and turning
//! publishing on for every item files the issues of the waiting ones.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::extract::ConnectInfo;
use axum::http::{Method, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use time::Duration;
use tower::ServiceExt;

use yw_app::fakes::{Scripted, ScriptedVerifier, TrackerCall};
use yw_app::ports::{BoardField, BoardShape, RefusedReason, Store, TrackerError, TrackerTokens};
use yw_app::tracker_token::TrackerToken;
use yw_domain::ids::ItemId;
use yw_domain::member::Role;
use yw_domain::tracker::{Action, ActionPayload, ActionState, TokenAllowance, issue_marker};

use crate::support::{Answer, PEER, Person, START, World, assert_error, request, tracker};

const ALICE_TOKEN: &str = "ghp_madeUpAliceToken0000000000000000006";
const BOB_TOKEN: &str = "ghp_madeUpBobToken000000000000000000002";
const FULL: &[&str] = &["repo", "project"];

/// The settings of a project of one repository, `acme/widgets`, listing the modules `billing`
/// and `search`, whose tracker publishes as `publish` says and writes `extra` besides.
fn settings(publish: &Value, extra: &Value) -> Value {
    let mut tracker = json!({
        "kind": "github",
        "board": {"owner": "acme", "number": 1, "owner_type": "organization"},
        "repos": ["acme/widgets"],
        "default_repo": "acme/widgets",
        "reader": "alice",
        "publish": publish,
    });
    for (key, value) in extra.as_object().unwrap() {
        tracker[key] = value.clone();
    }
    json!({
        "repos": [{"id": "widgets", "remote": "https://github.com/acme/widgets.git"}],
        "lists": {"modules": ["billing", "search"]},
        "tracker": tracker,
    })
}

/// Publishing claimed items and items of `S3` or worse.
fn claimed_or_severity() -> Value {
    json!({"when": "claimed_or_severity", "min_severity": "S3"})
}

/// A project whose server keeps tracker tokens, its admin alice (the tracker's reader) and its
/// member bob, each with a token GitHub takes, and bob's session; its tracker publishes as
/// `publish` says.
struct Board {
    world: World,
    verifier: Arc<ScriptedVerifier>,
    alice: Person,
    bob: Person,
    session: u64,
}

impl Board {
    async fn new(publish: &Value) -> Self {
        let board = Self::without_settings(World::with_tracker).await;
        board
            .world
            .settings(&board.alice, settings(publish, &json!({})))
            .await;
        board
    }

    /// The project and its tokens, its settings not applied yet, on the world `world` makes.
    async fn without_settings<F, W>(world: F) -> Self
    where
        F: FnOnce(TrackerTokens) -> W,
        W: Future<Output = World>,
    {
        let verifier = Arc::new(ScriptedVerifier::default());
        verifier.accepts(ALICE_TOKEN, "alice-gh", Some(FULL));
        verifier.accepts(BOB_TOKEN, "bob-gh", Some(FULL));
        let world = world(tracker(1, &verifier)).await;
        world.fakes.tracker.signs_in(ALICE_TOKEN, "alice-gh");
        world.fakes.tracker.signs_in(BOB_TOKEN, "bob-gh");
        let alice = world.project("widgets", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        for (who, token) in [(&alice, ALICE_TOKEN), (&bob, BOB_TOKEN)] {
            world
                .app
                .set_tracker_token
                .execute(&who.actor, TrackerToken::parse(token).unwrap())
                .await
                .unwrap();
        }
        let session = world.session(&bob, "laptop").await;
        Self {
            world,
            verifier,
            alice,
            bob,
            session,
        }
    }

    /// Creates an item as `who` with the fields of `body` besides its title.
    async fn create(&self, who: &Person, title: &str, body: Value) -> Answer {
        let mut body = body;
        body["title"] = Value::from(title);
        self.world.post(who, "/v1/items", body).await
    }

    /// Creates an item of severity `severity` as bob and answers its id.
    async fn item(&self, title: &str, severity: &str) -> u64 {
        let created = self
            .create(&self.bob, title, json!({"severity": severity}))
            .await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
        created.body["item"]["id"].as_u64().unwrap()
    }

    /// Claims `item` as bob in his session.
    async fn claim(&self, item: u64) -> Answer {
        self.world
            .post(
                &self.bob,
                &format!("/v1/items/{item}/claim"),
                json!({"session_id": self.session}),
            )
            .await
    }

    /// The item as `GET /v1/items/{id}` shows it.
    async fn shown(&self, item: u64) -> Value {
        let answer = self
            .world
            .get(&self.bob, &format!("/v1/items/{item}"))
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.body
    }

    /// Every tracker action of `item`, in the order filed.
    async fn actions(&self, item: u64) -> Vec<Action> {
        let mut tx = self.world.store.read().await.unwrap();
        tx.tracker_actions_of(self.alice.actor.project, ItemId(item))
            .await
            .unwrap()
    }

    /// The calls that asked the stand-in for GitHub to open an issue.
    fn creations(&self) -> Vec<TrackerCall> {
        self.world
            .fakes
            .tracker
            .calls()
            .into_iter()
            .filter(|call| matches!(call, TrackerCall::CreateIssue { .. }))
            .collect()
    }

    /// The project's settings as `GET /v1/me` shows them.
    async fn settings_shown(&self) -> Value {
        let me = self.world.get(&self.alice, "/v1/me").await;
        assert_eq!(me.status, StatusCode::OK, "{}", me.body);
        me.body["settings"].clone()
    }

    /// Edits `item` as bob through `PATCH /v1/items/{id}` with `body`.
    async fn edit(&self, item: u64, body: Value) -> Answer {
        self.world
            .call(
                Method::PATCH,
                &format!("/v1/items/{item}"),
                Some(&self.bob.token),
                Some(body),
            )
            .await
    }

    /// Applies `document` as alice through `PUT /v1/admin/settings`.
    async fn apply(&self, document: Value) -> Answer {
        self.world
            .put(&self.alice, "/v1/admin/settings", document)
            .await
    }
}

/// The issue an answer names: `{ref, number}`.
fn issue(number: u64) -> Value {
    json!({"ref": format!("gh:acme/widgets#{number}"), "number": number})
}

#[tokio::test]
async fn an_unpublished_item_a_member_claims_gets_its_issue_under_their_token_and_the_claim_names_it()
 {
    let board = Board::new(&claimed_or_severity()).await;
    let item = board.item("Refund rounding", "S4").await;
    assert!(
        board.creations().is_empty(),
        "an S4 item waits for its claim"
    );

    let claimed = board.claim(item).await;
    assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
    assert_eq!(claimed.body["issue"], issue(1));
    assert_eq!(claimed.body["item"]["ref"], "gh:acme/widgets#1");
    let shown = board.shown(item).await;
    assert_eq!(shown["item"]["ref"], "gh:acme/widgets#1");
    assert_eq!(shown["item"]["status"], "claimed");

    let calls = board.creations();
    assert_eq!(calls.len(), 1);
    let TrackerCall::CreateIssue {
        token,
        issue: opened,
        deadline,
    } = &calls[0]
    else {
        unreachable!()
    };
    assert_eq!(token, BOB_TOKEN, "the claimant's own token opens it");
    assert_eq!(*deadline, Duration::seconds(3));
    assert_eq!(opened.repo.as_str(), "acme/widgets");
    assert_eq!(opened.title.as_str(), "Refund rounding");
    assert!(
        opened.body.ends_with(&issue_marker(ItemId(item))),
        "{}",
        opened.body
    );

    let actions = board.actions(item).await;
    let intent = &actions[0];
    assert!(matches!(intent.payload, ActionPayload::CreateIssue(_)));
    assert_eq!(intent.state, ActionState::Done);
    assert_eq!(intent.author, Some(board.bob.actor.member));
    assert_eq!(
        intent
            .logins
            .iter()
            .map(|login| login.as_str())
            .collect::<Vec<_>>(),
        ["bob-gh"],
        "the intent names the login the call ran under"
    );
    assert_eq!(intent.result.as_deref(), Some("gh:acme/widgets#1"));
    assert!(
        actions[1..]
            .iter()
            .any(|action| action.payload == ActionPayload::SetFields
                && action.state == ActionState::Queued),
        "the board row is written next: {actions:?}"
    );
}

#[tokio::test]
async fn a_severe_item_or_one_its_creator_publishes_gets_its_issue_as_it_is_created_and_a_minor_one_waits()
 {
    let board = Board::new(&claimed_or_severity()).await;
    let severe = board
        .create(&board.bob, "Invoices total zero", json!({"severity": "S2"}))
        .await;
    assert_eq!(severe.status, StatusCode::CREATED, "{}", severe.body);
    assert_eq!(severe.body["issue"], issue(1));
    assert_eq!(severe.body["item"]["ref"], "gh:acme/widgets#1");

    let minor = board
        .create(&board.bob, "Typo in the footer", json!({"severity": "S4"}))
        .await;
    assert_eq!(minor.status, StatusCode::CREATED, "{}", minor.body);
    assert_eq!(minor.body["issue"], Value::Null);
    assert_eq!(minor.body["item"]["ref"], Value::Null);
    assert_eq!(board.creations().len(), 1);

    let asked = board
        .create(
            &board.bob,
            "Footer links",
            json!({"severity": "S4", "publish": true, "key": "a-1"}),
        )
        .await;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
    assert_eq!(asked.body["issue"], issue(2));
}

#[tokio::test]
async fn publishing_every_item_opens_each_new_ones_issue_and_switching_to_it_files_the_waiting_ones()
 {
    let board = Board::new(&claimed_or_severity()).await;
    let waiting = board.item("Typo in the footer", "S4").await;
    let published = board.item("Invoices total zero", "S2").await;
    let dropped = board.item("Old banner", "S4").await;
    let drop = board
        .world
        .post(
            &board.bob,
            &format!("/v1/items/{dropped}/drop"),
            json!({"reason": "the banner is gone"}),
        )
        .await;
    assert_eq!(drop.status, StatusCode::OK, "{}", drop.body);
    let published_actions = board.actions(published).await.len();

    let switched = board
        .apply(settings(&json!({"when": "always"}), &json!({})))
        .await;
    assert_eq!(switched.status, StatusCode::OK, "{}", switched.body);
    let filed = board.actions(waiting).await;
    assert_eq!(filed.len(), 1, "{filed:?}");
    assert_eq!(filed[0].state, ActionState::Queued, "through the outbox");
    assert!(matches!(
        &filed[0].payload,
        ActionPayload::CreateIssue(create) if create.title.as_str() == "Typo in the footer"
    ));
    assert!(
        board.actions(dropped).await.is_empty(),
        "a closed item is not published"
    );
    assert_eq!(
        board.actions(published).await.len(),
        published_actions,
        "a published item gets no second issue"
    );
    assert_eq!(
        board.creations().len(),
        1,
        "the waiting items are not opened in the request"
    );

    let new = board
        .create(&board.bob, "Search is slow", json!({"severity": "S4"}))
        .await;
    assert_eq!(new.status, StatusCode::CREATED, "{}", new.body);
    assert_eq!(new.body["issue"], issue(2));

    let back = board
        .apply(settings(&claimed_or_severity(), &json!({})))
        .await;
    assert_eq!(back.status, StatusCode::OK, "{}", back.body);
    assert_eq!(
        board.actions(waiting).await,
        filed,
        "switching back takes nothing back"
    );
    assert_eq!(
        board.shown(published).await["item"]["ref"],
        "gh:acme/widgets#1"
    );
    for item in [waiting, published] {
        assert!(
            board
                .actions(item)
                .await
                .iter()
                .all(|action| !matches!(action.payload, ActionPayload::Close(_))),
            "nothing is closed in the tracker"
        );
    }
}

#[tokio::test]
async fn a_claim_refused_as_things_stand_opens_no_issue() {
    let board = Board::new(&claimed_or_severity()).await;
    let item = board.item("Refund rounding", "S4").await;
    let refused = board
        .world
        .post(
            &board.bob,
            &format!("/v1/items/{item}/claim"),
            json!({"session_id": board.session, "areas": ["nowhere"]}),
        )
        .await;
    assert_error(&refused, StatusCode::UNPROCESSABLE_ENTITY, "unknown_area");
    assert_eq!(refused.body["error"]["details"]["issue"], Value::Null);
    assert!(board.creations().is_empty(), "no issue is opened");
    assert!(board.actions(item).await.is_empty(), "no intent is filed");
    assert_eq!(board.shown(item).await["item"]["ref"], Value::Null);
}

#[tokio::test]
async fn a_claim_whose_issue_github_refuses_is_refused_and_leaves_only_the_intent_blocked() {
    let board = Board::new(&claimed_or_severity()).await;
    let item = board.item("Refund rounding", "S4").await;
    board
        .world
        .fakes
        .tracker
        .answer_next(Scripted::Fail(TrackerError::Refused {
            reason: "issues are disabled".to_owned(),
        }));
    let claimed = board.claim(item).await;
    assert_error(
        &claimed,
        StatusCode::SERVICE_UNAVAILABLE,
        "tracker_unavailable",
    );
    let shown = board.shown(item).await;
    assert_eq!(shown["item"]["status"], "open");
    assert_eq!(shown["item"]["ref"], Value::Null);
    assert_eq!(shown["claim"], Value::Null);
    let actions = board.actions(item).await;
    assert_eq!(actions.len(), 1, "{actions:?}");
    assert_eq!(actions[0].state, ActionState::Blocked);
}

#[tokio::test]
async fn a_claim_whose_answer_timed_out_after_github_opened_the_issue_is_refused_and_leaves_it_unknown()
 {
    let board = Board::new(&claimed_or_severity()).await;
    let item = board.item("Refund rounding", "S4").await;
    board
        .world
        .fakes
        .tracker
        .answer_next(Scripted::TimeOutAfterCreating);
    let claimed = board.claim(item).await;
    assert_error(
        &claimed,
        StatusCode::SERVICE_UNAVAILABLE,
        "tracker_unavailable",
    );
    assert_eq!(
        board.world.fakes.tracker.issues().len(),
        1,
        "GitHub has the issue"
    );
    let shown = board.shown(item).await;
    assert_eq!(shown["item"]["ref"], Value::Null, "no reference is stored");
    assert_eq!(shown["item"]["status"], "open");
    let actions = board.actions(item).await;
    assert_eq!(actions.len(), 1, "{actions:?}");
    assert_eq!(actions[0].state, ActionState::Unknown);
}

#[tokio::test]
async fn a_claim_refused_after_its_issue_was_opened_keeps_the_reference() {
    let board = Board::new(&claimed_or_severity()).await;
    let item = board.item("Refund rounding", "S4").await;
    let gate = board.world.fakes.tracker.hold_next_create();
    let mut claim = request(
        Method::POST,
        &format!("/v1/items/{item}/claim"),
        Some(&board.bob.token),
        Some(json!({"session_id": board.session}).to_string()),
    );
    claim
        .extensions_mut()
        .insert(ConnectInfo(PEER.parse::<SocketAddr>().unwrap()));
    let router = board.world.router.clone();
    let bobs = tokio::spawn(async move {
        let response = router.oneshot(claim).await.unwrap();
        let status = response.status();
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice::<Value>(&bytes).unwrap())
    });
    gate.arrived().await;

    let alices_session = board.world.session(&board.alice, "desktop").await;
    let alices = board
        .world
        .post(
            &board.alice,
            &format!("/v1/items/{item}/claim"),
            json!({"session_id": alices_session}),
        )
        .await;
    assert_eq!(alices.status, StatusCode::OK, "{}", alices.body);
    assert_eq!(
        alices.body["issue"], "pending",
        "the issue another request is opening is not opened twice"
    );
    gate.release();

    let (status, body) = bobs.await.unwrap();
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "held", "{body}");
    assert_eq!(body["error"]["details"]["holder"], "alice", "{body}");
    assert_eq!(body["error"]["details"]["issue"], issue(1), "{body}");
    let shown = board.shown(item).await;
    assert_eq!(shown["item"]["ref"], "gh:acme/widgets#1");
    assert_eq!(shown["claim"]["holder"], "alice", "{shown}");
    assert_eq!(board.creations().len(), 1);
}

#[tokio::test]
async fn a_member_without_a_usable_token_or_with_a_paused_one_changes_nothing_by_claiming() {
    let board = Board::new(&claimed_or_severity()).await;
    let item = board.item("Refund rounding", "S4").await;
    let carol = board
        .world
        .member(&board.alice, "carol", Role::Member)
        .await;
    let carols_session = board.world.session(&carol, "laptop").await;
    let tokenless = board
        .world
        .post(
            &carol,
            &format!("/v1/items/{item}/claim"),
            json!({"session_id": carols_session}),
        )
        .await;
    assert_error(&tokenless, StatusCode::CONFLICT, "tracker_token_missing");
    let message = tokenless.body["error"]["message"].as_str().unwrap();
    assert!(message.contains("yw tracker token set"), "{message}");

    let until = START + Duration::minutes(10);
    let mut tx = board.world.store.begin().await.unwrap();
    tx.put_tracker_allowance(
        board.alice.actor.project,
        &TokenAllowance {
            paused_until: Some(until),
            ..TokenAllowance::fresh(board.bob.actor.member)
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let paused = board.claim(item).await;
    assert_error(
        &paused,
        StatusCode::SERVICE_UNAVAILABLE,
        "tracker_unavailable",
    );
    assert_eq!(
        paused.body["error"]["details"]["until"], "2026-03-02T09:10:00Z",
        "{}",
        paused.body
    );

    assert!(board.creations().is_empty(), "GitHub is never asked");
    assert!(board.actions(item).await.is_empty());
    let shown = board.shown(item).await;
    assert_eq!(shown["item"]["status"], "open");
    assert_eq!(shown["claim"], Value::Null);
}

#[tokio::test]
async fn a_token_github_refuses_at_the_call_is_marked_and_the_claim_is_refused_saying_why() {
    let board = Board::new(&claimed_or_severity()).await;
    let item = board.item("Refund rounding", "S4").await;
    board
        .world
        .fakes
        .tracker
        .answer_next(Scripted::Fail(TrackerError::TokenRefused(
            RefusedReason::Refused,
        )));
    let claimed = board.claim(item).await;
    assert_error(&claimed, StatusCode::CONFLICT, "tracker_token_missing");
    let message = claimed.body["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("GitHub refused") && message.contains("yw tracker token set"),
        "{message}"
    );
    let status = board.world.get(&board.bob, "/v1/tracker/token").await;
    assert_eq!(status.body["token"]["state"], "refused", "{}", status.body);
    assert_eq!(board.actions(item).await[0].state, ActionState::Blocked);
    assert_eq!(board.shown(item).await["claim"], Value::Null);
}

#[tokio::test]
async fn a_limit_github_sets_on_a_members_request_pauses_their_token_and_their_next_request_waits_for_it()
 {
    let board = Board::new(&claimed_or_severity()).await;
    let item = board.item("Refund rounding", "S4").await;
    board
        .world
        .fakes
        .tracker
        .answer_next(Scripted::Fail(TrackerError::RateLimited {
            retry_after: Some(Duration::minutes(5)),
            secondary: true,
        }));
    let claimed = board.claim(item).await;
    assert_error(
        &claimed,
        StatusCode::SERVICE_UNAVAILABLE,
        "tracker_unavailable",
    );
    assert_eq!(
        claimed.body["error"]["details"]["until"], "2026-03-02T09:05:00Z",
        "{}",
        claimed.body
    );

    let other = board.item("Footer links", "S4").await;
    let published = board
        .world
        .post(&board.bob, &format!("/v1/items/{other}/publish"), json!({}))
        .await;
    assert_error(
        &published,
        StatusCode::SERVICE_UNAVAILABLE,
        "tracker_unavailable",
    );
    assert_eq!(
        published.body["error"]["details"]["until"], "2026-03-02T09:05:00Z",
        "{}",
        published.body
    );
    assert_eq!(board.creations().len(), 1, "GitHub is asked once");
}

#[tokio::test]
async fn a_token_github_refuses_after_its_member_replaced_it_leaves_the_new_one_usable() {
    // a claim refused for the token, and a creation whose issue is left to the worker
    for claiming in [true, false] {
        let board = Board::new(&claimed_or_severity()).await;
        let (path, body) = if claiming {
            let item = board.item("Refund rounding", "S4").await;
            (
                format!("/v1/items/{item}/claim"),
                json!({"session_id": board.session}),
            )
        } else {
            (
                "/v1/items".to_owned(),
                json!({"title": "Invoices total zero", "severity": "S2"}),
            )
        };
        let gate = board.world.fakes.tracker.hold_next_create();
        let mut asked = request(
            Method::POST,
            &path,
            Some(&board.bob.token),
            Some(body.to_string()),
        );
        asked
            .extensions_mut()
            .insert(ConnectInfo(PEER.parse::<SocketAddr>().unwrap()));
        let router = board.world.router.clone();
        let bobs = tokio::spawn(async move {
            let response = router.oneshot(asked).await.unwrap();
            let status = response.status();
            let bytes = response.into_body().collect().await.unwrap().to_bytes();
            (status, serde_json::from_slice::<Value>(&bytes).unwrap())
        });
        gate.arrived().await;

        board
            .verifier
            .accepts("bob-second-token", "bob-gh", Some(FULL));
        board
            .world
            .app
            .set_tracker_token
            .execute(
                &board.bob.actor,
                TrackerToken::parse("bob-second-token").unwrap(),
            )
            .await
            .unwrap();
        board
            .world
            .fakes
            .tracker
            .answer_next(Scripted::Fail(TrackerError::TokenRefused(
                RefusedReason::Refused,
            )));
        gate.release();

        let (status, body) = bobs.await.unwrap();
        if claiming {
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["error"]["code"], "tracker_token_missing", "{body}");
        } else {
            assert_eq!(status, StatusCode::CREATED, "{body}");
        }
        let token = board.world.get(&board.bob, "/v1/tracker/token").await;
        assert_eq!(
            token.body["token"]["state"], "usable",
            "{path}: {}",
            token.body
        );
    }
}

#[tokio::test]
async fn raising_an_items_severity_to_the_one_published_files_its_opening_for_the_worker() {
    let board = Board::new(&claimed_or_severity()).await;
    let item = board.item("Refund rounding", "S4").await;
    let cleared = board
        .edit(item, json!({"severity": null, "reason": "not a defect"}))
        .await;
    assert_eq!(cleared.status, StatusCode::OK, "{}", cleared.body);
    assert!(
        board.actions(item).await.is_empty(),
        "a severity the rule does not publish files nothing"
    );

    let raised = board
        .edit(
            item,
            json!({"severity": "S2", "reason": "seen in production"}),
        )
        .await;
    assert_eq!(raised.status, StatusCode::OK, "{}", raised.body);
    let actions = board.actions(item).await;
    assert_eq!(actions.len(), 1, "{actions:?}");
    assert!(
        matches!(
            &actions[0].payload,
            ActionPayload::CreateIssue(create) if create.title.as_str() == "Refund rounding"
        ),
        "{actions:?}"
    );
    assert_eq!(actions[0].state, ActionState::Queued, "through the outbox");
    assert_eq!(actions[0].author, Some(board.bob.actor.member));
    assert!(
        board.creations().is_empty(),
        "nothing is opened in the request"
    );
}

#[tokio::test]
async fn a_creation_whose_issue_could_not_be_opened_keeps_the_item_and_says_its_issue_is_pending() {
    let board = Board::new(&claimed_or_severity()).await;
    board
        .world
        .fakes
        .tracker
        .answer_next(Scripted::Fail(TrackerError::Transient {
            reason: "bad gateway".to_owned(),
        }));
    let created = board
        .create(&board.bob, "Invoices total zero", json!({"severity": "S2"}))
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    assert_eq!(created.body["issue"], "pending");
    let item = created.body["item"]["id"].as_u64().unwrap();
    assert_eq!(board.shown(item).await["item"]["ref"], Value::Null);
    let actions = board.actions(item).await;
    assert_eq!(actions.len(), 1, "{actions:?}");
    assert_eq!(
        actions[0].state,
        ActionState::Unknown,
        "the worker finds out"
    );
}

#[tokio::test]
async fn a_scripted_creation_files_its_issue_through_the_outbox() {
    let board = Board::new(&claimed_or_severity()).await;
    let created = board
        .create(
            &board.alice,
            "Invoices total zero",
            json!({"severity": "S2", "check_similar": false, "reason": "moved from the old board"}),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    assert_eq!(created.body["issue"], "pending");
    assert!(
        board.creations().is_empty(),
        "nothing is opened in the request"
    );
    let item = created.body["item"]["id"].as_u64().unwrap();
    let actions = board.actions(item).await;
    assert_eq!(actions.len(), 1, "{actions:?}");
    assert_eq!(actions[0].state, ActionState::Queued);
    assert!(actions[0].logins.is_empty());
}

#[tokio::test]
async fn publishing_an_item_on_request_opens_its_issue_once() {
    let board = Board::new(&claimed_or_severity()).await;
    let item = board.item("Typo in the footer", "S4").await;
    let path = format!("/v1/items/{item}/publish");
    let first = board.world.post(&board.bob, &path, json!({})).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    assert_eq!(first.body["issue"], issue(1));
    assert_eq!(first.body["outcome"], "opened");
    let again = board.world.post(&board.bob, &path, json!({})).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body["issue"], issue(1));
    assert_eq!(again.body["outcome"], "existing");
    assert_eq!(board.creations().len(), 1);
}

#[tokio::test]
async fn items_are_listed_by_whether_their_issue_is_published() {
    let board = Board::new(&claimed_or_severity()).await;
    let published = board.item("Invoices total zero", "S2").await;
    let waiting = board.item("Typo in the footer", "S4").await;
    for (filter, expected) in [("true", published), ("false", waiting)] {
        let listed = board
            .world
            .get(&board.bob, &format!("/v1/items?published={filter}"))
            .await;
        assert_eq!(listed.status, StatusCode::OK, "{}", listed.body);
        let ids: Vec<u64> = listed.body["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["id"].as_u64().unwrap())
            .collect();
        assert_eq!(ids, [expected], "published={filter}");
    }
}

#[tokio::test]
async fn evidence_on_a_done_item_whose_issue_is_closed_is_taken_and_its_comment_queued() {
    let board = Board::new(&claimed_or_severity()).await;
    let item = board.item("Invoices total zero", "S2").await;
    assert_eq!(board.claim(item).await.status, StatusCode::OK);
    let done = board
        .world
        .post(&board.bob, &format!("/v1/items/{item}/done"), json!({}))
        .await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.body);
    let mut tx = board.world.store.begin().await.unwrap();
    let mut record = tx
        .item(board.alice.actor.project, ItemId(item))
        .await
        .unwrap()
        .unwrap();
    record.closed = true;
    tx.update_item(board.alice.actor.project, &record)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let comments = |actions: Vec<Action>| {
        actions
            .iter()
            .filter(|action| matches!(action.payload, ActionPayload::Comment(_)))
            .count()
    };
    let before = comments(board.actions(item).await);
    let evidence = board
        .world
        .post(
            &board.bob,
            &format!("/v1/items/{item}/evidence"),
            json!({"evidence": "Checked on staging: the totals add up"}),
        )
        .await;
    assert_eq!(evidence.status, StatusCode::OK, "{}", evidence.body);
    assert_eq!(evidence.body["recorded"], true, "{}", evidence.body);
    assert_eq!(
        comments(board.actions(item).await),
        before + 1,
        "its comment is queued"
    );
}

#[tokio::test]
async fn a_column_the_board_does_not_offer_refuses_the_settings_naming_it_and_the_options() {
    let board = Board::new(&claimed_or_severity()).await;
    board.world.fakes.boards.shows(BoardShape {
        fields: vec![BoardField {
            name: "Status".to_owned(),
            options: vec![
                "Todo".to_owned(),
                "In progress".to_owned(),
                "Done".to_owned(),
            ],
        }],
    });
    let before = board.settings_shown().await;
    let asked = board.world.fakes.boards.asked().len();
    let refused = board
        .apply(settings(
            &claimed_or_severity(),
            &json!({"columns": {"published": "Todo", "claimed": "Doing"}}),
        ))
        .await;
    assert_error(
        &refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "unknown_board_option",
    );
    let message = refused.body["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("Doing") && message.contains("Todo, In progress, Done"),
        "{message}"
    );
    assert_eq!(refused.body["error"]["details"]["name"], "Doing");
    assert_eq!(
        refused.body["error"]["details"]["options"],
        json!(["Todo", "In progress", "Done"])
    );
    assert_eq!(board.settings_shown().await, before, "nothing is saved");
    assert_eq!(
        board.world.fakes.boards.asked().len(),
        asked + 1,
        "the board is read once, at this apply"
    );
}

#[tokio::test]
async fn a_field_or_a_listed_value_the_board_lacks_refuses_the_settings() {
    let board = Board::new(&claimed_or_severity()).await;
    board.world.fakes.boards.shows(BoardShape {
        fields: vec![
            BoardField {
                name: "Status".to_owned(),
                options: vec!["Todo".to_owned()],
            },
            BoardField {
                name: "Module".to_owned(),
                options: vec!["Billing".to_owned(), "Auth".to_owned()],
            },
        ],
    });
    let before = board.settings_shown().await;
    let no_field = board
        .apply(settings(
            &claimed_or_severity(),
            &json!({"fields": {"severity": "Severity"}}),
        ))
        .await;
    assert_error(
        &no_field,
        StatusCode::UNPROCESSABLE_ENTITY,
        "unknown_board_option",
    );
    assert_eq!(no_field.body["error"]["details"]["name"], "Severity");
    assert_eq!(
        no_field.body["error"]["details"]["options"],
        json!(["Status", "Module"])
    );

    let no_value = board
        .apply(settings(
            &claimed_or_severity(),
            &json!({"fields": {"module": "Module"}}),
        ))
        .await;
    assert_error(
        &no_value,
        StatusCode::UNPROCESSABLE_ENTITY,
        "unknown_board_option",
    );
    assert_eq!(no_value.body["error"]["details"]["field"], "Module");
    assert_eq!(no_value.body["error"]["details"]["name"], "search");
    assert_eq!(
        no_value.body["error"]["details"]["options"],
        json!(["Billing", "Auth"])
    );
    assert_eq!(board.settings_shown().await, before, "nothing is saved");
}

#[tokio::test]
async fn tracker_settings_need_the_admins_token_a_reader_with_one_and_a_board_that_answers() {
    let board = Board::without_settings(World::with_tracker).await;
    let carol = board.world.member(&board.alice, "carol", Role::Admin).await;
    let before = board.settings_shown().await;

    let by_carol = board
        .world
        .put(
            &carol,
            "/v1/admin/settings",
            settings(&claimed_or_severity(), &json!({})),
        )
        .await;
    assert_error(&by_carol, StatusCode::CONFLICT, "tracker_token_missing");

    let read_by_carol = board
        .apply(settings(
            &claimed_or_severity(),
            &json!({"reader": "carol"}),
        ))
        .await;
    assert_error(
        &read_by_carol,
        StatusCode::CONFLICT,
        "tracker_token_missing",
    );
    let message = read_by_carol.body["error"]["message"].as_str().unwrap();
    assert!(message.contains("carol"), "{message}");

    board.world.fakes.boards.fails(TrackerError::Transient {
        reason: "bad gateway".to_owned(),
    });
    let unreachable = board
        .apply(settings(&claimed_or_severity(), &json!({})))
        .await;
    assert_error(
        &unreachable,
        StatusCode::SERVICE_UNAVAILABLE,
        "tracker_unavailable",
    );
    assert_eq!(board.settings_shown().await, before, "nothing is saved");
}

#[tokio::test]
async fn a_server_with_no_connection_to_the_tracker_refuses_tracker_settings() {
    let board = Board::without_settings(World::unconnected).await;
    let refused = board
        .apply(settings(&claimed_or_severity(), &json!({})))
        .await;
    assert_error(
        &refused,
        StatusCode::SERVICE_UNAVAILABLE,
        "tracker_unavailable",
    );
    let message = refused.body["error"]["message"].as_str().unwrap();
    assert!(message.contains("GitHub"), "{message}");
}
