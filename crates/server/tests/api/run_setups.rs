//! How the runs of a machine work, asked for and changed in the browser
//! (`/ui/api/run-listeners/{checkout}/asks`), given to the checkout that listens there and answered by
//! it (`/v1/run-listeners/{checkout}/asks/{ask}`).

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};

use yw_domain::member::Role;
use yw_domain::run::setup::SealedText;
use yw_server::ui::{FORM_TOKEN_HEADER, LANGUAGE_HEADER};

use crate::support::{Answer, PEER, Person, World, assert_error, request};
use crate::ui_support::{Browser, sign_in};

mod candidates;

const LISTENER: &str = "/v1/run-listeners/0123456789abcdef0123456789abcdef";
const ASKS: &str = "/ui/api/run-listeners/0123456789abcdef0123456789abcdef/asks";

/// What only alice's browser and her machine can open.
const SEALED: &str = "Zm9v-YmFy_09";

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

    /// What alice's machine is asked of how its runs work. One that does not show that keeps no candidates
    /// either.
    async fn listens(&self, shows_setup: bool) -> Value {
        let mut listening = json!({
            "machine": {"id": "00000000000000000000000000000a11", "host": "alice-mac"},
            "repository": "web", "room": 2, "resting": [], "names_files": true,
            "begins_from": true, "ends_and_checks": true,
        });
        if shows_setup {
            listening["shows_setup"] = json!(true);
            listening["keeps_candidates"] = json!(true);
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

/// What is asked to have these branches joined and checked.
fn checks(branches: &[&str]) -> Value {
    json!({
        "do": "check", "key": "c-1", "scenario": "release", "changes": {"branches": branches},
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
        (json!({"want": "read", "sealed": SEALED}), "sealed"),
        (json!({"want": "read", "sought": "ask"}), "sought"),
        (change(|body| body["sought"] = json!("ask")), "sought"),
        (
            json!({"want": "sealed", "sealed": SEALED, "sought": "ask"}),
            "sought",
        ),
        (json!({"want": "files", "sought": ""}), "sought"),
        (json!({"want": "files", "key": "c-1"}), "key"),
        (json!({"want": "files", "sealed": SEALED}), "sealed"),
        (json!({"want": "starts", "search": "two\nlines"}), "search"),
        (json!({"want": "starts", "sought": "ask"}), "sought"),
        (json!({"want": "starts", "key": "c-1"}), "key"),
        (json!({"want": "starts", "sealed": SEALED}), "sealed"),
        (json!({"want": "files", "search": "round"}), "search"),
        (json!({"want": "end", "key": "c-1"}), "key"),
        (json!({"want": "end", "sealed": SEALED}), "sealed"),
        (json!({"want": "end", "sought": "ask"}), "sought"),
        (json!({"want": "candidates"}), "candidates"),
        (
            json!({"want": "candidates", "candidates": {"do": "look"}, "key": "c-1"}),
            "key",
        ),
        (
            json!({"want": "read", "candidates": {"do": "look"}}),
            "candidates",
        ),
        (
            json!({"want": "candidates", "candidates": checks(&["feature-a", "-feature-b"])}),
            "candidates",
        ),
        (change(|body| body["sealed"] = json!(SEALED)), "sealed"),
        (json!({"want": "sealed"}), "sealed"),
        (
            json!({"want": "sealed", "sealed": SEALED, "key": "c-1"}),
            "key",
        ),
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
async fn why_a_field_is_refused_is_told_in_the_language_of_the_page() {
    let desk = Desk::new().await;
    let mut wanted = wanted();
    let mut twice = wanted["profiles"][0].clone();
    twice["was"] = Value::Null;
    twice["reviewer"] = json!("left");
    twice["implementer"] = json!({"agent": {"program": "alpha", "model": null, "effort": null}});
    wanted["profiles"].as_array_mut().unwrap().push(twice);
    let body = json!({"want": "change", "key": "c-1", "seen": "b".repeat(64), "wanted": wanted});
    let mut asked = request(Method::POST, ASKS, None, Some(body.to_string()));
    let headers = asked.headers_mut();
    headers.insert(LANGUAGE_HEADER, "uk".parse().unwrap());
    headers.insert(header::COOKIE, desk.browser.cookie.parse().unwrap());
    headers.insert(FORM_TOKEN_HEADER, desk.browser.token.parse().unwrap());
    let refused = desk.world.send(asked, PEER).await;
    assert_error(
        &refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
    let details = &refused.body["error"]["details"];
    assert_eq!(details["field"], "wanted.profiles.1.name");
    assert_eq!(details["why"], "таку назву вже має інший профіль");
}

#[tokio::test]
async fn the_files_of_a_checkout_are_named_by_its_machine() {
    let desk = Desk::new().await;
    let asked = desk.asks(json!({"want": "files", "sought": "ask"})).await;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
    let ask = &asked.body["ask"];
    let given = json!([{"id": ask, "want": "files", "sought": "ask"}]);
    assert_eq!(desk.listens(true).await, given);
    let outside = json!({"files": {"names": ["../x"], "whole": true}});
    let refused = desk.answers(ask, outside).await;
    assert_error(
        &refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
    assert_eq!(refused.body["error"]["details"]["field"], "answer");
    let files = json!({"files": {"names": ["src/task.rs", "docs/a mask.md"], "whole": false}});
    let taken = desk.answers(ask, files.clone()).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    assert_eq!(desk.reads(ask).await.body, json!({ "answer": files }));
}

#[tokio::test]
async fn what_a_run_can_begin_from_is_told_by_the_checkout_it_is_to_work_in() {
    let desk = Desk::new().await;
    let wanted = json!({"want": "starts", "search": "round the"});
    let asked = desk.asks(wanted.clone()).await;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
    let ask = &asked.body["ask"];
    let mut given = wanted;
    given["id"] = ask.clone();
    assert_eq!(desk.listens(true).await, json!([given]));
    let starts = json!({"starts": {
        "pulls": {"unread": {"why": "the forge does not answer"}}, "branches": ["main"], "all_branches": true,
        "runs": [], "all_runs": true,
    }});
    let taken = desk.answers(ask, starts.clone()).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    assert_eq!(desk.reads(ask).await.body, json!({ "answer": starts }));
}

#[tokio::test]
async fn a_check_of_two_branches_reaches_the_machine_as_it_is_and_its_answer_the_member_alone() {
    let desk = Desk::new().await;
    let wanted = json!({"want": "candidates", "candidates": checks(&["feature-a", "feature-b"])});
    let asked = desk.asks(wanted.clone()).await;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
    let ask = &asked.body["ask"];
    let mut given = wanted;
    given["id"] = ask.clone();
    assert_eq!(desk.listens(true).await, json!([given]));

    let stops = desk.answers(ask, json!({"candidates": "stops"})).await;
    assert_error(&stops, StatusCode::NOT_FOUND, "not_found");
    let began = json!({"candidates": "began"});
    let taken = desk.answers(ask, began.clone()).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    let bob = desk.world.member(&desk.alice, "bob", Role::Admin).await;
    let browser = sign_in(&desk.world, &bob).await;
    let path = format!("{ASKS}/{ask}");
    let by_bob = browser.script(&desk.world, Method::GET, &path, None).await;
    assert_error(&by_bob, StatusCode::NOT_FOUND, "not_found");
    assert_eq!(desk.reads(ask).await.body, json!({ "answer": began }));
}

#[tokio::test]
async fn the_most_that_can_be_told_of_candidates_is_taken() {
    let desk = Desk::new().await;
    let id = "c".repeat(64);
    for (does, answer) in [
        (json!({"do": "look"}), json!({"here": candidates::here()})),
        (
            json!({"do": "report", "candidate": id}),
            json!({"report": candidates::report()}),
        ),
    ] {
        let asked = json!({"want": "candidates", "candidates": does});
        let asked = desk.asks(asked).await;
        let ask = &asked.body["ask"];
        let taken = desk.answers(ask, json!({ "candidates": answer })).await;
        assert_eq!(taken.status, StatusCode::OK, "{does}: {}", taken.body);
    }
}

#[tokio::test]
async fn a_checkout_is_asked_to_listen_no_more_and_says_that_it_ends() {
    let desk = Desk::new().await;
    let asked = desk.asks(json!({"want": "end"})).await;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
    let ask = &asked.body["ask"];
    let given = json!([{"id": ask, "want": "end"}]);
    assert_eq!(desk.listens(true).await, given);
    let taken = desk.answers(ask, json!("ends")).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    assert_eq!(desk.reads(ask).await.body, json!({"answer": "ends"}));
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
    let look = json!({"want": "candidates", "candidates": {"do": "look"}});
    let older = desk.asks(look).await;
    assert_error(&older, StatusCode::CONFLICT, "candidates_unsupported");
}

#[tokio::test]
async fn what_is_sealed_passes_between_a_member_and_their_machine_as_it_is_and_reaches_nobody_else()
{
    let desk = Desk::new().await;
    let sealed = json!({"want": "sealed", "sealed": SEALED});
    let asked = desk.asks(sealed.clone()).await;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
    let ask = &asked.body["ask"];

    let (read, answer) = (format!("{ASKS}/{ask}"), format!("{LISTENER}/asks/{ask}"));
    let says = json!({"answer": {"sealed": "b3RoZXI"}});
    let bob = desk.world.member(&desk.alice, "bob", Role::Admin).await;
    let browser = sign_in(&desk.world, &bob).await;
    let by_bob =
        async |method, path: &str, body| browser.script(&desk.world, method, path, body).await;
    let asks = by_bob(Method::POST, ASKS, Some(sealed.clone())).await;
    assert_error(&asks, StatusCode::CONFLICT, "nobody_listens");
    let reads = by_bob(Method::GET, &read, None).await;
    assert_error(&reads, StatusCode::NOT_FOUND, "not_found");
    let answers = desk.world.put(&bob, &answer, says.clone()).await;
    assert_error(&answers, StatusCode::NOT_FOUND, "not_found");
    let bot = desk.world.member(&desk.alice, "bot", Role::Importer).await;
    let asks = desk.world.post(&bot, ASKS, sealed).await;
    assert_error(&asks, StatusCode::UNAUTHORIZED, "unauthorized");
    let reads = desk.world.get(&bot, &read).await;
    assert_error(&reads, StatusCode::UNAUTHORIZED, "unauthorized");
    let answers = desk.world.put(&bot, &answer, says).await;
    assert_error(&answers, StatusCode::FORBIDDEN, "forbidden");

    let given = json!([{"id": ask, "want": "sealed", "sealed": SEALED}]);
    assert_eq!(desk.listens(true).await, given);
    let shows = desk.answers(ask, standing()).await;
    assert_error(&shows, StatusCode::NOT_FOUND, "not_found");
    let comes_back = json!({"sealed": "YmFy_-Zm9v"});
    let other = desk.asks(json!({"want": "read"})).await;
    let shows = desk.answers(&other.body["ask"], comes_back.clone()).await;
    assert_error(&shows, StatusCode::NOT_FOUND, "not_found");
    let taken = desk.answers(ask, comes_back.clone()).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    let read = desk.reads(ask).await;
    assert_eq!(read.body, json!({ "answer": comes_back }));
}

#[tokio::test]
async fn a_machine_can_say_that_it_did_not_open_what_was_sealed_or_opens_nothing() {
    let desk = Desk::new().await;
    for answer in [json!("not_opened"), json!({"closed": "commands"})] {
        let asked = desk.asks(json!({"want": "sealed", "sealed": SEALED})).await;
        let ask = &asked.body["ask"];
        let taken = desk.answers(ask, answer.clone()).await;
        assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
        let read = desk.reads(ask).await;
        assert_eq!(read.body, json!({ "answer": answer }));
    }
}

#[tokio::test]
async fn a_sealed_text_is_taken_up_to_its_limit_and_a_refused_one_is_not_repeated() {
    let desk = Desk::new().await;
    let sealed = |text: &str| json!({"want": "sealed", "sealed": text});
    let longest = "Zm9v".repeat(SealedText::MAX_CHARS / 4);
    let asked = desk.asks(sealed(&longest)).await;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
    let ask = &asked.body["ask"];

    let refuses = |refused: Answer, field: &str| {
        assert_error(
            &refused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
        );
        assert_eq!(refused.body["error"]["details"]["field"], field);
        assert!(!refused.body.to_string().contains("Zm9v"));
    };
    for text in [&format!("{longest}A"), "Zm9v+"] {
        refuses(desk.asks(sealed(text)).await, "sealed");
        refuses(desk.answers(ask, json!({ "sealed": text })).await, "answer");
    }
    let given = desk.listens(true).await;
    assert_eq!(given.as_array().map(Vec::len), Some(1));
    assert!(given[0]["sealed"] == longest);
}
