//! Following an item and the news of what others did to it, through the router.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use yw_domain::member::Role;

use crate::support::{Person, World, assert_error};

/// alice (admin), who made an item and so follows it, and bob (member).
struct Team {
    world: World,
    alice: Person,
    bob: Person,
    item: u64,
}

impl Team {
    async fn new() -> Self {
        let world = World::new().await;
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        let item = world.item(&alice, None, "Refund rounding").await;
        Self {
            world,
            alice,
            bob,
            item,
        }
    }

    async fn note(&self, text: &str) {
        let notes = format!("/v1/items/{}/notes", self.item);
        let made = self
            .world
            .post(&self.bob, &notes, json!({"text": text}))
            .await;
        assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    }

    /// The news alice reads at `path`.
    async fn news(&self, path: &str) -> Value {
        let news = self.world.get(&self.alice, path).await;
        assert_eq!(news.status, StatusCode::OK, "{}", news.body);
        news.body
    }

    async fn read(&self, body: Value) {
        let read = self.world.post(&self.alice, "/v1/news/read", body).await;
        assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    }
}

const ALL: &str = "/v1/news";
const UNREAD: &str = "/v1/news?unread=true";

fn count(news: &Value) -> usize {
    news["news"].as_array().unwrap().len()
}

#[tokio::test]
async fn news_says_who_did_what_to_which_item_and_is_read_one_by_one_or_up_to_what_was_listed() {
    let team = Team::new().await;
    assert_eq!(count(&team.news(ALL).await), 0);
    team.note("Half up.").await;
    team.note("Half even.").await;

    let listed = team.news(UNREAD).await;
    assert_eq!(count(&listed), 2, "{listed}");
    assert_eq!(listed["more"], false);
    let newest = &listed["news"][0];
    assert_eq!(newest["by"], "bob");
    assert_eq!(newest["item"]["id"], team.item);
    assert_eq!(newest["item"]["title"], "Refund rounding");
    assert_eq!(newest["other"], Value::Null);
    assert_eq!(newest["read"], false);
    assert_eq!(newest["event"]["kind"], "note_added");
    assert_eq!(newest["event"]["payload"]["item"], team.item);
    assert_eq!(listed["through"], newest["event"]["id"]);

    team.read(json!({"events": [newest["event"]["id"]]})).await;
    let left = team.news(UNREAD).await;
    assert_eq!(count(&left), 1);
    assert_eq!(left["news"][0], listed["news"][1]);
    let read: Vec<Value> = (team.news(ALL).await["news"].as_array().unwrap().iter())
        .map(|news| news["read"].clone())
        .collect();
    assert_eq!(read, [true, false]);

    team.note("Settled.").await;
    team.read(json!({"through": listed["through"]})).await;
    let later = team.news(UNREAD).await;
    assert_eq!(count(&later), 1, "what came after the list stays unread");
}

#[tokio::test]
async fn news_is_marked_read_by_its_events_or_up_to_one_and_by_a_hundred_at_most() {
    let team = Team::new().await;
    let too_many: Vec<u64> = (1..=101).collect();
    for (body, field) in [
        (json!({}), "through"),
        (json!({"through": 1, "events": [1]}), "through"),
        (json!({"events": too_many}), "events"),
        (json!({"events": [0]}), "events"),
        (json!({"through": 0}), "through"),
    ] {
        let refused = team
            .world
            .post(&team.alice, "/v1/news/read", body.clone())
            .await;
        assert_error(
            &refused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
        );
        assert_eq!(refused.body["error"]["details"]["field"], field, "{body}");
    }
    let unread = team.world.get(&team.alice, "/v1/news?unread=maybe").await;
    assert_error(&unread, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
    assert_eq!(unread.body["error"]["details"]["field"], "unread");
}

#[tokio::test]
async fn an_item_is_followed_and_unfollowed_at_its_own_address() {
    let team = Team::new().await;
    let follow = format!("/v1/items/{}/follow", team.item);
    let ended = team.world.delete(&team.alice, &follow).await;
    assert_eq!(ended.status, StatusCode::OK, "{}", ended.body);
    assert_eq!(ended.body, json!({"following": false}));
    team.note("Half up.").await;
    assert_eq!(count(&team.news(ALL).await), 0);

    let begun = team.world.put(&team.alice, &follow, json!({})).await;
    assert_eq!(begun.body, json!({"following": true}), "{}", begun.status);
    team.note("Half even.").await;
    assert_eq!(count(&team.news(ALL).await), 1);

    let nowhere = team
        .world
        .put(&team.alice, "/v1/items/999/follow", json!({}));
    assert_error(&nowhere.await, StatusCode::NOT_FOUND, "not_found");
}

#[tokio::test]
async fn what_only_a_person_does_with_notes_and_news_is_forbidden_to_an_integration() {
    let team = Team::new().await;
    let world = &team.world;
    let worker = world.member(&team.alice, "worker", Role::Importer).await;
    team.note("Half up.").await;
    let item = format!("/v1/items/{}", team.item);
    let shown = world.get(&team.alice, &item).await;
    let note = format!("{item}/notes/{}", shown.body["context"]["notes"][0]["id"]);
    let follow = format!("{item}/follow");
    for (method, path, body) in [
        (Method::DELETE, note.as_str(), None),
        (Method::PUT, &follow, None),
        (Method::GET, ALL, None),
    ] {
        let refused = world
            .call(method.clone(), path, Some(&worker.token), body)
            .await;
        assert_eq!(
            refused.status,
            StatusCode::FORBIDDEN,
            "{method} {path}: {}",
            refused.body
        );
    }
}
