//! The list of the project's runs (`GET /ui/api/runs`) and what a member keeps of their own
//! (`PATCH /ui/api/runs/{run}`, `PUT /ui/api/runs/{run}/seen`), through the browser's door: every member
//! reads the name of a run, the member who runs it alone reads and changes the rest.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use yw_domain::member::Role;

use crate::support::{Answer, Person, World, assert_error};
use crate::ui_support::{Browser, sign_in};

const LIST: &str = "/ui/api/runs";
const ASKS: &str = "r-00000000a5c5";
const WORKS: &str = "r-000000003035";

/// Alice's run `ASKS` waits for her answer, and bob's run `WORKS` is at work on another item; both have a
/// browser.
struct Desk {
    world: World,
    /// Who runs `ASKS`.
    owner: Person,
    alice: Browser,
    bob: Browser,
    item: u64,
}

impl Desk {
    async fn new() -> Self {
        let world = World::new().await;
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        let refund = world
            .item(&alice, Some("gh:acme/widgets#42"), "Refund rounding")
            .await;
        let search = world.item(&alice, None, "Search by colour").await;
        report(
            &world,
            &alice,
            ASKS,
            "waiting_for_answer",
            &[refund, search],
        )
        .await;
        report(&world, &bob, WORKS, "implementing", &[search]).await;
        Self {
            alice: sign_in(&world, &alice).await,
            bob: sign_in(&world, &bob).await,
            item: refund,
            owner: alice,
            world,
        }
    }

    async fn read(&self, browser: &Browser, path: &str) -> Value {
        let read = browser.script(&self.world, Method::GET, path, None).await;
        assert_eq!(read.status, StatusCode::OK, "{}", read.body);
        read.body
    }

    async fn change(&self, browser: &Browser, run: &str, body: Value) -> Answer {
        let path = format!("{LIST}/{run}");
        browser
            .script(&self.world, Method::PATCH, &path, Some(body))
            .await
    }

    async fn see(&self, browser: &Browser, run: &str, body: Value) -> Answer {
        let path = format!("{LIST}/{run}/seen");
        browser
            .script(&self.world, Method::PUT, &path, Some(body))
            .await
    }

    /// The run in the window of its item, as `browser` reads it.
    async fn in_the_window(&self, browser: &Browser) -> Value {
        let path = format!("/ui/api/kanban/items/{}", self.item);
        self.read(browser, &path).await["runs"][0].clone()
    }
}

/// The sessions of a run that had two.
fn two_sessions() -> Value {
    let session = |number| json!({"number": number, "program": "some-agent", "began_at": "2026-03-02T10:00:00Z"});
    json!({"current": 2, "list": [session(1), session(2)]})
}

async fn report(world: &World, who: &Person, run: &str, state: &str, items: &[u64]) {
    report_of(world, who, run, (4, state), items, two_sessions()).await;
}

/// Reports that the run came to this state, in its report of this number, and had these sessions.
async fn report_of(
    world: &World,
    who: &Person,
    run: &str,
    (seq, state): (u64, &str),
    items: &[u64],
    sessions: Value,
) {
    let items: Vec<Value> = items.iter().map(|item| json!({ "item": item })).collect();
    let report = json!({
        "seq": seq, "items": items, "state": state, "round": 1, "sessions": sessions,
        "reason": "It asks which way to round",
        "machine": {"id": "00000000000000000000000000000a11", "host": "alice-mac"},
    });
    let kept = world.put(who, &format!("/v1/runs/{run}"), report).await;
    assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);
}

#[tokio::test]
async fn everybody_reads_the_name_of_a_run_and_its_member_alone_what_else_they_keep_of_it() {
    let desk = Desk::new().await;
    let kept = json!({
        "name": " Half up ", "session_names": {"2": " Another try "}, "note": "Ask about the fee.",
        "pinned": true,
    });
    let changed = desk.change(&desk.alice, ASKS, kept).await;
    assert_eq!((changed.status, changed.body), (StatusCode::OK, json!({})));

    let alices = desk.read(&desk.alice, "/ui/api/runs?whose=all").await;
    assert_eq!(alices["new"], 1);
    assert_eq!(alices["writable"], true);
    let runs = alices["runs"].as_array().unwrap();
    let named: Vec<&Value> = runs.iter().map(|run| &run["run"]).collect();
    assert_eq!(named, [ASKS, WORKS], "the pinned one is first");
    let own = &runs[0];
    assert_eq!(own["name"], "Half up");
    assert_eq!(own["holder"]["handle"], "alice");
    assert_eq!(own["state"], "waiting_for_answer");
    assert_eq!(own["item"]["ticket"]["label"], "widgets#42");
    assert_eq!(own["item"]["title"], "Refund rounding");
    assert_eq!(own["more_items"], 1);
    let marks = json!({"turned": 4, "new": true, "pinned": true, "archived": false});
    assert_eq!((&own["mine"], &own["marks"]), (&json!(true), &marks));
    let window = desk.in_the_window(&desk.alice).await;
    assert_eq!(
        (&window["name"], &window["marks"]),
        (&json!("Half up"), &marks)
    );
    assert_eq!(window["note"], "Ask about the fee.");
    assert_eq!(window["session_names"], json!({"2": "Another try"}));

    let bobs = desk.read(&desk.bob, "/ui/api/runs?whose=all&q=half").await;
    assert_eq!(bobs["new"], 0);
    let seen = &bobs["runs"][0];
    assert_eq!(
        (&seen["run"], &seen["name"]),
        (&json!(ASKS), &json!("Half up"))
    );
    assert_eq!(
        (&seen["mine"], &seen["marks"]),
        (&json!(false), &Value::Null)
    );
    let window = desk.in_the_window(&desk.bob).await;
    assert_eq!(window["name"], "Half up");
    assert_eq!(
        (&window["marks"], &window["note"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(window["session_names"], Value::Null);
    for told in [bobs.to_string(), window.to_string()] {
        assert!(!told.contains("Ask about the fee"), "{told}");
        assert!(!told.contains("Another try"), "{told}");
        assert!(!told.contains("alice-mac"), "{told}");
        assert!(!told.contains("which way to round"), "{told}");
    }
}

#[tokio::test]
async fn the_runs_of_one_machine_are_listed_for_its_member_alone() {
    const ON_THE_LAPTOP: &str = "r-00000000001a";
    const LAPTOP: &str = "00000000000000000000000000000b22";
    let desk = Desk::new().await;
    let report = json!({
        "seq": 1, "items": [{"item": desk.item}], "state": "implementing", "round": 1,
        "machine": {"id": LAPTOP, "host": "alice-air"},
    });
    let path = format!("/v1/runs/{ON_THE_LAPTOP}");
    let kept = desk.world.put(&desk.owner, &path, report).await;
    assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);

    let on = |machine: &str| format!("{LIST}?whose=all&machine={machine}");
    let alices = desk.read(&desk.alice, &on(LAPTOP)).await;
    let runs = alices["runs"].as_array().unwrap();
    let keys: Vec<&Value> = runs.iter().map(|run| &run["run"]).collect();
    assert_eq!(keys, [ON_THE_LAPTOP]);
    assert_eq!(
        alices["machine"],
        json!({"id": LAPTOP, "host": "alice-air"})
    );

    let bobs = desk.read(&desk.bob, &on(LAPTOP)).await;
    assert_eq!(
        (&bobs["runs"], &bobs["machine"]),
        (&json!([]), &Value::Null)
    );
    for unknown in ["00000000000000000000000000000c33", "alice-air"] {
        assert_eq!(desk.read(&desk.bob, &on(unknown)).await, bobs, "{unknown}");
    }
}

#[tokio::test]
async fn a_run_that_its_member_saw_is_new_no_more_and_an_empty_name_takes_theirs_away() {
    let desk = Desk::new().await;
    let named = json!({
        "name": "Half up", "session_names": {"1": "First try", "2": "Another try"}, "note": "Ask.",
    });
    desk.change(&desk.alice, ASKS, named).await;
    let seen = desk.see(&desk.alice, ASKS, json!({"turned": 4})).await;
    assert_eq!((seen.status, seen.body), (StatusCode::OK, json!({})));
    let emptied = json!({"name": "", "session_names": {"2": " "}, "note": " "});
    desk.change(&desk.alice, ASKS, emptied).await;
    let list = desk.read(&desk.alice, LIST).await;
    assert_eq!(list["new"], 0);
    assert_eq!(list["runs"][0]["marks"]["new"], false);
    assert_eq!(list["runs"][0]["name"], Value::Null);
    let window = desk.in_the_window(&desk.alice).await;
    assert_eq!(window["note"], Value::Null);
    assert_eq!(window["session_names"], json!({"1": "First try"}));
}

#[tokio::test]
async fn the_name_of_a_session_shows_again_once_the_machine_tells_of_its_sessions_again() {
    let desk = Desk::new().await;
    let named = json!({"session_names": {"2": "Another try"}});
    desk.change(&desk.alice, ASKS, named).await;
    for (seq, sessions, shown) in [
        (5, Value::Null, Value::Null),
        (6, two_sessions(), json!({"2": "Another try"})),
    ] {
        let came_to = (seq, "waiting_for_answer");
        report_of(
            &desk.world,
            &desk.owner,
            ASKS,
            came_to,
            &[desk.item],
            sessions,
        )
        .await;
        let window = desk.in_the_window(&desk.alice).await;
        assert_eq!(window["session_names"], shown, "{seq}");
    }
}

#[tokio::test]
async fn the_list_is_asked_for_by_whose_runs_how_they_stand_and_how_many() {
    let desk = Desk::new().await;
    for (query, runs, more) in [
        ("", vec![ASKS], false),
        ("?whose=mine&show=works", vec![], false),
        ("?whose=all&sort=name", vec![ASKS, WORKS], false),
        ("?whose=all&show=works", vec![WORKS], false),
        ("?whose=all&show=waits", vec![ASKS], false),
        ("?whose=all&show=over", vec![], false),
        ("?show=archived", vec![], false),
        (
            "?whose=all&sort=started&q=%23%34%32&limit=1",
            vec![ASKS],
            false,
        ),
        ("?whose=all&q=colour&limit=1&sort=name", vec![ASKS], true),
        ("?q=%20", vec![ASKS], false),
    ] {
        let list = desk.read(&desk.alice, &format!("{LIST}{query}")).await;
        let named: Vec<&Value> = (list["runs"].as_array().unwrap().iter())
            .map(|run| &run["run"])
            .collect();
        assert_eq!(named, runs, "{query}");
        assert_eq!(list["more"], more, "{query}");
    }
}

#[tokio::test]
async fn a_change_that_breaks_a_rule_is_refused_and_one_of_anothers_run_finds_none() {
    let desk = Desk::new().await;
    let alice = &desk.alice;
    let invalid = StatusCode::UNPROCESSABLE_ENTITY;
    for (body, field) in [
        (json!({"name": "a".repeat(81)}), "name"),
        (json!({"note": "a\u{7}b"}), "note"),
        (
            json!({"session_names": {"2": "a".repeat(81)}}),
            "session_names",
        ),
        (json!({"session_names": {"0": "None"}}), "session_names"),
    ] {
        let refused = desk.change(alice, ASKS, body).await;
        assert_error(&refused, invalid, "invalid_request");
        assert_eq!(refused.body["error"]["details"]["field"], field);
    }
    let unknown = desk.change(alice, ASKS, json!({"colour": "red"})).await;
    assert_error(&unknown, StatusCode::BAD_REQUEST, "invalid_json");
    let unnumbered = desk.see(alice, ASKS, json!({})).await;
    assert_error(&unnumbered, invalid, "invalid_request");
    for (query, field) in [
        ("whose=bob", "whose"),
        ("show=lost", "show"),
        ("sort=size", "sort"),
        ("limit=0", "limit"),
        ("limit=501", "limit"),
        (&format!("q={}", "a".repeat(201)), "q"),
    ] {
        let path = format!("{LIST}?{query}");
        let refused = alice.script(&desk.world, Method::GET, &path, None).await;
        assert_error(&refused, invalid, "invalid_request");
        assert_eq!(refused.body["error"]["details"]["field"], field);
    }
    let goes_on = desk.change(alice, ASKS, json!({"archived": true})).await;
    assert_error(&goes_on, StatusCode::CONFLICT, "run_not_over");
    let lost = json!({"session_names": {"3": "Lost"}});
    let lost = desk.change(alice, ASKS, lost).await;
    assert_error(&lost, StatusCode::CONFLICT, "run_session_unknown");
    let named = desk.change(alice, WORKS, json!({"name": "Mine"})).await;
    let seen = desk.see(alice, WORKS, json!({"turned": 4})).await;
    for refused in [named, seen] {
        assert_error(&refused, StatusCode::NOT_FOUND, "not_found");
    }
}
