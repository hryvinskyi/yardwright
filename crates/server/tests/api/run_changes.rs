//! What a member's run changed (`/v1/runs/{run}/changes`, read at `/ui/api/runs/{run}/changes`): its
//! lines are for the run's own member, and how much it was is on the card for everybody.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use yw_domain::member::Role;

use crate::support::{Answer, Person, World, assert_error};
use crate::ui_support::{Browser, sign_in};

const RUN: &str = "/v1/runs/r-0123456789ab";
const CHANGES: &str = "/v1/runs/r-0123456789ab/changes";
const IN_BROWSER: &str = "/ui/api/runs/r-0123456789ab";

/// The admin alice and bob, each with a browser, and a run of bob's on an item.
struct Desk {
    world: World,
    alice: (Person, Browser),
    bob: (Person, Browser),
}

impl Desk {
    async fn new() -> Self {
        let world = World::new().await;
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        let item = world.item(&alice, None, "Round the bill").await;
        let session = world.session(&bob, "laptop").await;
        let claim = json!({"session_id": session, "areas": []});
        let claimed = world
            .post(&bob, &format!("/v1/items/{item}/claim"), claim)
            .await;
        let report = json!({
            "seq": 1,
            "items": [{"item": item, "claimed_at": claimed.body["claim"]["claimed_at"]}],
            "state": "implementing",
            "round": 1,
        });
        let answer = world.put(&bob, RUN, report).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        let browsers = (sign_in(&world, &alice).await, sign_in(&world, &bob).await);
        Self {
            world,
            alice: (alice, browsers.0),
            bob: (bob, browsers.1),
        }
    }

    async fn tell(&self, who: &Person, changes: Value) -> Answer {
        let body = json!({ "changes": changes });
        self.world.put(who, CHANGES, body).await
    }

    async fn page(&self, browser: &Browser, path: &str) -> Answer {
        browser.script(&self.world, Method::GET, path, None).await
    }

    /// How much the run on the only card changed, as the page of `browser` is told.
    async fn on_the_card(&self, browser: &Browser) -> Value {
        let board = self.page(browser, "/ui/api/kanban").await;
        assert_eq!(board.status, StatusCode::OK, "{}", board.body);
        board.body["cards"][0]["run"]["changed"].clone()
    }
}

fn changes(head: &str, lines: &str) -> Value {
    json!({
        "base": "aaaaaaa",
        "head": head,
        "files": [{
            "path": "src/bill.rs",
            "kind": "changed",
            "added": 2,
            "removed": 1,
            "patch": {"text": lines},
        }],
        "tally": {"files": 1, "added": 2, "removed": 1},
    })
}

#[tokio::test]
async fn the_latest_change_is_read_by_the_runs_member_and_counted_for_everybody() {
    let desk = Desk::new().await;
    let (bob, page) = &desk.bob;
    let read = format!("{IN_BROWSER}/changes");
    let steps = format!("{IN_BROWSER}/steps");
    assert_eq!(desk.page(page, &read).await.body["changes"], Value::Null);
    assert_eq!(desk.page(page, &steps).await.body["changed"], Value::Null);
    assert_eq!(desk.on_the_card(page).await, Value::Null);

    // Longer than most requests may be.
    let long = "+ a line\n".repeat(20_000);
    let mut times = 0;
    for told in [
        changes("bbbbbbb", &long),
        changes("ccccccc", "@@ -1 +1,2 @@\n"),
    ] {
        let answer = desk.tell(bob, told.clone()).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        assert_eq!(desk.page(page, &read).await.body["changes"], told);
        times += 1;
        assert_eq!(desk.page(page, &steps).await.body["changed"], times);
    }
    let much = json!({"files": 1, "added": 2, "removed": 1});
    for browser in [page, &desk.alice.1] {
        assert_eq!(desk.on_the_card(browser).await, much);
    }
}

#[tokio::test]
async fn the_board_hears_of_a_change_when_the_counts_on_the_card_are_others() {
    let desk = Desk::new().await;
    let bob = &desk.bob.0;
    let moves = async || {
        let events = desk.world.get(bob, "/v1/events?limit=100").await;
        let events = events.body["events"].as_array().unwrap().clone();
        let moved = events.iter().filter(|event| event["kind"] == "run_moved");
        moved.count()
    };
    let before = moves().await;
    let mut longer = changes("ddddddd", "");
    longer["tally"]["added"] = json!(9);
    let mut heard = Vec::new();
    for told in [
        changes("bbbbbbb", ""),
        changes("ccccccc", "@@ -1 +1,2 @@\n"),
        longer,
    ] {
        desk.tell(bob, told).await;
        heard.push(moves().await - before);
    }
    assert_eq!(heard, [1, 1, 2]);
}

#[tokio::test]
async fn the_changes_of_another_members_run_are_in_the_words_of_a_run_there_is_not() {
    let desk = Desk::new().await;
    desk.tell(&desk.bob.0, changes("bbbbbbb", "")).await;
    let (alice, page) = &desk.alice;
    let missing = desk.page(page, "/ui/api/runs/r-ba9876543210/changes").await;
    let words = |answer: &Answer, run: &str| {
        let text = answer.body["error"]["message"].as_str().unwrap();
        text.replace(run, "r")
    };
    for answer in [
        desk.page(page, &format!("{IN_BROWSER}/changes")).await,
        desk.tell(alice, changes("ccccccc", "")).await,
    ] {
        assert_error(&answer, StatusCode::NOT_FOUND, "not_found");
        assert_eq!(
            words(&answer, "r-0123456789ab"),
            words(&missing, "r-ba9876543210")
        );
    }
}

#[tokio::test]
async fn changes_that_break_a_rule_are_refused_naming_the_field() {
    let desk = Desk::new().await;
    let mut miscounted = changes("bbbbbbb", "");
    miscounted["tally"]["files"] = json!(0);
    let mut unnamed = changes("bbbbbbb", "");
    unnamed["files"][0]["path"] = json!("");
    for broken in [miscounted, unnamed, json!("all of it"), Value::Null] {
        let answer = desk.tell(&desk.bob.0, broken).await;
        assert_error(&answer, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
        assert_eq!(answer.body["error"]["details"]["field"], "changes");
        let said = answer.body["error"]["message"].as_str().unwrap();
        assert!(!said.contains("expected"), "{said}");
    }
}
