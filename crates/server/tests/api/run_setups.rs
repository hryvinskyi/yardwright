//! How the runs of a machine work, asked for and changed in the browser
//! (`/ui/api/run-listeners/{checkout}/asks`), given to the checkout that listens there and answered by
//! it (`/v1/run-listeners/{checkout}/asks/{ask}`).

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use yw_domain::member::Role;

use crate::support::{Answer, Person, World, assert_error};
use crate::ui_support::{Browser, sign_in};

const LISTENER: &str = "/v1/run-listeners/0123456789abcdef0123456789abcdef";
const ASKS: &str = "/ui/api/run-listeners/0123456789abcdef0123456789abcdef/asks";

/// Alice, whose machine listens, with a browser.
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
        let desk = Self {
            world,
            alice,
            browser,
        };
        desk.listens(true).await;
        desk
    }

    /// What alice's machine is asked of how its runs work.
    async fn listens(&self, shows_setup: bool) -> Value {
        let mut listening = json!({
            "machine": {"id": "00000000000000000000000000000a11", "host": "alice-mac"},
            "repository": "web", "room": 2, "resting": [],
        });
        if shows_setup {
            listening["shows_setup"] = json!(true);
        }
        let told = self.world.put(&self.alice, LISTENER, listening).await;
        assert_eq!(told.status, StatusCode::OK, "{}", told.body);
        told.body["setup_asks"].clone()
    }

    async fn asks(&self, body: Value) -> Answer {
        self.browser
            .script(&self.world, Method::POST, ASKS, Some(body))
            .await
    }

    async fn reads(&self, ask: &Value) -> Answer {
        let path = format!("{ASKS}/{ask}");
        self.browser
            .script(&self.world, Method::GET, &path, None)
            .await
    }

    async fn answers(&self, ask: &Value, answer: Value) -> Answer {
        let path = format!("{LISTENER}/asks/{ask}");
        self.world
            .put(&self.alice, &path, json!({ "answer": answer }))
            .await
    }
}

/// What the page asks for that gives `careful` another name and lets `alpha` do the work.
fn wanted() -> Value {
    json!({
        "implementer": {"program": "alpha", "model": null, "effort": "high"},
        "reviewer": null,
        "profiles": [
            {"name": "thorough", "was": "careful", "implementer": "left", "reviewer": "kept"},
        ],
        "pipeline": null, "base": "release/2", "branch_prefix": "agents",
        "pull_request": {
            "describe": true, "draft": false, "template": "own", "own_template": "## Why",
        },
    })
}

/// A machine whose runs work so.
fn standing() -> Value {
    let agent = json!({"program": {"named": "alpha"}, "effort": "high", "is_timed": false});
    json!({"stands": {
        "setup": {
            "implementer": agent,
            "reviewer": {"program": "any", "is_timed": true},
            "profiles": {"thorough": {"implementer": null, "reviewer": agent}},
            "pipeline": "implement",
            "base": {"remote": {"remote": "origin", "branch": "release/2"}},
            "branch_prefix": "agents",
            "pull_request": {
                "describe": true, "draft": false, "template": "own",
                "own_template": {"text": "## Why"},
            },
        },
        "digest": "a".repeat(64),
        "programs": [{
            "id": "alpha", "name": "Alpha", "efforts": ["low", "high"], "is_explicit": false,
        }],
        "pipelines": {"implement": {"fit": "Implement and review"}},
        "described": ["r-0123456789ab"],
        "made": ["c-1"],
    }})
}

#[tokio::test]
async fn a_change_made_in_the_browser_reaches_the_machine_and_what_stands_there_comes_back() {
    let desk = Desk::new().await;
    let read = desk.asks(json!({"want": "read"})).await;
    assert_eq!(read.status, StatusCode::CREATED, "{}", read.body);
    let change = json!({
        "want": "change", "key": "c-1", "seen": "b".repeat(64), "wanted": wanted(),
    });
    let changed = desk.asks(change.clone()).await;
    assert_eq!(changed.status, StatusCode::CREATED, "{}", changed.body);
    let (read, changed) = (&read.body["ask"], &changed.body["ask"]);
    let mut asked = change;
    asked["id"] = changed.clone();
    let given = desk.listens(true).await;
    assert_eq!(given, json!([{"id": read, "want": "read"}, asked]));

    assert_eq!(desk.reads(changed).await.body, json!({"answer": null}));
    let taken = desk.answers(changed, standing()).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    let stands = desk.reads(changed).await;
    assert_eq!(stands.body, json!({ "answer": standing() }));
    let refused = json!({"refused": {"runs_at_work": {
        "runs": ["r-0123456789ab"], "why": "described",
    }}});
    let taken = desk.answers(read, refused).await;
    assert_error(&taken, StatusCode::NOT_FOUND, "not_found");
    let taken = desk.answers(read, json!({"closed": "no_file"})).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    assert_eq!(desk.listens(true).await, json!([]));
}

#[tokio::test]
async fn a_field_that_breaks_a_rule_is_named_by_the_way_that_leads_to_it() {
    let desk = Desk::new().await;
    let change = |edit: fn(&mut Value)| {
        let mut body = json!({
            "want": "change", "key": "c-1", "seen": "b".repeat(64), "wanted": wanted(),
        });
        edit(&mut body);
        body
    };
    for (ask, field) in [
        (json!({"want": "run"}), "want"),
        (json!({"want": "read", "key": "c-1"}), "key"),
        (json!({"want": "read", "seen": "b".repeat(64)}), "seen"),
        (change(|body| body["key"] = json!("C 1")), "key"),
        (change(|body| body["seen"] = json!("b")), "seen"),
        (change(|body| body["wanted"] = Value::Null), "wanted"),
        (
            change(|body| body["wanted"]["checks"] = json!([{"command": "make"}])),
            "wanted",
        ),
        (
            change(|body| {
                let wanted = body["wanted"].as_object_mut();
                wanted.unwrap().remove("branch_prefix");
            }),
            "wanted",
        ),
        (
            change(|body| body["wanted"]["implementer"]["program"] = json!("/bin/sh")),
            "wanted.implementer.program",
        ),
        (
            change(|body| body["wanted"]["profiles"][0]["reviewer"] = json!("left")),
            "wanted.profiles.0",
        ),
    ] {
        let refused = desk.asks(ask).await;
        assert_error(
            &refused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
        );
        let details = &refused.body["error"]["details"];
        assert_eq!(details["field"], field);
        // A page says it beside the field, where the name of the field says nothing to a person.
        let is_told = details["why"].is_string();
        assert_eq!(is_told, field.starts_with("wanted."), "{details}");
    }
    assert_eq!(desk.listens(true).await, json!([]));
}

#[tokio::test]
async fn nobody_else_and_no_older_yw_is_asked() {
    let desk = Desk::new().await;
    let read = json!({"want": "read"});
    let bob = desk.world.member(&desk.alice, "bob", Role::Admin).await;
    let browser = sign_in(&desk.world, &bob).await;
    let by_bob = browser
        .script(&desk.world, Method::POST, ASKS, Some(read.clone()))
        .await;
    assert_error(&by_bob, StatusCode::CONFLICT, "nobody_listens");
    // A machine of alice's own token asks for nothing here: only a signed-in browser does.
    let by_token = desk.world.post(&desk.alice, ASKS, read.clone()).await;
    assert_error(&by_token, StatusCode::UNAUTHORIZED, "unauthorized");

    desk.listens(false).await;
    let older = desk.asks(read).await;
    assert_error(&older, StatusCode::CONFLICT, "run_setup_unsupported");
}
