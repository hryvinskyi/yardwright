use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use time::OffsetDateTime;
use yw_app::ports::Store;
use yw_domain::ids::{ActionId, ItemId};
use yw_domain::tracker::{ActionOn, NewAction};
use yw_fake_endpoints::{FakeHttp, HttpAnswer, HttpRequest};

use super::*;

const REPO_LABELS: &str = "/repos/acme/widgets/labels?per_page=100";
const ISSUE: &str = "/repos/acme/widgets/issues/7";
const ISSUE_LABELS: &str = "/repos/acme/widgets/issues/7/labels";
const KEEP: &str = "triaged";
const LABEL: &str = "factory: delivered";

struct LabelState {
    forbidden_read: Option<&'static str>,
    catalog: bool,
    denied: bool,
    omit_write: bool,
    lose_answer: bool,
    labels: BTreeSet<String>,
}

fn answer(state: &mut LabelState, request: &HttpRequest) -> HttpAnswer {
    let token = request.header("authorization").unwrap_or_default();
    let member = token.ends_with(BOB_TOKEN);
    if request.path == "/user" && member {
        return HttpAnswer::new(200, r#"{"login":"bob-gh"}"#)
            .with_header("x-oauth-scopes", "repo, project");
    }
    if !member {
        return HttpAnswer::new(401, "{}");
    }
    let labels = |state: &LabelState| {
        state
            .labels
            .iter()
            .map(|name| json!({"name": name}))
            .collect::<Vec<_>>()
    };
    match (request.method.as_str(), request.path.as_str()) {
        ("GET", path) if state.forbidden_read == Some(path) => HttpAnswer::new(
            403,
            r#"{"message":"Resource not accessible by personal access token"}"#,
        ),
        ("GET", ISSUE) => HttpAnswer::new(200, &json!({"labels": labels(state)}).to_string()),
        ("GET", REPO_LABELS) if state.catalog => {
            HttpAnswer::new(200, &json!([{"name":KEEP}, {"name":LABEL}]).to_string())
        }
        ("GET", REPO_LABELS) => HttpAnswer::new(200, &json!([{"name":KEEP}]).to_string()),
        ("POST", ISSUE_LABELS) if state.denied => HttpAnswer::new(
            403,
            r#"{"message":"Resource not accessible by personal access token"}"#,
        ),
        ("POST", ISSUE_LABELS) => {
            let body: Value = serde_json::from_slice(&request.body).unwrap();
            assert_eq!(body, json!({"labels": [LABEL]}));
            if !state.omit_write {
                state.labels.insert(LABEL.to_owned());
            }
            let reply = HttpAnswer::new(200, &json!(labels(state)).to_string());
            if state.lose_answer {
                reply.unanswered()
            } else {
                reply
            }
        }
        _ => HttpAnswer::new(404, "{}"),
    }
}

struct Queued {
    endpoint: FakeHttp,
    state: Arc<Mutex<LabelState>>,
    world: World,
    bob: Person,
    id: ActionId,
}

impl Queued {
    async fn new(catalog: bool, denied: bool, omit_write: bool, lose_answer: bool) -> Self {
        let state = Arc::new(Mutex::new(LabelState {
            forbidden_read: None,
            catalog,
            denied,
            omit_write,
            lose_answer,
            labels: [KEEP.to_owned()].into(),
        }));
        let shared = state.clone();
        let endpoint = FakeHttp::responding(Arc::new(move |request| {
            answer(&mut shared.lock().unwrap(), request)
        }))
        .unwrap();
        let world = World::on_github_url(&endpoint.url()).await;
        let alice = world.project("widgets", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        let made = world
            .post(
                &bob,
                "/v1/items",
                json!({
                    "title": "Refund rounding", "ref": "gh:acme/widgets#7"
                }),
            )
            .await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
        let item = ItemId(made.body["item"]["id"].as_u64().unwrap());
        let token = world.put_text(&bob, "/v1/tracker/token", BOB_TOKEN).await;
        assert_eq!(token.status, StatusCode::OK, "{}", token.body);
        let project = bob.actor.project;
        let mut tx = world.store.begin().await.unwrap();
        tx.put_settings(
            project,
            &serde_json::from_value(settings(&claimed_or_severity())).unwrap(),
        )
        .await
        .unwrap();
        let payload = serde_json::from_value(json!({
            "kind": "add_issue_label",
            "target": {"repo": "acme/widgets", "number": 7},
            "label": LABEL,
            "run": "run-a",
            "event": "delivered",
            "event_ref": "release-1",
            "pr": "acme/widgets#10",
            "checked_sha": "a".repeat(40)
        }))
        .unwrap();
        let id = tx
            .insert_tracker_action(
                project,
                &NewAction {
                    on: ActionOn::Item(item),
                    key: None,
                    author: Some(bob.actor.member),
                    payload,
                    login: None,
                    held: false,
                    at: OffsetDateTime::UNIX_EPOCH,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        Self {
            endpoint,
            state,
            world,
            bob,
            id,
        }
    }

    async fn run(&self) -> Action {
        let pass = self.world.app.tracker_worker.execute().await.unwrap();
        assert!(pass.failed.is_empty(), "{pass:?}");
        let mut tx = self.world.store.read().await.unwrap();
        tx.tracker_action(self.bob.actor.project, self.id)
            .await
            .unwrap()
            .unwrap()
    }

    fn label_posts(&self) -> usize {
        self.endpoint
            .requests()
            .iter()
            .filter(|request| request.path == ISSUE_LABELS && request.method == "POST")
            .count()
    }
}

#[tokio::test]
async fn a_missing_label_or_forbidden_write_preserves_other_labels_and_can_be_retried() {
    for (catalog, denied, refused_posts) in [(false, false, 0), (true, true, 1)] {
        let queue = Queued::new(catalog, denied, false, false).await;
        let refused = queue.run().await;
        assert_eq!(refused.state, ActionState::Blocked, "{refused:?}");
        assert_eq!(queue.label_posts(), refused_posts);
        assert_eq!(queue.state.lock().unwrap().labels, [KEEP.to_owned()].into());
        {
            let mut state = queue.state.lock().unwrap();
            state.catalog = true;
            state.denied = false;
        }
        let retried = queue
            .world
            .post(
                &queue.bob,
                &format!("/v1/admin/tracker/actions/{}/retry", queue.id),
                json!({}),
            )
            .await;
        assert_eq!(retried.status, StatusCode::OK, "{}", retried.body);
        assert_eq!(queue.run().await.state, ActionState::Done);
        assert_eq!(queue.label_posts(), refused_posts + 1);
        assert_eq!(
            queue.state.lock().unwrap().labels,
            [KEEP.to_owned(), LABEL.to_owned()].into()
        );
        assert!(
            queue
                .endpoint
                .requests()
                .iter()
                .any(|request| request.method == "GET" && request.path == REPO_LABELS)
        );
        assert!(
            queue.endpoint.requests().iter().all(
                |req| req.method == "GET" || (req.method == "POST" && req.path == ISSUE_LABELS)
            )
        );
    }
}

#[tokio::test]
async fn a_label_applied_before_a_lost_answer_is_found_without_a_second_post() {
    let queue = Queued::new(true, false, false, true).await;
    assert_eq!(queue.run().await.state, ActionState::Unknown);
    queue.world.fakes.clock.advance(Duration::seconds(30));
    assert_eq!(queue.run().await.state, ActionState::Done);
    assert_eq!(queue.label_posts(), 1);
    assert_eq!(
        queue.state.lock().unwrap().labels,
        [KEEP.to_owned(), LABEL.to_owned()].into()
    );
}

#[tokio::test]
async fn a_success_status_without_the_label_leaves_the_write_retryable() {
    let queue = Queued::new(true, false, true, false).await;
    let unconfirmed = queue.run().await;
    assert_ne!(unconfirmed.state, ActionState::Done, "{unconfirmed:?}");
    assert_eq!(queue.label_posts(), 1);
    assert_eq!(queue.state.lock().unwrap().labels, [KEEP.to_owned()].into());
}

#[tokio::test]
async fn label_read_permissions_block_only_the_affected_action() {
    for path in [ISSUE, REPO_LABELS] {
        let queue = Queued::new(true, false, false, false).await;
        queue.state.lock().unwrap().forbidden_read = Some(path);
        assert_eq!(queue.run().await.state, ActionState::Blocked);
        assert_eq!(queue.label_posts(), 0);
        queue.state.lock().unwrap().forbidden_read = None;
        let retry = queue
            .world
            .post(
                &queue.bob,
                &format!("/v1/admin/tracker/actions/{}/retry", queue.id),
                json!({}),
            )
            .await;
        assert_eq!(retry.status, StatusCode::OK);
        assert_eq!(queue.run().await.state, ActionState::Done);
    }
}
