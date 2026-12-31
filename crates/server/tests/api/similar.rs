//! `POST /v1/items` and `POST /v1/items/{id}/claim` with the similar items the search index finds,
//! through the real router over a real SQLite file: a new item waits for an answer about each
//! similar open item, the answers are stored as its links, and a claim names the similar closed
//! items with their pull requests. The model is a fake whose vectors the test chooses: a text lies
//! on the axis of the first phrase it contains.

use std::sync::Arc;

use axum::http::StatusCode;
use serde_json::{Value, json};

use yw_app::fakes::KeywordEmbedder;
use yw_app::ports::{Meaning, ModelId};
use yw_domain::member::Role;

use crate::support::{Person, World, assert_error};

/// Refunds are one meaning, exports another.
const AXES: &[&[&str]] = &[&["refund", "money back"], &["export", "download"]];

struct Team {
    world: World,
    model: Arc<KeywordEmbedder>,
    alice: Person,
    bob: Person,
}

impl Team {
    async fn new() -> Self {
        let model = Arc::new(KeywordEmbedder::new(
            ModelId::new("tiny-model", "1").unwrap(),
            AXES,
        ));
        let world = World::with_meaning(Meaning::On(model.clone())).await;
        let alice = world.project("acme", "alice").await;
        let bob = world.member(&alice, "bob", Role::Member).await;
        world
            .settings(
                &alice,
                json!({"repos": [{"id": "api", "remote": "https://github.com/acme/widgets"}]}),
            )
            .await;
        Self {
            world,
            model,
            alice,
            bob,
        }
    }

    async fn create(&self, who: &Person, body: Value) -> crate::support::Answer {
        self.world.post(who, "/v1/items", body).await
    }

    async fn item_count(&self) -> usize {
        let listed = self.world.get(&self.alice, "/v1/items").await;
        listed.body["items"].as_array().unwrap().len()
    }

    async fn links(&self, item: u64) -> Value {
        let shown = self
            .world
            .get(&self.bob, &format!("/v1/items/{item}"))
            .await;
        assert_eq!(shown.status, StatusCode::OK, "{}", shown.body);
        shown.body["context"]["links"]
            .as_array()
            .unwrap()
            .iter()
            .map(|link| json!([link["from"], link["to"], link["kind"]]))
            .collect()
    }
}

#[tokio::test]
async fn a_new_item_waits_for_an_answer_about_each_similar_open_item_and_stores_the_answers_as_links()
 {
    let team = Team::new().await;
    let late = team
        .create(
            &team.alice,
            json!({"title": "Refunds arrive a week late", "summary": "w".repeat(601)}),
        )
        .await;
    let late = late.body["item"]["id"].as_u64().unwrap();
    let twice = team
        .world
        .item(&team.alice, None, "Refund charged twice")
        .await;
    team.world.index().await;
    let title = "Give the money back sooner";

    let asked = team.create(&team.bob, json!({"title": title})).await;

    assert_error(&asked, StatusCode::CONFLICT, "similar_items_need_answers");
    let similar = asked.body["error"]["details"]["similar"]
        .as_array()
        .unwrap();
    let mut listed: Vec<u64> = similar
        .iter()
        .map(|entry| entry["id"].as_u64().unwrap())
        .collect();
    listed.sort_unstable();
    assert_eq!(listed, [late, twice]);
    let late_entry = similar.iter().find(|entry| entry["id"] == late).unwrap();
    assert_eq!(
        late_entry,
        &json!({
            "id": late,
            "ref": null,
            "title": "Refunds arrive a week late",
            "summary": format!("{}…", "w".repeat(600)),
            "status": "open",
            "stage": "open",
            "score": late_entry["score"],
        })
    );
    assert!(late_entry["score"].is_f64());
    let message = asked.body["error"]["message"].as_str().unwrap();
    for kind in ["same", "follow_up", "sibling", "twin", "differs"] {
        assert!(message.contains(kind), "{kind}: {message}");
    }
    assert_eq!(team.item_count().await, 2);

    let created = team
        .create(
            &team.bob,
            json!({"title": title, "answers": [
                {"item": late, "kind": "follow_up"},
                {"item": twice, "kind": "sibling"},
            ]}),
        )
        .await;

    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    assert_eq!(created.body["outcome"], "created");
    let new = created.body["item"]["id"].as_u64().unwrap();
    assert_eq!(
        team.links(new).await,
        json!([[new, late, "follow_up"], [new, twice, "sibling"]])
    );

    let same = team
        .create(
            &team.bob,
            json!({"title": title, "answers": [{"item": late, "kind": "same"}]}),
        )
        .await;

    assert_eq!(same.status, StatusCode::OK, "{}", same.body);
    assert_eq!(same.body["outcome"], "same");
    assert_eq!(same.body["item"]["id"], late);
    assert_eq!(team.item_count().await, 3);
}

#[tokio::test]
async fn a_member_may_not_skip_the_similarity_check_and_an_admin_skips_it_with_a_reason() {
    let team = Team::new().await;
    team.create(&team.alice, json!({"title": "Refunds arrive a week late"}))
        .await;
    team.world.index().await;
    let unchecked = json!({
        "title": "Money back takes a week",
        "check_similar": false,
        "reason": "imported from the old board",
    });

    let refused = team.create(&team.bob, unchecked.clone()).await;
    let created = team.create(&team.alice, unchecked).await;

    assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
}

#[tokio::test]
async fn a_claim_names_the_similar_closed_items_with_their_pull_requests_from_the_stored_vector() {
    let team = Team::new().await;
    let world = &team.world;
    let session = world.session(&team.alice, "laptop").await;
    let answered_differs = world.item(&team.alice, None, "Refund policy wording").await;
    let merged = world
        .item(&team.alice, None, "Money back takes a week")
        .await;
    world.index().await;
    let claimed = team
        .create(
            &team.bob,
            json!({
                "title": "Refund the duplicate card charge",
                "answers": [
                    {"item": answered_differs, "kind": "differs"},
                    {"item": merged, "kind": "follow_up"},
                ],
            }),
        )
        .await;
    assert_eq!(claimed.status, StatusCode::CREATED, "{}", claimed.body);
    let claimed = claimed.body["item"]["id"].as_u64().unwrap();
    let take = world
        .post(
            &team.alice,
            &format!("/v1/items/{merged}/claim"),
            json!({"session_id": session, "areas": []}),
        )
        .await;
    assert_eq!(take.status, StatusCode::OK, "{}", take.body);
    let review = world
        .post(
            &team.alice,
            &format!("/v1/items/{merged}/review"),
            json!({"pr": "acme/widgets#12", "more": false}),
        )
        .await;
    assert_eq!(review.status, StatusCode::OK, "{}", review.body);
    let done = world
        .post(&team.alice, &format!("/v1/items/{merged}/done"), json!({}))
        .await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.body);
    let dropped = world
        .post(
            &team.alice,
            &format!("/v1/items/{answered_differs}/drop"),
            json!({"reason": "not needed"}),
        )
        .await;
    assert_eq!(dropped.status, StatusCode::OK, "{}", dropped.body);
    world
        .item(&team.alice, None, "Customers want their money back")
        .await;
    world.index().await;
    let embedded = team.model.embedded().len();
    let bobs = world.session(&team.bob, "desktop").await;

    let claim = world
        .post(
            &team.bob,
            &format!("/v1/items/{claimed}/claim"),
            json!({"session_id": bobs, "areas": []}),
        )
        .await;

    assert_eq!(claim.status, StatusCode::OK, "{}", claim.body);
    assert_eq!(
        claim.body["similar_closed"],
        json!([{
            "item": {
                "id": merged,
                "ref": null,
                "title": "Money back takes a week",
                "link": null,
            },
            "pull_requests": [{"pr": "acme/widgets#12", "state": "open"}],
        }])
    );
    assert_eq!(team.model.embedded().len(), embedded);
}

#[tokio::test]
async fn a_claim_names_at_most_five_similar_closed_items() {
    let team = Team::new().await;
    let world = &team.world;
    for n in 1..=7 {
        let closed = world
            .item(&team.alice, None, &format!("Refund case {n}"))
            .await;
        let dropped = world
            .post(
                &team.alice,
                &format!("/v1/items/{closed}/drop"),
                json!({"reason": "not needed"}),
            )
            .await;
        assert_eq!(dropped.status, StatusCode::OK, "{}", dropped.body);
    }
    let claimed = world
        .item(&team.bob, None, "Refund the duplicate card charge")
        .await;
    world.index().await;
    let session = world.session(&team.bob, "desktop").await;

    let claim = world
        .post(
            &team.bob,
            &format!("/v1/items/{claimed}/claim"),
            json!({"session_id": session, "areas": []}),
        )
        .await;

    assert_eq!(claim.status, StatusCode::OK, "{}", claim.body);
    assert_eq!(
        claim.body["similar_closed"].as_array().unwrap().len(),
        5,
        "{}",
        claim.body
    );
}
