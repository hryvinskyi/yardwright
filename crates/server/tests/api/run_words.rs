//! What a member says to the agent of a run of theirs (`/v1/runs/{run}/words`, and the same under
//! `/ui/api`): it waits for the process at the run's work, which is given it until it says it has
//! it, and nobody but the run's own member meets any of it.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use time::Duration;

use yw_domain::member::Role;

use crate::support::{Person, World, assert_error};
use crate::ui_support::{Browser, sign_in};

const RUN: &str = "/v1/runs/r-0123456789ab";
const WORDS: &str = "/v1/runs/r-0123456789ab/words";
const IN_BROWSER: &str = "/ui/api/runs/r-0123456789ab";

/// The admin alice, and bob with a browser and a run of his that an agent works on.
struct Desk {
    world: World,
    alice: Person,
    bob: Person,
    browser: Browser,
    item: u64,
}

impl Desk {
    async fn new() -> Self {
        let world = World::new().await;
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        let item = world.item(&alice, None, "Round the bill").await;
        let browser = sign_in(&world, &bob).await;
        let desk = Self {
            world,
            alice,
            bob,
            browser,
            item,
        };
        desk.comes_to(1, "implementing").await;
        desk
    }

    async fn comes_to(&self, seq: u64, state: &str) {
        self.tells(json!({"seq": seq, "state": state})).await;
    }

    /// The run is at work, had `count` sessions, and its machine can do these wishes.
    async fn talked(&self, seq: u64, count: u32, takes: &[&str]) {
        let session = |number| {
            json!({
                "number": number, "program": "some-agent", "began_at": "2026-03-02T10:00:00Z",
            })
        };
        let list: Vec<Value> = (1..=count).map(session).collect();
        let sessions = json!({"current": count, "list": list, "takes": takes});
        self.tells(json!({"seq": seq, "state": "implementing", "sessions": sessions}))
            .await;
    }

    async fn tells(&self, mut report: Value) {
        report["items"] = json!([{"item": self.item, "claimed_at": null}]);
        report["round"] = json!(1);
        let answer = self.world.put(&self.bob, RUN, report).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    }

    /// Bob says something that is kept.
    async fn said(&self, words: Value) {
        let answer = self.world.put(&self.bob, WORDS, words).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    }

    /// What the page is shown of what waits.
    async fn waits(&self) -> Value {
        let path = format!("{IN_BROWSER}/steps");
        let feed = self
            .browser
            .script(&self.world, Method::GET, &path, None)
            .await;
        assert_eq!(feed.status, StatusCode::OK, "{}", feed.body);
        feed.body["words"].clone()
    }

    /// What the process at the run's work is given.
    async fn is_given(&self) -> Value {
        self.is_given_for("").await
    }

    /// What it is given when it asks with `query`.
    async fn is_given_for(&self, query: &str) -> Value {
        let path = format!("{WORDS}/take{query}");
        let answer = self.world.post(&self.bob, &path, json!({})).await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        answer.body["words"].clone()
    }
}

fn words(key: &str) -> Value {
    json!({"key": key, "text": "Keep the old button."})
}

#[tokio::test]
async fn words_from_the_browser_are_given_to_the_run_until_it_says_it_has_them() {
    let desk = Desk::new().await;
    assert_eq!(desk.waits().await, Value::Null);
    assert_eq!(desk.is_given().await, Value::Null);
    let path = format!("{IN_BROWSER}/words");
    for _ in 0..2 {
        let said = desk
            .browser
            .script(&desk.world, Method::PUT, &path, Some(words("w-1")))
            .await;
        assert_eq!(said.status, StatusCode::OK, "{}", said.body);
    }
    let read = desk.world.get(&desk.bob, WORDS).await;
    assert_eq!(read.body["words"], words("w-1"), "{}", read.body);
    assert_eq!(desk.waits().await["taken"], false);
    for _ in 0..2 {
        assert_eq!(desk.is_given().await, words("w-1"));
    }
    assert_eq!(desk.waits().await["taken"], true);
    let late = format!("{path}?key=w-1");
    let late = desk
        .browser
        .script(&desk.world, Method::DELETE, &late, None)
        .await;
    assert_error(&late, StatusCode::CONFLICT, "run_words_heard");

    let heard = format!("{WORDS}/heard");
    for (key, waits_on) in [("w-0", true), ("w-1", false), ("w-1", false)] {
        let answer = desk
            .world
            .post(&desk.bob, &heard, json!({"key": key}))
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        assert_eq!(desk.waits().await.is_object(), waits_on, "{key}");
    }
    let again = desk.world.put(&desk.bob, WORDS, words("w-1")).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    let read = desk.world.get(&desk.bob, WORDS).await;
    assert_eq!(read.body["words"], Value::Null);
    assert_eq!(desk.is_given().await, Value::Null);
}

#[tokio::test]
async fn words_nobody_has_yet_are_changed_and_taken_back_and_others_wait_their_turn() {
    let desk = Desk::new().await;
    let (world, bob) = (&desk.world, &desk.bob);
    world.put(bob, WORDS, words("w-1")).await;
    let second = world.put(bob, WORDS, words("w-2")).await;
    assert_error(&second, StatusCode::CONFLICT, "run_words_wait");
    let changed = json!({"key": "w-2", "text": "Drop it.", "instead_of": "w-1"});
    let changed = world.put(bob, WORDS, changed).await;
    assert_eq!(changed.status, StatusCode::OK, "{}", changed.body);
    assert_eq!(desk.waits().await["text"], "Drop it.");
    for _ in 0..2 {
        let gone = world.delete(bob, &format!("{WORDS}?key=w-2")).await;
        assert_eq!(gone.status, StatusCode::OK, "{}", gone.body);
    }
    assert_eq!(desk.waits().await, Value::Null);

    for (seq, state, code) in [
        (2, "waiting_for_answer", "run_asks"),
        (3, "stopped", "run_over"),
    ] {
        desk.comes_to(seq, state).await;
        let refused = world.put(bob, WORDS, words("w-3")).await;
        assert_error(&refused, StatusCode::CONFLICT, code);
    }
}

#[tokio::test]
async fn what_a_run_asked_for_and_never_wrote_down_can_be_put_away_once_nobody_works_on_it() {
    for (seq, state) in [(2, "failed"), (2, "waiting_for_person")] {
        let desk = Desk::new().await;
        desk.world.put(&desk.bob, WORDS, words("w-1")).await;
        desk.is_given().await;
        desk.comes_to(seq, state).await;
        desk.world.fakes.clock.advance(Duration::minutes(1));
        assert_eq!(desk.waits().await["taken"], false, "{state}");
        let path = format!("{WORDS}?key=w-1");
        let away = desk.world.delete(&desk.bob, &path).await;
        assert_eq!(away.status, StatusCode::OK, "{state}: {}", away.body);
    }
}

#[tokio::test]
async fn another_members_run_hears_nothing_in_the_words_of_one_there_is_not() {
    let desk = Desk::new().await;
    desk.world.put(&desk.bob, WORDS, words("w-1")).await;
    let missing = "/v1/runs/r-ba9876543210/words";
    let message = |answer: &crate::support::Answer, run: &str| {
        let text = answer.body["error"]["message"].as_str().unwrap();
        text.replace(run, "r")
    };
    let unknown = desk.world.put(&desk.alice, missing, words("w-2")).await;
    let unknown = message(&unknown, "r-ba9876543210");
    let (world, alice) = (&desk.world, &desk.alice);
    for answer in [
        world.get(alice, WORDS).await,
        world.put(alice, WORDS, words("w-2")).await,
        world.delete(alice, &format!("{WORDS}?key=w-1")).await,
        world.post(alice, &format!("{WORDS}/take"), json!({})).await,
        world
            .post(alice, &format!("{WORDS}/heard"), json!({"key": "w-1"}))
            .await,
    ] {
        assert_error(&answer, StatusCode::NOT_FOUND, "not_found");
        assert_eq!(message(&answer, "r-0123456789ab"), unknown);
    }
    assert_eq!(desk.waits().await["taken"], false);
}

#[tokio::test]
async fn words_that_break_a_rule_are_refused_naming_the_field() {
    let desk = Desk::new().await;
    for (body, field) in [
        (json!({"text": "Yes"}), "key"),
        (json!({"key": "w 1", "text": "Yes"}), "key"),
        (json!({"key": "w-1", "text": " \n"}), "text"),
        (
            json!({"key": "w-1", "text": "Yes", "instead_of": ""}),
            "instead_of",
        ),
        (json!({"key": "w-1", "text": "Yes", "wish": {}}), "wish"),
    ] {
        let answer = desk.world.put(&desk.bob, WORDS, body).await;
        assert_error(&answer, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
        assert_eq!(answer.body["error"]["details"]["field"], field);
    }
    let seen = format!("{WORDS}/take?key=W-1");
    let answer = desk.world.post(&desk.bob, &seen, json!({})).await;
    assert_error(&answer, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
    assert_eq!(answer.body["error"]["details"]["field"], "key");
}

#[tokio::test]
async fn what_is_asked_for_with_words_is_given_with_them_to_a_yw_that_can_do_it_and_the_page_is_told()
 {
    let desk = Desk::new().await;
    desk.talked(2, 1, &["new_session", "agents"]).await;
    let wish = json!({"new_session": true, "agents": {"profile": "fast"}});
    let first = json!({"key": "w-1", "text": "Keep it.", "wish": wish});
    desk.said(first).await;
    assert_eq!(desk.waits().await["wish"], wish);

    let looked = desk.world.get(&desk.bob, WORDS).await;
    assert_eq!(looked.body, json!({"words": null}));
    assert_eq!(desk.is_given().await, Value::Null);
    let waits = desk.waits().await;
    assert_eq!(waits["pictures_not_taken"], true, "it was not taken");
    assert_eq!(waits["taken"], false, "it can be changed");

    let all = "?wishes=new_session,fly,agents";
    let looked = desk.world.get(&desk.bob, &format!("{WORDS}{all}")).await;
    assert_eq!(looked.body["words"]["wish"], wish, "{}", looked.body);
    let second = json!({"key": "w-2", "text": "Keep it.", "instead_of": "w-1"});
    desk.said(second).await;
    let seen_before = desk.is_given_for(&format!("{all}&key=w-1")).await;
    assert_eq!(seen_before, Value::Null);
    assert_eq!(desk.waits().await["taken"], false);
    let given = desk.is_given_for(&format!("{all}&key=w-2")).await;
    assert_eq!(
        given,
        json!({"key": "w-2", "text": "Keep it.", "wish": wish})
    );
}

#[tokio::test]
async fn what_was_asked_for_with_words_is_taken_away_by_null_alone() {
    let desk = Desk::new().await;
    desk.talked(2, 1, &["agents"]).await;
    let usual = json!({"agents": {"profile": null}});
    desk.said(json!({"key": "w-1", "text": "Keep it.", "wish": usual}))
        .await;
    assert_eq!(desk.waits().await["wish"], usual);
    desk.said(json!({"key": "w-2", "text": "Keep it.", "instead_of": "w-1", "wish": null}))
        .await;
    assert_eq!(desk.waits().await.get("wish"), None);
}

#[tokio::test]
async fn a_wish_the_run_cannot_do_is_refused_by_name_and_nothing_waits() {
    let desk = Desk::new().await;
    let anew = json!({"key": "w-1", "text": "Keep it.", "wish": {"new_session": true}});
    let refused = desk.world.put(&desk.bob, WORDS, anew.clone()).await;
    assert_error(&refused, StatusCode::CONFLICT, "run_words_not_understood");
    desk.talked(2, 100, &["new_session"]).await;
    let refused = desk.world.put(&desk.bob, WORDS, anew).await;
    assert_error(&refused, StatusCode::CONFLICT, "too_many_sessions");
    desk.talked(3, 1, &["review"]).await;
    let review = json!({"key": "w-1", "text": "Look at it.", "wish": {"to": "reviewer"}});
    let refused = desk.world.put(&desk.bob, WORDS, review).await;
    assert_error(&refused, StatusCode::CONFLICT, "run_not_waiting");
    assert_eq!(desk.waits().await, Value::Null);
}

#[tokio::test]
async fn a_run_is_asked_back_to_a_turn_its_machine_told_and_for_files_that_nobody_elses_work_is_among()
 {
    let desk = Desk::new().await;
    let back = |turn, files| json!({"back": {"turn": turn, "files": files}});
    let asked = |wish: Value| {
        let words = json!({"key": "w-1", "text": "Try it by hand.", "wish": wish});
        desk.world.put(&desk.bob, WORDS, words)
    };
    desk.talked(2, 1, &["new_session", "agents", "review"])
        .await;
    let refused = asked(back(4, true)).await;
    assert_error(&refused, StatusCode::CONFLICT, "run_words_not_understood");

    let when = "2026-03-02T10:00:00Z";
    let sessions = json!({
        "current": 1,
        "list": [{"number": 1, "program": "some-agent", "began_at": when}],
        "takes": ["back"],
        "turns": [
            {"number": 3, "session": 1, "at": when, "files": "others_came_in"},
            {"number": 4, "session": 1, "at": when, "files": "can"},
        ],
    });
    desk.tells(json!({"seq": 3, "state": "implementing", "sessions": sessions}))
        .await;
    for (wish, code) in [
        (back(2, false), "run_turn_unknown"),
        (back(3, true), "run_files_moved"),
    ] {
        let refused = asked(wish).await;
        assert_error(&refused, StatusCode::CONFLICT, code);
    }
    assert_eq!(desk.waits().await, Value::Null);

    let kept = asked(back(4, true)).await;
    assert_eq!(kept.status, StatusCode::OK, "{}", kept.body);
    assert_eq!(desk.waits().await["wish"], back(4, true));
}
