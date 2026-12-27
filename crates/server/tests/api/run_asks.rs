//! What a member asks of the machine of a run: in the browser (`/ui/api/runs/{run}/asks`), given to the
//! checkout that listens there (`/v1/run-listeners`) and answered by it (`/v1/runs/{run}/asks/{ask}`).

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use yw_domain::member::Role;

use crate::support::{Answer, Person, World, assert_error};
use crate::ui_support::{Browser, sign_in};

const LISTENER: &str = "/v1/run-listeners/0123456789abcdef0123456789abcdef";
const MACHINE: &str = "00000000000000000000000000000a11";
const RUN: &str = "r-0123456789ab";
const ASKS: &str = "/ui/api/runs/r-0123456789ab/asks";

/// Alice, whose machine listens and works on a run, with a browser.
struct Desk {
    world: World,
    alice: Person,
    browser: Browser,
}

impl Desk {
    async fn new() -> Self {
        let world = World::new().await;
        let alice = world.project("acme", "alice").await;
        let browser = sign_in(&world, &alice).await;
        let item = world.item(&alice, None, "Round the bill").await;
        let report = json!({
            "seq": 1, "items": [{"item": item}], "state": "checking", "round": 1,
            "machine": {"id": MACHINE, "host": "alice-mac"},
        });
        let kept = world.put(&alice, &format!("/v1/runs/{RUN}"), report).await;
        assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);
        let desk = Self {
            world,
            alice,
            browser,
        };
        desk.listens().await;
        desk
    }

    /// What alice's machine is asked of her runs.
    async fn listens(&self) -> Value {
        let listening = json!({
            "machine": {"id": MACHINE, "host": "alice-mac"},
            "repository": "web", "room": 2, "resting": [],
        });
        let told = self.world.put(&self.alice, LISTENER, listening).await;
        assert_eq!(told.status, StatusCode::OK, "{}", told.body);
        told.body["asks"].clone()
    }

    async fn asks(&self, browser: &Browser, body: Value) -> Answer {
        browser
            .script(&self.world, Method::POST, ASKS, Some(body))
            .await
    }

    async fn reads(&self, ask: &Value) -> Answer {
        let path = format!("{ASKS}/{ask}");
        self.browser
            .script(&self.world, Method::GET, &path, None)
            .await
    }

    async fn answers(&self, ask: &Value, body: Value) -> Answer {
        let path = format!("/v1/runs/{RUN}/asks/{ask}");
        self.world.put(&self.alice, &path, body).await
    }
}

fn outputs() -> Value {
    json!([{
        "number": 3, "program": "tests", "stage": "checking", "round": 1, "stream": "all",
        "size": 262_144, "is_kept": true, "began_at": "2026-03-02T09:00:00Z",
        "ended_at": "2026-03-02T09:00:09Z", "end": "failed",
    }])
}

#[tokio::test]
async fn an_output_asked_for_in_the_browser_comes_back_from_the_machine_that_has_it() {
    let desk = Desk::new().await;
    let part = json!({"number": 3, "place": {"before": 262_144}});
    let outputs_and_part = json!({"want": "outputs", "part": part});
    let asked = desk.asks(&desk.browser, outputs_and_part).await;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
    let ask = &asked.body["ask"];
    let given = json!([{"id": ask, "run": RUN, "want": "outputs", "part": part}]);
    assert_eq!(desk.listens().await, given);
    assert_eq!(desk.reads(ask).await.body, json!({"answer": null}));

    // The most there is of one part, in signs that take six times as much on the way.
    let text = "\u{1b}".repeat(262_144);
    let answer = json!({
        "outputs": outputs(),
        "part": {"number": 3, "from": 0, "to": 262_144, "text": text},
    });
    let taken = desk.answers(ask, answer.clone()).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    let read = desk.reads(ask).await;
    assert_eq!(read.status, StatusCode::OK);
    assert!(read.body == json!({ "answer": answer }), "another answer");
    assert_eq!(desk.listens().await, json!([]));
}

#[tokio::test]
async fn a_tree_asked_for_in_the_browser_is_told_there_with_its_place_on_the_machine() {
    let desk = Desk::new().await;
    for want in ["trees", "open_tree", "close_tree"] {
        let asked = desk.asks(&desk.browser, json!({ "want": want })).await;
        let ask = &asked.body["ask"];
        assert_eq!(
            desk.listens().await,
            json!([{"id": ask, "run": RUN, "want": want}])
        );
        let trees = json!({
            "own": null,
            "opened": {
                "standing": "open", "path": "/home/alice/widgets-runs/r-0123456789ab-open",
                "at": "a".repeat(40), "is_ready": false, "holds_changes": true,
                "why": "What prepares it failed: install.",
            },
        });
        let answer = json!({ "trees": trees });
        let taken = desk.answers(ask, answer.clone()).await;
        assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
        assert_eq!(desk.reads(ask).await.body, json!({ "answer": answer }));
    }
}

#[tokio::test]
async fn an_ask_and_an_answer_that_break_a_rule_are_refused_naming_the_field() {
    let desk = Desk::new().await;
    let asks = async |ask: Value| desk.asks(&desk.browser, ask).await;
    let first = json!({"number": 1, "place": "end"});
    for (ask, field) in [
        (json!({}), "want"),
        (json!({"want": "/etc/hosts"}), "want"),
        (
            json!({"want": "outputs", "part": {"number": 0, "place": "end"}}),
            "part",
        ),
        (
            json!({"want": "outputs", "part": {"number": 1, "place": "/etc"}}),
            "part",
        ),
        (json!({"want": "open_tree", "part": first}), "part"),
    ] {
        assert_field(&asks(ask).await, field);
    }
    let path = asks(json!({"want": "open_tree", "path": "/etc"})).await;
    assert_error(&path, StatusCode::BAD_REQUEST, "invalid_json");

    let ask = asks(json!({"want": "outputs"})).await.body["ask"].clone();
    let list = |list: Value| desk.answers(&ask, json!({ "outputs": list }));
    assert_field(&list(Value::Null).await, "outputs");
    let twice = [outputs()[0].clone(), outputs()[0].clone()];
    assert_field(&list(json!(twice)).await, "outputs");
    let longer = json!({"number": 3, "from": 0, "to": 1, "text": "more than a byte"});
    let answer = json!({"outputs": outputs(), "part": longer});
    assert_field(&desk.answers(&ask, answer).await, "part");
    let nowhere = json!({"own": "widgets-runs/r-1", "opened": {"standing": "none", "why": null}});
    let answer = json!({ "trees": nowhere });
    assert_field(&desk.answers(&ask, answer).await, "trees");
    assert_eq!(desk.reads(&ask).await.body, json!({"answer": null}));

    let nobody = desk.answers(&json!(7), json!({"outputs": []})).await;
    assert_error(&nobody, StatusCode::NOT_FOUND, "not_found");
}

#[tokio::test]
async fn another_member_is_told_that_there_is_no_such_run() {
    let desk = Desk::new().await;
    let bob = desk.world.member(&desk.alice, "bob", Role::Admin).await;
    let browser = sign_in(&desk.world, &bob).await;
    let asked = desk.asks(&browser, json!({"want": "outputs"})).await;
    assert_error(&asked, StatusCode::NOT_FOUND, "not_found");
    assert_eq!(desk.listens().await, json!([]));
}

fn assert_field(refused: &Answer, field: &str) {
    assert_error(refused, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
    assert_eq!(refused.body["error"]["details"]["field"], field);
}
