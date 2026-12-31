//! The board (`/ui/kanban`) and the browser's door to the API (`/ui/api`) through the real router:
//! who the door lets in and what a change must carry, a person's work on an item from its creation
//! to QA done from the browser and read back from the board, and what an item's window reads.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use time::Duration;

use yw_domain::member::Role;
use yw_domain::run::{RunKey, answered_hold_key};
use yw_server::http::BODY_LIMIT;
use yw_server::ui::{FORM_TOKEN_HEADER, LANGUAGE_COOKIE, LANGUAGE_HEADER, PAGE_MEMBER_HEADER};

use crate::support::{Answer, PEER, Person, World, assert_error, request};
use crate::ui_support::{Browser, claim, sign_in};

const BOARD: &str = "/ui/api/kanban";

/// alice (admin) and bob, each with a browser, in a project with an area and names for the fields.
struct Desk {
    world: World,
    alice: Person,
    bob: Person,
    browser: Browser,
}

impl Desk {
    async fn new() -> Self {
        let world = World::new().await;
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        world
            .settings(
                &alice,
                json!({
                    "repos": [{
                        "id": "api",
                        "remote": "https://github.com/acme/widgets",
                        "areas": [
                            {"name": "billing", "paths": ["src/billing/**"]},
                            {"name": "search", "paths": ["src/search/**"]}
                        ]
                    }],
                    "lists": {
                        "modules": ["invoices"],
                        "environments": ["staging"],
                        "work_types": ["code"]
                    }
                }),
            )
            .await;
        let browser = sign_in(&world, &alice).await;
        Self {
            world,
            alice,
            bob,
            browser,
        }
    }

    /// Sends a change from alice's browser and answers its body.
    async fn change(&self, method: Method, path: &str, body: Option<Value>) -> Value {
        let answer = self.browser.script(&self.world, method, path, body).await;
        assert!(answer.status.is_success(), "{path}: {}", answer.body);
        answer.body
    }

    /// The board as alice's browser reads it.
    async fn board(&self) -> Value {
        let answer = self
            .browser
            .script(&self.world, Method::GET, BOARD, None)
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.body
    }

    /// The card of `item` on the board.
    async fn card(&self, item: u64) -> Value {
        card(&self.board().await, item)
            .unwrap_or_else(|| panic!("no card of {item}"))
            .clone()
    }
}

fn card(board: &Value, item: u64) -> Option<&Value> {
    board["cards"]
        .as_array()
        .unwrap()
        .iter()
        .find(|card| card["id"] == item)
}

#[tokio::test]
async fn the_door_opens_for_a_live_session_alone_and_a_change_must_carry_its_form_token() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let item = world.item(&desk.alice, None, "Refund rounding").await;
    let notes = format!("/ui/api/items/{item}/notes");
    let note = || Some(json!({"text": "Half up."}));

    let bearer = request(Method::GET, BOARD, Some(&desk.alice.token), None);
    let bearer = world.send(bearer, PEER).await;
    assert_error(&bearer, StatusCode::UNAUTHORIZED, "unauthorized");

    let bobs = sign_in(world, &desk.bob).await;
    for token in [None, Some(bobs.token.as_str())] {
        let refused = desk
            .browser
            .script_as(world, Method::POST, &notes, note(), token)
            .await;
        assert_error(&refused, StatusCode::FORBIDDEN, "form_expired");
    }
    let read = desk
        .browser
        .script_as(world, Method::GET, BOARD, None, None)
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);

    let made = bobs.script(world, Method::POST, &notes, note()).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let window = format!("/ui/api/kanban/items/{item}");
    let shown = desk.change(Method::GET, &window, None).await;
    let written: Vec<_> = shown["page"]["notes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|note| note["author"]["handle"].clone())
        .collect();
    assert_eq!(written, ["bob"]);

    desk.browser
        .post(world, "/ui/logout", &[("csrf", &desk.browser.token)])
        .await;
    let ended: Answer = desk.browser.script(world, Method::GET, BOARD, None).await;
    assert_error(&ended, StatusCode::UNAUTHORIZED, "unauthorized");
}

#[tokio::test]
async fn the_window_of_an_item_says_what_its_reader_may_do_with_each_note_and_whether_they_follow()
{
    let desk = Desk::new().await;
    let world = &desk.world;
    let item = world.item(&desk.bob, None, "Refund rounding").await;
    let window = format!("/ui/api/kanban/items/{item}");
    let shown = desk.change(Method::GET, &window, None).await;
    assert_eq!(shown["following"], false);

    let at = |rest: &str| format!("/ui/api/items/{item}{rest}");
    let theirs = world
        .post(
            &desk.bob,
            &format!("/v1/items/{item}/notes"),
            json!({"text": "Half up."}),
        )
        .await;
    let theirs = at(&format!("/notes/{}", theirs.body["note"]["id"]));
    let mine = Some(json!({"text": "Which way?"}));
    let mine = desk.change(Method::POST, &at("/notes"), mine).await;
    let mine = at(&format!("/notes/{}", mine["note"]["id"]));
    let clearer = Some(json!({"text": "Up or even?", "only_from": "Which way?"}));
    desk.change(Method::PATCH, &mine, clearer).await;
    let agree = format!("{theirs}/reactions/agree");
    desk.change(Method::PUT, &agree, None).await;

    let shown = desk.change(Method::GET, &window, None).await;
    assert_eq!(shown["following"], true, "who writes on an item follows it");
    let notes = &shown["page"]["notes"];
    assert_eq!(notes[0]["text"]["pieces"][0]["text"], "Up or even?");
    assert_eq!(notes[0]["may_change"], true);
    assert!(notes[0]["edited"].is_object(), "{notes}");
    assert_eq!(notes[1]["may_change"], false);
    assert_eq!(notes[1]["edited"], Value::Null);
    let given = |note: &Value| -> Vec<(String, usize, bool)> {
        let reactions = note["reactions"].as_array().unwrap().iter();
        reactions
            .map(|reaction| {
                (
                    reaction["reaction"].as_str().unwrap().to_owned(),
                    reaction["by"].as_array().unwrap().len(),
                    reaction["mine"].as_bool().unwrap(),
                )
            })
            .collect()
    };
    let offered = |agreed: usize| {
        [
            ("agree".to_owned(), agreed, agreed > 0),
            ("done".to_owned(), 0, false),
            ("looking".to_owned(), 0, false),
            ("thanks".to_owned(), 0, false),
        ]
    };
    assert_eq!(given(&notes[1]), offered(1));
    assert_eq!(given(&notes[0]), offered(0));

    desk.change(Method::DELETE, &agree, None).await;
    desk.change(Method::DELETE, &mine, None).await;
    desk.change(Method::DELETE, &at("/follow"), None).await;
    let shown = desk.change(Method::GET, &window, None).await;
    assert_eq!(shown["following"], false);
    let notes = shown["page"]["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(given(&notes[0]), offered(0));
    desk.change(Method::PUT, &at("/follow"), None).await;
}

#[tokio::test]
async fn an_item_is_worked_on_from_the_browser_from_its_creation_to_qa() {
    let desk = Desk::new().await;
    let made = desk
        .change(
            Method::POST,
            "/ui/api/items",
            Some(json!({"title": "Refund rounding", "priority": 2, "repo": "api"})),
        )
        .await;
    let item = made["item"]["id"].as_u64().unwrap();
    let at = |rest: &str| format!("/ui/api/items/{item}{rest}");
    assert_eq!(desk.card(item).await["column"], "ready");

    desk.change(
        Method::PATCH,
        &at(""),
        Some(json!({"title": "Refunds round down", "module": "invoices", "reason": "clearer"})),
    )
    .await;
    let other = desk.world.item(&desk.alice, None, "Search is slow").await;
    desk.change(
        Method::POST,
        &at("/move"),
        Some(json!({"after": other, "reason": "search first"})),
    )
    .await;
    let board = desk.board().await;
    let order: Vec<_> = board["cards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|card| {
            (
                card["id"].as_u64().unwrap(),
                card["title"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        order,
        [(other, "Search is slow"), (item, "Refunds round down")]
    );

    let held = desk
        .change(
            Method::POST,
            &at("/holds"),
            Some(json!({"until": {"kind": "needs_person"}, "text": "Which rounding?"})),
        )
        .await;
    let waiting = desk.card(item).await;
    assert_eq!(waiting["column"], "waiting");
    let hold = &waiting["reasons"][0]["hold"];
    assert_eq!(hold["id"], held["hold"]["id"]);
    assert_eq!(hold["text"]["pieces"][0]["text"], "Which rounding?");
    desk.change(
        Method::DELETE,
        &at(&format!("/holds/{}?reason=down", hold["id"])),
        None,
    )
    .await;

    desk.change(
        Method::POST,
        &at("/claim"),
        Some(json!({"areas": ["api:billing"]})),
    )
    .await;
    let working = desk.card(item).await;
    assert_eq!(working["column"], "working");
    assert_eq!(working["claim"]["holder"]["handle"], "alice");
    assert_eq!(working["claim"]["mine"], true);
    assert_eq!(working["areas"][0]["full"], "api:billing");

    let stage = |to: &str| Some(json!({"stage": to, "reason": "checked"}));
    desk.change(Method::POST, &at("/stage"), stage("ready_for_qa"))
        .await;
    assert_eq!(desk.card(item).await["column"], "qa");
    desk.change(Method::POST, &at("/stage"), stage("claimed"))
        .await;
    desk.change(Method::POST, &at("/release"), Some(json!({})))
        .await;
    assert_eq!(desk.card(item).await["column"], "ready");

    desk.change(
        Method::POST,
        &at("/drop"),
        Some(json!({"reason": "not needed"})),
    )
    .await;
    let board = desk.board().await;
    assert!(card(&board, item).is_none(), "{board}");
    assert!(card(&board, other).is_some(), "{board}");
}

#[tokio::test]
async fn the_board_tells_the_viewers_work_from_another_members_and_what_was_completed_lately() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let bobs = world.item(&desk.alice, None, "Search is slow").await;
    let done = world.item(&desk.alice, None, "Refund rounding").await;
    let session = world.session(&desk.bob, "laptop").await;
    claim(world, &desk.bob, session, bobs, json!([])).await;
    claim(world, &desk.bob, session, done, json!([])).await;
    let ended = world
        .post(&desk.bob, &format!("/v1/items/{done}/done"), json!({}))
        .await;
    assert_eq!(ended.status, StatusCode::OK, "{}", ended.body);
    let free = world.item(&desk.alice, None, "Export totals").await;
    let first = Some(json!({"top": true, "reason": "before the release"}));
    let to_the_top = format!("/ui/api/items/{free}/move");
    desk.change(Method::POST, &to_the_top, first).await;

    let board = desk.board().await;
    let place = |item| card(&board, item).unwrap()["place"].as_u64().unwrap();
    assert!(
        place(free) < place(bobs),
        "a card has its place in the queue also while somebody holds it: {board}"
    );
    assert_eq!(board["me"], "alice");
    assert_eq!(board["writable"], true);
    assert_eq!(board["forms"]["modules"], json!(["invoices"]));
    assert_eq!(
        board["forms"]["areas"],
        json!(["api:billing", "api:search"])
    );
    let working = card(&board, bobs).unwrap();
    assert_eq!(working["claim"]["holder"]["handle"], "bob");
    assert_eq!(working["claim"]["mine"], false);
    let history = card(&board, done).unwrap();
    assert_eq!(history["column"], "history");
    assert_eq!(history["done"]["by"]["handle"], "bob");
}

#[tokio::test]
async fn the_cards_a_window_and_the_page_of_an_item_name_its_labels_and_the_board_their_colours() {
    let desk = Desk::new().await;
    let world = &desk.world;
    for (name, colour) in [("ui", "teal"), ("bug", "red"), ("docs", "blue")] {
        let label = json!({"name": name, "colour": colour});
        desk.change(Method::PUT, "/ui/api/labels", Some(label))
            .await;
    }
    let free = json!({"title": "Export totals", "labels": ["ui", "bug"]});
    let free = desk.change(Method::POST, "/ui/api/items", Some(free)).await;
    let free = free["item"]["id"].as_u64().unwrap();
    let held = world.item(&desk.alice, None, "Search is slow").await;
    let session = world.session(&desk.bob, "laptop").await;
    claim(world, &desk.bob, session, held, json!([])).await;
    let docs = json!({"add_labels": ["docs"], "reason": "the guide says otherwise"});
    let path = format!("/ui/api/items/{held}");
    desk.change(Method::PATCH, &path, Some(docs)).await;

    let board = desk.board().await;
    assert_eq!(
        board["forms"]["labels"],
        json!([
            {"name": "bug", "colour": "red", "items": 1},
            {"name": "docs", "colour": "blue", "items": 1},
            {"name": "ui", "colour": "teal", "items": 1},
        ])
    );
    let labels = |item| card(&board, item).unwrap()["labels"].clone();
    assert_eq!(labels(free), json!(["bug", "ui"]));
    assert_eq!(labels(held), json!(["docs"]));
    let window = format!("/ui/api/kanban/items/{free}");
    let window = desk.change(Method::GET, &window, None).await;
    assert_eq!(
        window["page"]["labels"],
        json!([{"name": "bug", "colour": "red"}, {"name": "ui", "colour": "teal"}])
    );
    let page = desk.browser.get(world, &format!("/ui/items/{free}")).await;
    assert!(
        page.text.contains(
            r#"<dt>Labels</dt><dd><span class="lbl lc-red">bug</span><span class="lbl lc-teal">ui</span></dd>"#
        ),
        "{}",
        page.text
    );
}

#[tokio::test]
async fn a_teammates_run_moves_the_card_and_what_only_they_may_read_of_it_is_told_to_them_alone() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let item = world.item(&desk.alice, None, "Round the bill").await;
    let session = world.session(&desk.bob, "laptop").await;
    let claimed = world
        .post(
            &desk.bob,
            &format!("/v1/items/{item}/claim"),
            json!({"session_id": session, "areas": []}),
        )
        .await;
    let run = "r-0123456789ab";
    let machine = json!({"id": "00000000000000000000000000000b0b", "host": "bob-mac"});
    let spending = json!({
        "time_ms": {"taken": 60_000, "partial": false, "limit": 7_200_000},
        "cost_micros": {"taken": 1_420_000, "partial": true},
        "tokens": {"taken": 12, "partial": false},
        "fixes": {"taken": 1, "partial": false, "limit": 3},
    });
    let sessions = json!({
        "current": 2,
        "list": [
            {"number": 1, "program": "agent-one", "began_at": "2026-03-02T10:00:00Z"},
            {
                "number": 2, "agents": "fast", "program": "agent-one", "model": "north-2",
                "effort": "high", "began_at": "2026-03-02T11:00:00Z",
                "context": {"used": 410_000, "window": 1_000_000}, "shortened": 1,
            },
        ],
        "turns": [
            {
                "number": 1, "session": 1, "at": "2026-03-02T10:30:00Z", "files": "others_came_in",
                "left_talk": true,
            },
            {"number": 2, "session": 2, "at": "2026-03-02T11:30:00Z", "files": "can"},
        ],
        "returns": [
            {
                "number": 1, "at": "2026-03-02T11:00:00Z", "to": {"turn": 1}, "files": false,
                "files_before": "can",
            },
        ],
    });
    let began = json!({"base": "release/2", "profile": "quick", "from": {
        "pull": {"pr": "acme/widgets#12", "way": "beside"},
    }});
    let drift = json!({"target": "release/3", "head": "b".repeat(40), "unpublished": true, "goes_back": true, "without_files": true});
    let (bob, claimed_at) = (&desk.bob, &claimed.body["claim"]["claimed_at"]);
    let report = |seq: u64, state: &'static str, reason: Value| {
        let body = json!({
            "seq": seq,
            "items": [{"item": item, "claimed_at": claimed_at}],
            "state": state,
            "held_up": !reason.is_null(),
            "round": 2,
            "checks": {"passed": 4, "total": 5},
            "reason": reason,
            "machine": machine,
            "spending": spending,
            "sessions": sessions,
            "began": began,
            "drift": drift,
        });
        async move {
            let path = format!("/v1/runs/{run}");
            let answer = world.put(bob, &path, body).await;
            assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        }
    };
    report(1, "checking", Value::Null).await;
    let checked = desk.card(item).await;
    assert_eq!(checked["column"], "checks");
    assert_eq!(
        checked["run"],
        json!({
            "run": run,
            "state": "checking",
            "held_up": false,
            "round": 2,
            "checks": {"passed": 4, "total": 5},
            "changed": null,
            "machine": null,
            "pipeline": null,
            "started": checked["run"]["started"],
        })
    );
    let started = &checked["run"]["started"]["iso"];
    assert!(started.is_string(), "{checked}");

    report(2, "implementing", json!("The disk is full")).await;
    let stopped = desk.card(item).await;
    assert_eq!(stopped["column"], "needs_you");
    assert_eq!(stopped["run"].get("reason"), None, "{stopped}");
    let window = format!("{BOARD}/items/{item}");
    let bobs = sign_in(world, &desk.bob).await;
    let board = bobs.script(world, Method::GET, BOARD, None).await;
    let theirs = card(&board.body, item).unwrap();
    assert_eq!(theirs["run"]["machine"], machine, "{theirs}");
    for (browser, mine, reason, steps, works_on, took, talked_in, begun_with, apart) in [
        (
            &desk.browser,
            false,
            Value::Null,
            Value::Null,
            &Value::Null,
            &Value::Null,
            &Value::Null,
            &Value::Null,
            &Value::Null,
        ),
        (
            &bobs,
            true,
            json!("The disk is full"),
            json!("none"),
            &machine,
            &spending,
            &sessions,
            &began,
            &drift,
        ),
    ] {
        let read = browser.script(world, Method::GET, &window, None).await;
        let shown = &read.body["runs"][0];
        assert_eq!(shown["holder"]["handle"], "bob", "{}", read.body);
        assert_eq!((&shown["mine"], &shown["reason"]), (&json!(mine), &reason));
        assert_eq!(shown["steps"], steps, "what is kept of it is theirs alone");
        assert_eq!((&shown["machine"], &shown["spending"]), (works_on, took));
        assert_eq!(&shown["sessions"], talked_in);
        assert_eq!((&shown["began"], &shown["drift"]), (begun_with, apart));
        let is_told = read.body.to_string().contains("release/2");
        assert_eq!(is_told, mine, "{}", read.body);
        assert_eq!(shown["state"], "implementing");
    }
}

#[tokio::test]
async fn a_teammates_story_is_read_in_the_window_only_when_it_is_shared() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let item = world.item(&desk.alice, None, "Round the bill").await;
    let bobs = sign_in(world, &desk.bob).await;
    let window = format!("{BOARD}/items/{item}");
    let pull = json!({
        "label": "widgets#7",
        "title": "acme/widgets#7",
        "main": {"href": "https://github.com/acme/widgets/pull/7", "outside": true},
        "out": null,
    });
    let kept_back = json!({
        "title": "Round the bill", "why": "Cents get lost.", "changes": ["The sum is exact."],
        "checks": ["tests"], "pull": "acme/widgets#7", "shared": false,
    });
    let without_a_why = json!({
        "title": "", "changes": ["The sum is exact."], "checks": ["1", "2", "3", "4", "5", "6"],
        "more_checks": 2, "pull": "acme/widgets#7", "shared": true,
    });
    let shown = |story: &Value, filled: Value| {
        let mut shown = story.clone();
        shown["pull"] = pull.clone();
        shown
            .as_object_mut()
            .unwrap()
            .extend(filled.as_object().unwrap().clone());
        shown
    };
    let bob_reads = shown(&kept_back, json!({"more_checks": 0}));
    let all_read = shown(&without_a_why, json!({"why": null}));
    for (seq, story, alice_reads, bob_reads) in [
        (1, Value::Null, &Value::Null, &Value::Null),
        (2, kept_back, &Value::Null, &bob_reads),
        (3, without_a_why, &all_read, &all_read),
    ] {
        let report = json!({
            "seq": seq,
            "items": [{"item": item, "claimed_at": null}],
            "state": "waiting_for_person",
            "round": 1,
            "story": story,
        });
        let taken = world
            .put(&desk.bob, "/v1/runs/r-0123456789ab", report)
            .await;
        assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
        for (browser, reads) in [(&desk.browser, alice_reads), (&bobs, bob_reads)] {
            let read = browser.script(world, Method::GET, &window, None).await;
            let run = &read.body["runs"][0];
            assert_eq!(run.get("story"), Some(reads), "report {seq}: {run}");
        }
    }
}

#[tokio::test]
async fn every_member_reads_on_the_board_and_in_the_window_where_a_run_stands_in_its_pipeline() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let item = world.item(&desk.alice, None, "Round the bill").await;
    let window = format!("{BOARD}/items/{item}");
    let place = json!({"name": "bug", "step": "reproduce", "number": 1, "of": 5});
    for (seq, place) in [(1, Value::Null), (2, place)] {
        let report = json!({
            "seq": seq, "items": [{"item": item}], "state": "preparing", "round": 1,
            "pipeline": place,
        });
        let taken = world
            .put(&desk.bob, "/v1/runs/r-0123456789ab", report)
            .await;
        assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
        let card = desk.card(item).await;
        assert_eq!(card["run"].get("pipeline"), Some(&place), "{card}");
        let read = desk.browser.script(world, Method::GET, &window, None).await;
        let run = &read.body["runs"][0];
        assert_eq!(run.get("pipeline"), Some(&place), "{run}");
    }
}

#[tokio::test]
async fn a_run_being_made_ready_is_on_the_card_of_its_item_before_there_is_a_claim() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let item = world.item(&desk.alice, None, "Round the bill").await;
    let run = "r-0123456789ab";
    let machine = json!({"id": "00000000000000000000000000000b0b", "host": "bob-mac"});
    let report = json!({
        "seq": 1, "items": [{"item": item}], "state": "preparing", "round": 1, "machine": machine,
    });
    let path = format!("/v1/runs/{run}");
    let told = world.put(&desk.bob, &path, report).await;
    assert_eq!(told.status, StatusCode::OK, "{}", told.body);

    let bobs = sign_in(world, &desk.bob).await;
    for (browser, mine, works_on) in [
        (&desk.browser, false, &Value::Null),
        (&bobs, true, &machine),
    ] {
        let board = browser.script(world, Method::GET, BOARD, None).await;
        let card = card(&board.body, item).unwrap();
        assert_eq!(
            (&card["column"], &card["claim"]),
            (&json!("ready"), &Value::Null)
        );
        let shown = &card["run"];
        let holder = &shown["holder"];
        assert_eq!(holder["handle"], "bob", "{card}");
        assert_eq!(
            shown,
            &json!({
                "run": run,
                "state": "preparing",
                "held_up": false,
                "round": 1,
                "checks": null,
                "changed": null,
                "machine": works_on,
                "pipeline": null,
                "holder": holder,
                "mine": mine,
                "started": shown["started"],
            })
        );
    }
}

#[tokio::test]
async fn an_item_a_run_answered_stands_before_its_person_until_they_lift_the_runs_hold() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let item = world.item(&desk.alice, None, "Why is the bill slow?").await;
    let run = "r-0123456789ab";
    let report = json!({
        "seq": 1, "items": [{"item": item}], "state": "answered", "round": 1,
    });
    let path = format!("/v1/runs/{run}");
    let told = world.put(&desk.bob, &path, report).await;
    assert_eq!(told.status, StatusCode::OK, "{}", told.body);
    let key = answered_hold_key(&RunKey::parse(run).unwrap());
    let hold = json!({
        "text": "Read its note", "until": {"kind": "needs_person"}, "key": key.as_str(),
    });
    let holds = format!("/v1/items/{item}/holds");
    let held = world.post(&desk.bob, &holds, hold).await;
    assert_eq!(held.status, StatusCode::CREATED, "{}", held.body);

    let answered = desk.card(item).await;
    assert_eq!(answered["column"], "needs_you", "{answered}");
    let shown = &answered["run"];
    assert_eq!(
        (&shown["run"], &shown["state"]),
        (&json!(run), &json!("answered"))
    );
    assert_eq!(shown["holder"]["handle"], "bob");
    let hold = &answered["reasons"][0]["hold"]["id"];
    assert_eq!(hold, &held.body["hold"]["id"], "{answered}");

    let lift = format!("/ui/api/items/{item}/holds/{hold}?reason=read");
    desk.change(Method::DELETE, &lift, None).await;
    let lifted = desk.card(item).await;
    assert_eq!(
        (&lifted["column"], &lifted["run"]),
        (&json!("ready"), &Value::Null)
    );
}

#[tokio::test]
async fn a_card_and_a_window_say_what_the_last_check_came_to_and_the_history_keeps_each() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let item = world.item(&desk.alice, None, "Refund rounding").await;
    let session = world.session(&desk.alice, "laptop").await;
    claim(world, &desk.alice, session, item, json!([])).await;
    assert_eq!(desk.card(item).await["qa"], Value::Null);
    let window = format!("{BOARD}/items/{item}");
    let stage = format!("/ui/api/items/{item}/stage");
    let to_qa = json!({"stage": "ready_for_qa", "reason": "on staging"});
    desk.change(Method::POST, &stage, Some(to_qa)).await;

    let path = format!("/v1/items/{item}/qa");
    for told in [
        json!({"result": "failed", "summary": "The total is a cent short"}),
        json!({"result": "passed", "summary": "The total agrees", "commit": "3f2a91c04be7d18f"}),
    ] {
        let made = world.post(&desk.bob, &path, told).await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    }
    let shown = desk.card(item).await;
    assert_eq!(shown["column"], "qa");
    let read = desk.browser.script(world, Method::GET, &window, None).await;
    let page = &read.body["page"];
    for qa in [&shown["qa"], &page["qa"]] {
        assert_eq!(qa["words"], "QA passed", "{qa}");
        assert_eq!(qa["by"]["handle"], "bob");
        assert_eq!(qa["commit"], "3f2a91c");
        assert_eq!(qa["note"], Value::Null);
    }
    let labels: Vec<_> = page["history"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["label"].as_str().unwrap())
        .filter(|label| label.contains("QA "))
        .collect();
    assert_eq!(
        labels,
        [
            "recorded that QA passed: The total agrees",
            "recorded that QA failed: The total is a cent short",
        ]
    );
    let address = format!("/ui/items/{item}");
    let printed = desk.browser.get(world, &address).await.text;
    assert!(printed.contains("QA passed") && printed.contains("The total agrees"));

    let back = json!({"stage": "claimed", "reason": "one more case"});
    desk.change(Method::POST, &stage, Some(back)).await;
    let qa = &desk.card(item).await["qa"];
    assert_eq!(qa["words"], "Earlier QA: passed");
    assert!(qa["note"].is_string(), "{qa}");
}

#[tokio::test]
async fn work_completed_long_ago_is_on_the_board_while_its_check_waits_for_a_person() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let mut items = Vec::new();
    for title in ["Refund rounding", "Search is slow"] {
        let item = world.item(&desk.alice, None, title).await;
        let session = world.session(&desk.alice, "laptop").await;
        claim(world, &desk.alice, session, item, json!([])).await;
        let done = format!("/v1/items/{item}/done");
        let done = world.post(&desk.alice, &done, json!({})).await;
        assert_eq!(done.status, StatusCode::OK, "{}", done.body);
        items.push(item);
    }
    world.fakes.clock.advance(time::Duration::days(20));
    let shown = async || {
        let browser = sign_in(world, &desk.alice).await;
        let board = browser.script(world, Method::GET, BOARD, None).await.body;
        assert_eq!(board["history_cut"], false);
        board["cards"].as_array().unwrap().clone()
    };
    assert_eq!(shown().await, Vec::<Value>::new());

    let told =
        json!({"result": "blocked", "summary": "Two addresses", "needs_person": "Which one?"});
    let path = format!("/v1/items/{}/qa", items[0]);
    let made = world.post(&desk.bob, &path, told).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let cards = shown().await;
    assert_eq!(cards.len(), 1, "{cards:?}");
    assert_eq!(cards[0]["id"], items[0]);
    assert_eq!(cards[0]["column"], "history");
    assert_eq!(cards[0]["done"]["by"]["handle"], "alice");
    let hold = &cards[0]["reasons"][0]["hold"];
    assert_eq!(hold["text"]["pieces"][0]["text"], "Which one?", "{hold}");
}

#[tokio::test]
async fn a_question_of_the_viewers_run_marks_the_card_until_they_answer_it() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let item = world.item(&desk.alice, None, "Round the bill").await;
    let session = world.session(&desk.alice, "laptop").await;
    claim(world, &desk.alice, session, item, json!([])).await;
    let run = "r-question";
    for (path, body) in [
        (
            format!("/v1/items/{item}/notes"),
            json!({
                "text": format!(
                    "Run {run} asks:\n1. Which rate?\n\nAnswer with: yw run answer {run} \"<your answer>\"\n\nQuestion turn 1."
                ),
                "run_note": {"run": run, "turn": 1, "kind": "question"}
            }),
        ),
        (
            format!("/v1/items/{item}/run-question-hold"),
            json!({"run": run, "turn": 1}),
        ),
    ] {
        let made = world.post(&desk.alice, &path, body).await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    }
    let asked = desk.card(item).await;
    assert_eq!(asked["column"], "needs_you");
    assert_eq!(asked["question"], true);
    let decision = desk
        .change(
            Method::POST,
            &format!("/ui/api/items/{item}/holds"),
            Some(json!({"until": {"kind": "needs_person"}, "text": "Which rounding?"})),
        )
        .await;
    let bobs = sign_in(world, &desk.bob).await;
    let seen = bobs.script(world, Method::GET, BOARD, None).await;
    let seen = card(&seen.body, item).unwrap();
    assert_eq!(seen["question"], false);
    let asked_by_run: Vec<_> = seen["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|reason| {
            (
                reason["hold"]["id"] == decision["hold"]["id"],
                reason["question"].clone(),
            )
        })
        .collect();
    assert_eq!(asked_by_run, [(false, json!(true)), (true, json!(false))]);

    let answered = world
        .post(
            &desk.alice,
            &format!("/v1/run-questions/{item}/{run}/1/answer"),
            json!({"answer": "20 percent"}),
        )
        .await;
    assert_eq!(answered.status, StatusCode::OK, "{}", answered.body);
    let answered = desk.card(item).await;
    assert_eq!(answered["question"], false);
    assert_eq!(
        answered["reasons"][0]["question"], true,
        "its run lifts the hold once it has read the answer: {answered}"
    );
}

#[tokio::test]
async fn an_items_window_reads_its_stored_fields_and_its_links_lead_to_other_windows() {
    let desk = Desk::new().await;
    let blocker = desk.world.item(&desk.alice, None, "Rates table").await;
    let item = desk.world.item(&desk.alice, None, "Refund rounding").await;
    let path = format!("/ui/api/items/{item}");
    desk.change(
        Method::PATCH,
        &path,
        Some(json!({"severity": "S2", "summary": "Cents get lost.", "reason": "triage"})),
    )
    .await;
    desk.change(
        Method::POST,
        &format!("{path}/holds"),
        Some(json!({
            "until": {"kind": "until_item", "item": blocker, "reaches": "merged"},
            "text": "Needs the rates"
        })),
    )
    .await;

    let window = format!("/ui/api/kanban/items/{item}");
    let shown = desk.change(Method::GET, &window, None).await;
    assert_eq!(shown["fields"]["severity"], "S2");
    assert_eq!(shown["fields"]["module"], Value::Null);
    assert_eq!(shown["fields"]["summary"], "Cents get lost.");
    assert_eq!(
        shown["page"]["holds"][0]["wait"]["item"]["main"]["href"],
        format!("/ui/kanban/items/{blocker}")
    );
    assert_eq!(
        shown["page"]["history"]["rows"][1]["reason"], "triage",
        "{shown}"
    );

    let depends = desk
        .change(
            Method::POST,
            &format!("{path}/dependencies"),
            Some(json!({"blocked_by": blocker})),
        )
        .await;
    assert_eq!(depends["changed"], true);
    let waiting = desk.card(item).await;
    assert_eq!(
        waiting["reasons"][1]["ticket"]["main"]["href"],
        format!("/ui/kanban/items/{blocker}"),
        "{waiting}"
    );

    let missing = desk
        .browser
        .script(&desk.world, Method::GET, "/ui/api/kanban/items/999", None)
        .await;
    assert_error(&missing, StatusCode::NOT_FOUND, "not_found");
}

impl Desk {
    /// What the window of `item` reads of its page.
    async fn window(&self, item: u64) -> Value {
        let path = format!("/ui/api/kanban/items/{item}");
        self.change(Method::GET, &path, None).await["page"].take()
    }

    /// An item alice makes in her browser as part of `parent`.
    async fn part(&self, parent: u64, title: &str) -> u64 {
        let body = json!({"title": title, "parent": parent});
        let made = self.change(Method::POST, "/ui/api/items", Some(body)).await;
        assert_eq!(made["parent"], parent);
        made["item"]["id"].as_u64().unwrap()
    }
}

#[tokio::test]
async fn a_card_and_a_window_say_what_the_item_is_part_of_and_how_far_its_subtasks_got() {
    let desk = Desk::new().await;
    let refunds = desk.world.item(&desk.alice, None, "Refunds").await;
    let rounding = desk.part(refunds, "Round each line").await;
    let export = desk.part(refunds, "Export the totals").await;
    let vague = desk.part(refunds, "Something else").await;
    let half = desk.part(rounding, "Half up").await;
    let dropped = Some(json!({"reason": "not needed"}));
    for item in [vague, refunds] {
        let path = format!("/ui/api/items/{item}/drop");
        desk.change(Method::POST, &path, dropped.clone()).await;
    }

    let board = desk.board().await;
    assert!(card(&board, refunds).is_none(), "{board}");
    let shown = card(&board, rounding).unwrap();
    assert_eq!(shown["parent"]["title"], "Refunds");
    assert_eq!(
        shown["parent"]["ticket"]["main"]["href"],
        format!("/ui/kanban/items/{refunds}"),
        "its window opens though it has no card"
    );
    assert_eq!(shown["subtasks"], json!({"done": 0, "of": 1}));
    assert_eq!(card(&board, half).unwrap()["subtasks"], Value::Null);

    let window = desk.window(refunds).await;
    let rows: Vec<_> = window["subtasks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["id"].as_u64().unwrap(), row["state"].as_str().unwrap()))
        .collect();
    assert_eq!(
        rows,
        [(rounding, "Open"), (export, "Open"), (vague, "Dropped")]
    );
    assert_eq!(window["subtask_count"], json!({"done": 0, "of": 2}));
    assert_eq!(desk.window(half).await["parent"]["id"], rounding);
}

#[tokio::test]
async fn a_free_item_waits_as_long_as_it_depends_on_unfinished_work_and_a_claimed_one_stays_put() {
    let desk = Desk::new().await;
    let rates = desk.world.item(&desk.alice, None, "Rates table").await;
    let refunds = desk.world.item(&desk.alice, None, "Refund rounding").await;
    let depend = |item: u64, on: u64| {
        let path = format!("/ui/api/items/{item}/dependencies");
        (path, Some(json!({"blocked_by": on})))
    };
    let (path, body) = depend(refunds, rates);
    desk.change(Method::POST, &path, body).await;
    assert_eq!(desk.card(refunds).await["column"], "waiting");
    let waiting = desk.window(refunds).await;
    assert_eq!(waiting["waits_for"][0]["id"], rates);
    assert_eq!(waiting["waits_for"][0]["imported"], false);
    assert_eq!(desk.window(rates).await["holds_back"][0]["id"], refunds);

    let (back, body) = depend(rates, refunds);
    let circle = desk
        .browser
        .script(&desk.world, Method::POST, &back, body)
        .await;
    assert_error(&circle, StatusCode::CONFLICT, "dependency_cycle");

    let gone = format!("{path}?blocked_by={rates}");
    desk.change(Method::DELETE, &gone, None).await;
    assert_eq!(desk.card(refunds).await["column"], "ready");
    assert_eq!(desk.window(refunds).await["waits_for"], json!([]));

    let claim = format!("/ui/api/items/{refunds}/claim");
    desk.change(Method::POST, &claim, Some(json!({"areas": []})))
        .await;
    let (path, body) = depend(refunds, rates);
    desk.change(Method::POST, &path, body).await;
    assert_eq!(desk.card(refunds).await["column"], "working");
    assert_eq!(desk.window(refunds).await["waits_for"][0]["id"], rates);
}

#[tokio::test]
async fn a_window_offers_to_take_back_every_link_but_a_same_one_and_the_door_takes_it_back() {
    let desk = Desk::new().await;
    let one = desk.world.item(&desk.alice, None, "Refund rounding").await;
    let two = desk.world.item(&desk.alice, None, "Export totals").await;
    for kind in ["follow_up", "same"] {
        let path = format!("/ui/api/items/{two}/links");
        desk.change(Method::POST, &path, Some(json!({"to": one, "kind": kind})))
            .await;
    }
    let shown = desk.window(one).await;
    let link = &shown["links"][0];
    assert_eq!(link["title"], "Export totals");
    assert_eq!(
        [
            &link["from"],
            &link["to"],
            &link["kind"],
            &link["removable"]
        ],
        [&json!(two), &json!(one), &json!("follow_up"), &json!(true)]
    );
    assert_eq!(shown["links"][1]["removable"], false);
    let path = format!("/ui/api/items/{two}/links?to={one}&kind=follow_up&reason=other");
    assert_eq!(
        desk.change(Method::DELETE, &path, None).await["removed"],
        true
    );
    let left = desk.window(two).await;
    assert_eq!(left["links"].as_array().unwrap().len(), 1, "{left}");
}

#[tokio::test]
async fn a_holder_records_and_takes_back_a_pull_request_from_the_browser() {
    let desk = Desk::new().await;
    let item = desk.world.item(&desk.alice, None, "Refund rounding").await;
    let at = |rest: &str| format!("/ui/api/items/{item}{rest}");
    desk.change(Method::POST, &at("/claim"), Some(json!({"areas": []})))
        .await;
    let pull = || Some(json!({"pr": "acme/widgets#73"}));
    let claimed = desk.card(item).await;
    desk.world.fakes.clock.advance(Duration::minutes(1));
    desk.change(Method::POST, &at("/review"), pull()).await;
    let in_review = desk.card(item).await;
    assert_eq!(in_review["column"], "review");
    assert_eq!(in_review["pulls"][0]["pr"]["title"], "acme/widgets#73");
    assert_eq!(in_review["pulls"][0]["state"], "open");
    assert_ne!(in_review["changed"], claimed["changed"]);
    desk.change(Method::POST, &at("/review/drop"), pull()).await;
    let taken_back = desk.card(item).await;
    assert_eq!(taken_back["column"], "working");
    assert_eq!(taken_back["pulls"], json!([]));
}

#[tokio::test]
async fn a_card_lists_the_open_pull_request_before_one_that_was_closed() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let forge = world.member(&desk.alice, "forge", Role::Importer).await;
    let item = desk.world.item(&desk.alice, None, "Refund rounding").await;
    let at = |rest: &str| format!("/ui/api/items/{item}{rest}");
    desk.change(Method::POST, &at("/claim"), Some(json!({"areas": []})))
        .await;
    for pr in ["acme/widgets#73", "acme/widgets#74"] {
        desk.change(Method::POST, &at("/review"), Some(json!({"pr": pr})))
            .await;
    }
    let closed = json!({"pr": "acme/widgets#73"});
    let closed = world.post(&forge, "/v1/prs/closed", closed).await;
    assert_eq!(closed.status, StatusCode::OK, "{}", closed.body);
    let card = desk.card(item).await;
    let pulls = card["pulls"].as_array().unwrap();
    let shown: Vec<_> = (pulls.iter())
        .map(|pull| (&pull["pr"]["title"], &pull["state"]))
        .collect();
    assert_eq!(
        shown,
        [
            (&json!("acme/widgets#74"), &json!("open")),
            (&json!("acme/widgets#73"), &json!("closed")),
        ]
    );
}

#[tokio::test]
async fn a_message_written_on_the_board_reaches_the_members_inbox_and_names_the_item() {
    let desk = Desk::new().await;
    let item = desk.world.item(&desk.alice, None, "Refund rounding").await;
    let message = json!({
        "item": item, "to": "bob", "subject": "Refund rounding", "body": "Half up?"
    });
    let started = desk
        .change(Method::POST, "/ui/api/threads", Some(message))
        .await;
    assert_eq!(started["message"]["label"], "web");
    let inbox = desk.world.get(&desk.bob, "/v1/inbox?unread=true").await;
    let thread = &inbox.body["threads"][0]["thread"];
    assert_eq!(thread["id"], started["thread"]["id"], "{}", inbox.body);
    assert_eq!(thread["item"], item);

    let nobody = desk
        .browser
        .script(
            &desk.world,
            Method::POST,
            "/ui/api/threads",
            Some(json!({"item": item, "subject": "Refunds", "body": "Half up?"})),
        )
        .await;
    assert_error(&nobody, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
}

#[tokio::test]
async fn a_page_is_refused_in_the_language_it_was_drawn_in_and_a_command_in_english() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let item = world.item(&desk.bob, None, "Refund rounding").await;
    let session = world.session(&desk.bob, "bob-laptop").await;
    claim(world, &desk.bob, session, item, json!([])).await;
    let refused = async |mut asked: Request<Body>, code| {
        let headers = asked.headers_mut();
        headers.insert(LANGUAGE_HEADER, "uk".parse().unwrap());
        let cookie = format!("{}; {LANGUAGE_COOKIE}=en", desk.browser.cookie);
        headers.insert(header::COOKIE, cookie.parse().unwrap());
        headers.insert(FORM_TOKEN_HEADER, desk.browser.token.parse().unwrap());
        let answer = world.send(asked, PEER).await;
        assert_eq!(answer.body["error"]["code"], code, "{}", answer.body);
        answer.body["error"]["message"].clone()
    };
    let page = format!("/ui/api/items/{item}/claim");
    let body = json!({"areas": []}).to_string();
    let page = request(Method::POST, &page, None, Some(body));
    assert_eq!(
        refused(page, "held").await,
        "Задачу вже взято, у кого вона: bob."
    );
    let body = json!({"to": "bob", "subject": "Refunds", "body": "?".repeat(BODY_LIMIT)});
    let page = request(
        Method::POST,
        "/ui/api/threads",
        None,
        Some(body.to_string()),
    );
    assert_eq!(
        refused(page, "body_too_large").await,
        "Запит більший, ніж приймає цей сервіс."
    );
    let command = format!("/v1/items/{item}/claim");
    let session = world.session(&desk.alice, "alice-laptop").await;
    let body = json!({"areas": [], "session_id": session}).to_string();
    let command = request(Method::POST, &command, Some(&desk.alice.token), Some(body));
    assert_eq!(
        refused(command, "held").await,
        "Another member holds this item."
    );
}

#[tokio::test]
async fn a_page_reads_nothing_once_another_member_signed_in_with_its_browser() {
    let desk = Desk::new().await;
    let world = &desk.world;
    let bobs = sign_in(world, &desk.bob).await;
    let page = desk.browser.get(world, "/ui/").await;
    let read_with = async |cookie: &str| {
        let mut read = request(Method::GET, BOARD, None, None);
        let headers = read.headers_mut();
        headers.insert(header::COOKIE, cookie.parse().unwrap());
        headers.insert(PAGE_MEMBER_HEADER, page.member().parse().unwrap());
        world.send(read, PEER).await
    };
    let own = read_with(&desk.browser.cookie).await;
    assert_eq!(own.status, StatusCode::OK, "{}", own.body);
    let another = read_with(&bobs.cookie).await;
    assert_error(&another, StatusCode::UNAUTHORIZED, "unauthorized");
}

/// How a page tells its script where the form of a new item is; the board has the form itself.
const NEW_ITEM: &str = "data-new-item=";

#[tokio::test]
async fn the_pages_a_script_draws_carry_what_it_starts_from() {
    let desk = Desk::new().await;
    let item = desk.world.item(&desk.alice, None, "Refund rounding").await;
    let board = desk.browser.get(&desk.world, "/ui/kanban").await;
    assert_eq!(board.status, StatusCode::OK);
    assert!(board.text.contains("data-kanban>"), "{}", board.text);
    assert!(board.is_at("/ui/kanban"), "{}", board.text);
    assert!(!board.text.contains(NEW_ITEM), "{}", board.text);

    let open = format!("/ui/kanban/items/{item}");
    let window = desk.browser.get(&desk.world, &open).await;
    assert_eq!(window.status, StatusCode::OK);
    assert!(window.text.contains("data-kanban"), "{}", window.text);

    let office = desk.browser.get(&desk.world, "/ui/agents").await;
    assert_eq!(office.status, StatusCode::OK);
    assert!(office.text.contains("data-agents>"), "{}", office.text);
    assert!(office.is_at("/ui/agents"), "{}", office.text);
    assert!(office.text.contains(NEW_ITEM), "{}", office.text);
    let without_scripts = r#"<noscript><p class="note">The office needs scripts. Without them, <a class="lnk" href="/ui/claims">Claims</a>"#;
    assert!(office.text.contains(without_scripts), "{}", office.text);

    let settings = desk.browser.get(&desk.world, "/ui/settings").await;
    assert_eq!(settings.status, StatusCode::OK);
    assert!(
        settings.text.contains("data-settings>"),
        "{}",
        settings.text
    );
    assert!(
        settings
            .text
            .contains(r#"<a class="rail__settings" href="/ui/settings" data-go="s" data-go-name="Settings" aria-current="page">Settings</a>"#),
        "{}",
        settings.text
    );

    let gone = desk.browser.get(&desk.world, "/ui/kanban/items/999").await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    assert!(gone.text.contains("data-kanban"), "{}", gone.text);
}

#[tokio::test]
async fn the_views_of_a_run_have_addresses_under_their_item() {
    let desk = Desk::new().await;
    let item = desk.world.item(&desk.alice, None, "Round the bill").await;
    let other = desk.world.item(&desk.alice, None, "Search is slow").await;
    let run = "r-0123456789ab";
    let report = json!({
        "seq": 1, "state": "implementing", "held_up": false, "round": 1, "checks": null,
        "reason": null, "items": [{"item": item, "claimed_at": null}],
    });
    let path = format!("/v1/runs/{run}");
    let told = desk.world.put(&desk.alice, &path, report).await;
    assert_eq!(told.status, StatusCode::OK, "{}", told.body);

    let ok = StatusCode::OK;
    let gone = StatusCode::NOT_FOUND;
    for (address, status) in [
        (format!("{item}/runs/{run}"), ok),
        (format!("{item}/runs/{run}/agents/toolu_1%2F2"), ok),
        (format!("{item}/runs/{run}/changes/src%2Fround.rs"), ok),
        (format!("{item}/runs/{run}/output"), ok),
        (format!("{item}/runs/{run}/output/2"), ok),
        (format!("{other}/runs/{run}"), gone),
        (format!("{item}/runs/r-ffffffffffff"), gone),
        (format!("{item}/runs/capabilities"), gone),
    ] {
        let page = format!("/ui/kanban/items/{address}");
        let answer = desk.browser.get(&desk.world, &page).await;
        assert_eq!(answer.status, status, "{address}");
        assert!(answer.text.contains("data-kanban"), "{}", answer.text);
    }
}
