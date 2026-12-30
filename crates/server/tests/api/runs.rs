//! What a member's machine reports of a managed run (`PUT /v1/runs/{run}`): which key and which
//! fields are taken, what is answered to a report sent again, and what the project's log tells of
//! it. And the steps of its agents (`POST /v1/runs/{run}/steps`): taken once each and in order, and
//! read by the run's own member alone.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use yw_domain::member::Role;

use crate::support::{World, assert_error};
use crate::ui_support::{Browser, sign_in};

const RUN: &str = "/v1/runs/r-0123456789ab";

fn report(seq: u64, state: &str, item: u64) -> Value {
    json!({
        "seq": seq,
        "items": [{"item": item, "claimed_at": null}],
        "state": state,
        "round": 1,
        "reason": "The disk is full",
    })
}

#[tokio::test]
async fn a_report_is_taken_once_and_the_log_tells_everybody_the_state_and_no_text_of_it() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    let item = world.item(&alice, None, "Round the bill").await;
    let mut told = report(7, "checking", item);
    told["story"] = json!({
        "title": "Round the bill", "why": "Cents get lost.", "changes": [], "checks": [],
        "pull": "acme/widgets#7", "shared": true,
    });
    told["pipeline"] = json!({"name": "bug", "step": "reproduce", "number": 1, "of": 5});
    for taken in [true, false] {
        let answer = world.put(&bob, RUN, told.clone()).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        assert_eq!(answer.body, json!({"seq": 7, "taken": taken}));
    }
    let another = world.put(&alice, RUN, report(8, "merged", item)).await;
    assert_error(&another, StatusCode::NOT_FOUND, "not_found");

    let log = world.get(&alice, "/v1/events").await;
    let told: Vec<_> = log.body["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["kind"] == "run_moved")
        .map(|event| event["payload"].clone())
        .collect();
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["run"], "r-0123456789ab");
    assert_eq!(told[0]["state"], "checking");
    for text in ["The disk is full", "Cents get lost.", "reproduce"] {
        assert!(!log.body.to_string().contains(text), "{}", log.body);
    }
}

#[tokio::test]
async fn a_report_that_breaks_a_rule_is_refused_naming_the_field() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let item = world.item(&alice, None, "Round the bill").await;
    let with = |field: &str, value: Value| {
        let mut body = report(1, "checking", item);
        body[field] = value;
        body
    };
    for (path, body, field) in [
        ("/v1/runs/r-7f3a51", with("seq", json!(1)), "run"),
        (RUN, with("seq", json!(u64::MAX)), "seq"),
        (RUN, with("state", json!("flying")), "state"),
        (RUN, with("items", json!([])), "items"),
        (
            RUN,
            with("checks", json!({"passed": 2, "total": 1})),
            "checks",
        ),
        (RUN, with("reason", json!("two\nlines")), "reason"),
        (
            RUN,
            with("machine", json!({"id": "alice-mac", "host": "alice-mac"})),
            "machine.id",
        ),
        (
            RUN,
            with("spending", json!({"time_ms": {"limit": 1}})),
            "spending.time_ms.taken",
        ),
        (
            RUN,
            with("spending", json!({"time_ms": {"taken": 1}})),
            "spending.cost_micros",
        ),
        (
            RUN,
            with(
                "story",
                json!({
                    "title": "", "why": "a".repeat(401), "changes": [], "checks": [],
                    "pull": "acme/widgets#7",
                }),
            ),
            "story",
        ),
        (
            RUN,
            with(
                "pipeline",
                json!({"name": "bug", "step": "reproduce", "number": 6, "of": 5}),
            ),
            "pipeline",
        ),
        (
            RUN,
            with(
                "sessions",
                json!({
                    "current": 2,
                    "list": [{
                        "number": 1, "program": "agent-one", "began_at": "2026-03-02T10:00:00Z",
                    }],
                }),
            ),
            "sessions",
        ),
        (
            RUN,
            with(
                "began",
                json!({"from": {"pull": {"pr": "#12", "way": "beside"}}}),
            ),
            "began",
        ),
        (RUN, with("drift", json!({"head": "main"})), "drift"),
    ] {
        let answer = world.put(&alice, path, body).await;
        assert_error(&answer, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
        assert_eq!(answer.body["error"]["details"]["field"], field);
    }
}

fn said(seq: u64, text: &str) -> Value {
    json!({
        "seq": seq,
        "at": "2026-03-02T10:00:00Z",
        "agent": null,
        "kind": "said",
        "text": {"start": text},
    })
}

fn steps(numbers: &[u64]) -> Value {
    let steps: Vec<Value> = numbers.iter().map(|&seq| said(seq, "Rounded it")).collect();
    json!({ "steps": steps })
}

/// The numbers of the steps a browser reads of the run.
async fn read(world: &World, browser: &Browser, query: &str) -> (StatusCode, Vec<u64>) {
    let path = format!("/ui/api/runs/r-0123456789ab/steps{query}");
    let answer = browser.script(world, Method::GET, &path, None).await;
    let steps = answer.body["steps"].as_array().cloned().unwrap_or_default();
    let numbers = steps.iter().map(|step| step["seq"].as_u64().unwrap());
    (answer.status, numbers.collect())
}

#[tokio::test]
async fn steps_are_taken_once_and_in_order_and_read_as_the_machine_told_them() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let item = world.item(&alice, None, "Round the bill").await;
    let path = format!("{RUN}/steps");
    let early = world.post(&alice, &path, steps(&[])).await;
    assert_error(&early, StatusCode::NOT_FOUND, "not_found");

    world
        .put(&alice, RUN, report(1, "implementing", item))
        .await;
    for (sent, after) in [(&[][..], 0), (&[1, 2], 2), (&[2, 3, 4], 4)] {
        let answer = world.post(&alice, &path, steps(sent)).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        assert_eq!(
            answer.body,
            json!({"after": after, "full": false}),
            "{sent:?}"
        );
    }
    let long = "a".repeat(16 * 1024);
    let many: Vec<Value> = (5..=54).map(|seq| said(seq, &long)).collect();
    let answer = world.post(&alice, &path, json!({ "steps": many })).await;
    assert_eq!(answer.body, json!({"after": 54, "full": false}));

    let browser = sign_in(&world, &alice).await;
    let ok = StatusCode::OK;
    assert_eq!(
        read(&world, &browser, "?before=4").await,
        (ok, vec![1, 2, 3])
    );
    assert_eq!(read(&world, &browser, "?after=53").await, (ok, vec![54]));

    let told = json!([
        {
            "seq": 55, "at": "2026-03-02T10:00:00Z", "agent": null, "session": 1,
            "kind": "answered", "call": "c-1", "failed": true, "exit": null,
            "refused": "can_allow", "output": {"start": "Not allowed"},
        },
        {
            "seq": 56, "at": "2026-03-02T10:00:00Z", "agent": null, "session": 2,
            "kind": "said", "text": {"start": "Not yet"},
            "review": {
                "decision": "revise",
                "findings": [
                    {"path": "src/bill.rs", "line": 7, "text": {"start": "Cents get lost"}},
                ],
                "left_out": 2,
            },
        },
    ]);
    let answer = world.post(&alice, &path, json!({ "steps": told })).await;
    assert_eq!(answer.body, json!({"after": 56, "full": false}));
    let last = "/ui/api/runs/r-0123456789ab/steps?after=54";
    let page = browser.script(&world, Method::GET, last, None).await;
    assert_eq!(page.body["steps"], told);
}

#[tokio::test]
async fn the_steps_of_a_helper_or_a_session_are_read_apart_and_every_page_names_the_helpers() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let item = world.item(&alice, None, "Round the bill").await;
    world
        .put(&alice, RUN, report(1, "implementing", item))
        .await;
    let step = |seq: u64, body: Value| {
        let mut step = json!({"seq": seq, "at": "2026-03-02T10:00:00Z", "agent": null});
        step.as_object_mut()
            .unwrap()
            .extend(body.as_object().unwrap().clone());
        step
    };
    let started = json!({
        "kind": "helper_started", "helper": "toolu_1", "call": null, "role": "Explore",
        "title": "Find the rounding", "task": {"start": "Find it"},
    });
    let looked = json!({"agent": "toolu_1", "kind": "said", "text": {"start": "Looking"}});
    let ended =
        json!({"kind": "helper_ended", "helper": "toolu_1", "state": "done", "summary": null});
    let sent = [
        step(1, started),
        step(2, looked),
        step(3, ended),
        said(4, "Found"),
    ];
    let path = format!("{RUN}/steps");
    let taken = world.post(&alice, &path, json!({ "steps": sent })).await;
    assert_eq!(
        taken.body,
        json!({"after": 4, "full": false}),
        "{}",
        taken.body
    );

    let browser = sign_in(&world, &alice).await;
    let ok = StatusCode::OK;
    assert_eq!(read(&world, &browser, "").await, (ok, vec![1, 3, 4]));
    let helpers = "/ui/api/runs/r-0123456789ab/steps?after=1&agent=toolu_1";
    let page = browser.script(&world, Method::GET, helpers, None).await;
    let told = json!({
        "helper": "toolu_1", "role": "Explore", "title": "Find the rounding", "end": "done",
    });
    assert_eq!(page.body["helpers"], json!([told]), "{}", page.body);
    assert_eq!(page.body["more"], false);

    let mut second = [
        step(
            5,
            json!({
                "kind": "helper_started", "helper": "toolu_2", "call": null, "role": "Explore",
                "title": "Find the tests", "task": {"start": "Find them"},
            }),
        ),
        said(6, "Rounded it"),
    ];
    for step in &mut second {
        step["session"] = json!(2);
    }
    world.post(&alice, &path, json!({ "steps": second })).await;
    let of_the_second = "/ui/api/runs/r-0123456789ab/steps?session=2";
    let page = browser
        .script(&world, Method::GET, of_the_second, None)
        .await;
    assert_eq!(page.body["steps"], json!(second));
    let told = json!({
        "helper": "toolu_2", "role": "Explore", "title": "Find the tests", "end": null,
    });
    assert_eq!(page.body["helpers"], json!([told]), "{}", page.body);
    assert_eq!(read(&world, &browser, "?session=3").await, (ok, vec![]));
}

#[tokio::test]
async fn a_page_nobody_can_name_is_refused_naming_the_field() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let browser = sign_in(&world, &alice).await;
    let too_high = i64::MAX.unsigned_abs() + 1;
    for (query, field) in [
        (format!("after={too_high}"), "after"),
        (format!("before={too_high}"), "before"),
        ("after=1&before=3".to_owned(), "after"),
        ("session=101".to_owned(), "session"),
    ] {
        let path = format!("/ui/api/runs/r-0123456789ab/steps?{query}");
        let answer = browser.script(&world, Method::GET, &path, None).await;
        assert_error(&answer, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
        assert_eq!(answer.body["error"]["details"]["field"], field, "{query}");
    }
}

#[tokio::test]
async fn every_run_of_an_item_is_in_its_window_however_many_there_were() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let item = world.item(&alice, None, "Round the bill").await;
    for run in 0..25 {
        let path = format!("/v1/runs/r-{run:012x}");
        world.put(&alice, &path, report(1, "failed", item)).await;
    }
    let browser = sign_in(&world, &alice).await;
    let path = format!("/ui/api/kanban/items/{item}");
    let window = browser.script(&world, Method::GET, &path, None).await;
    assert_eq!(window.body["runs"].as_array().unwrap().len(), 25);
}

#[tokio::test]
async fn a_runs_steps_do_not_exist_for_anybody_but_its_own_member() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    let item = world.item(&alice, None, "Round the bill").await;
    let path = format!("{RUN}/steps");
    let unknown = world.post(&alice, &path, steps(&[1])).await;
    world.put(&bob, RUN, report(1, "implementing", item)).await;
    world.post(&bob, &path, steps(&[1])).await;

    let admins = world.post(&alice, &path, steps(&[2])).await;
    assert_error(&admins, StatusCode::NOT_FOUND, "not_found");
    assert_eq!(
        admins.body["error"]["message"],
        unknown.body["error"]["message"]
    );
    let (alices, bobs) = (sign_in(&world, &alice).await, sign_in(&world, &bob).await);
    assert_eq!(
        read(&world, &alices, "").await,
        (StatusCode::NOT_FOUND, vec![])
    );
    assert_eq!(read(&world, &bobs, "").await, (StatusCode::OK, vec![1]));
}

#[tokio::test]
async fn steps_that_break_a_rule_are_refused_and_none_of_them_is_taken() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let item = world.item(&alice, None, "Round the bill").await;
    world
        .put(&alice, RUN, report(1, "implementing", item))
        .await;
    let path = format!("{RUN}/steps");
    let numbers: Vec<u64> = (1..=101).collect();
    let mut late = said(2, "Rounded it");
    late["at"] = json!("2300-01-01T00:00:00Z");
    let long = said(2, &"a".repeat(16 * 1024 + 1));
    let mut unknown = said(2, "Rounded it");
    unknown["kind"] = json!("danced");
    let after_a_good_one = |step| json!({"steps": [said(1, "Rounded it"), step]});
    for (body, code) in [
        (steps(&numbers), "invalid_request"),
        (after_a_good_one(late), "invalid_request"),
        (after_a_good_one(long), "invalid_json"),
        (after_a_good_one(unknown), "invalid_json"),
    ] {
        let answer = world.post(&alice, &path, body).await;
        assert!(answer.status.is_client_error(), "{}", answer.body);
        assert_eq!(answer.body["error"]["code"], code);
    }
    let taken = world.post(&alice, &path, steps(&[])).await;
    assert_eq!(taken.body["after"], 0);
}
