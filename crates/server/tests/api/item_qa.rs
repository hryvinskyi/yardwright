//! What a check of an item's work came to, told and read through the router.

use axum::http::StatusCode;
use serde_json::{Value, json};

use yw_domain::member::Role;

use crate::support::{Answer, Person, World, assert_error};

/// alice (admin), who made two items and so follows them, and bob, who holds the first.
struct Team {
    world: World,
    alice: Person,
    bob: Person,
    held: u64,
    open: u64,
}

impl Team {
    async fn new() -> Self {
        let world = World::new().await;
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        let held = world.item(&alice, None, "Refund rounding").await;
        let open = world.item(&alice, None, "Sort the results").await;
        let session = world.session(&bob, "bob-mac").await;
        let claim = format!("/v1/items/{held}/claim");
        let body = json!({"session_id": session, "areas": []});
        let claimed = world.post(&bob, &claim, body).await;
        assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
        Self {
            world,
            alice,
            bob,
            held,
            open,
        }
    }

    async fn tell(&self, who: &Person, item: u64, body: Value) -> Answer {
        let path = format!("/v1/items/{item}/qa");
        self.world.post(who, &path, body).await
    }

    async fn news(&self, who: &Person) -> Vec<Value> {
        let news = self.world.get(who, "/v1/news").await;
        let news = news.body["news"].as_array().unwrap();
        news.iter()
            .map(|news| news["event"]["kind"].clone())
            .collect()
    }
}

#[tokio::test]
async fn an_outcome_is_told_once_read_with_the_item_and_is_one_news_to_who_follows_it() {
    let team = Team::new().await;
    let before = team.news(&team.alice).await.len();
    let blocked = json!({
        "result": "blocked",
        "commit": "3F2A91C",
        "summary": " The invoice shows two addresses ",
        "needs_person": "Which address should it show?",
    });
    let told = team.tell(&team.bob, team.held, blocked.clone()).await;
    assert_eq!(told.status, StatusCode::CREATED, "{}", told.body);
    let outcome = &told.body["outcome"];
    let hold = &outcome["hold"];
    assert_eq!(
        told.body,
        json!({
            "item": team.held,
            "existing": false,
            "outcome": {
                "result": "blocked",
                "commit": "3f2a91c",
                "summary": "The invoice shows two addresses",
                "needs_person": "Which address should it show?",
                "hold": hold,
                "by": "bob",
                "at": outcome["at"],
                "standing": "current",
            },
        })
    );
    assert!(hold.is_u64() && outcome["at"].is_string(), "{outcome}");

    let again = team.tell(&team.bob, team.held, blocked).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body["existing"], true);
    assert_eq!(&again.body["outcome"], outcome);

    let read = async |item: u64| {
        let path = format!("/v1/items/{item}");
        team.world.get(&team.alice, &path).await.body["context"].clone()
    };
    let context = read(team.held).await;
    assert_eq!(&context["qa"], outcome);
    assert_eq!(&context["holds"][0]["id"], hold);
    assert_eq!(context["stage"], "claimed", "an outcome moves no stage");
    assert_eq!(read(team.open).await["qa"], Value::Null);

    let news = team.news(&team.alice).await;
    assert_eq!(news.len(), before + 1, "{news:?}");
    assert_eq!(news[0], "qa_told");
    assert!(!team.news(&team.bob).await.contains(&json!("qa_told")));

    let lift = format!("/v1/items/{}/holds/{hold}?reason=billing", team.held);
    let lifted = team.world.delete(&team.alice, &lift).await;
    assert_eq!(lifted.status, StatusCode::OK, "{}", lifted.body);
    let answered = read(team.held).await;
    assert_eq!(answered["qa"]["hold"], Value::Null);
    assert_eq!(answered["qa"]["needs_person"], outcome["needs_person"]);
}

#[tokio::test]
async fn an_outcome_is_taken_from_a_person_on_work_that_was_begun_and_by_its_rules() {
    let team = Team::new().await;
    let board = team
        .world
        .member(&team.alice, "board", Role::Importer)
        .await;
    let passed = json!({"result": "passed", "summary": "The totals agree"});
    let by_board = team.tell(&board, team.held, passed.clone()).await;
    assert_error(&by_board, StatusCode::FORBIDDEN, "forbidden");
    let on_open = team.tell(&team.bob, team.open, passed.clone()).await;
    assert_error(&on_open, StatusCode::CONFLICT, "qa_not_accepted");
    assert_eq!(on_open.body["error"]["details"], json!({"status": "open"}));
    let unknown = team.tell(&team.bob, 4242, passed.clone()).await;
    assert_error(&unknown, StatusCode::NOT_FOUND, "not_found");

    for (field, value) in [
        ("result", json!("fine")),
        ("result", Value::Null),
        ("commit", json!("main")),
        ("summary", json!("two\nlines")),
        ("needs_person", json!("")),
    ] {
        let mut body = passed.clone();
        body[field] = value;
        let refused = team.tell(&team.bob, team.held, body.clone()).await;
        assert_error(
            &refused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
        );
        assert_eq!(refused.body["error"]["details"]["field"], field, "{body}");
    }
}
