//! `GET /v1/search` through the real router over a real SQLite file: the items a phrase finds with
//! their state and summary, whether they were matched by meaning, and the size of the answer.

use std::sync::Arc;

use axum::http::StatusCode;
use serde_json::json;

use yw_app::fakes::KeywordEmbedder;
use yw_app::ports::{Meaning, ModelId};

use crate::support::{World, assert_error};

/// Refunds are one meaning, exports another.
const AXES: &[&[&str]] = &[&["refund", "money back"], &["export", "download"]];

/// The most bytes one answer of a list holds.
const LIST_LIMIT: usize = 16 * 1024;

#[tokio::test]
async fn a_search_answers_the_items_found_with_their_state_and_summary_matched_by_meaning() {
    let model = Arc::new(KeywordEmbedder::new(
        ModelId::new("tiny-model", "1").unwrap(),
        AXES,
    ));
    let world = World::with_meaning(Meaning::On(model)).await;
    let alice = world.project("acme", "alice").await;
    let refunds = world
        .post(
            &alice,
            "/v1/items",
            json!({"title": "Refunds arrive a week late", "summary": "Customers wait"}),
        )
        .await;
    let refunds = refunds.body["item"]["id"].as_u64().unwrap();
    world.index().await;

    let found = world
        .get(&alice, "/v1/search?q=give%20the%20money%20back&limit=10")
        .await;

    assert_eq!(found.status, StatusCode::OK, "{}", found.body);
    assert_eq!(found.body["meaning"], "on");
    assert_eq!(found.body["shrunk"], false);
    let hit = &found.body["items"][0];
    assert_eq!(
        json!([
            hit["id"],
            hit["ref"],
            hit["title"],
            hit["status"],
            hit["stage"],
            hit["summary"]
        ]),
        json!([
            refunds,
            null,
            "Refunds arrive a week late",
            "open",
            "open",
            "Customers wait"
        ])
    );
    assert!(hit["score"].is_f64());
}

#[tokio::test]
async fn without_a_model_a_search_says_meaning_is_off_and_shows_the_starts_of_summaries_in_sixteen_kibibytes()
 {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    for n in 0..12 {
        let title = format!("refund {n} {}", "€".repeat(190));
        let created = world
            .post(
                &alice,
                "/v1/items",
                json!({"title": title, "summary": "€".repeat(8000)}),
            )
            .await;
        assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    }
    world.index().await;

    let found = world.get(&alice, "/v1/search?q=refund&limit=10").await;

    assert_eq!(found.status, StatusCode::OK, "{}", found.body);
    assert_eq!(found.body["meaning"], "off");
    assert_eq!(found.body["shrunk"], true);
    let items = found.body["items"].as_array().unwrap();
    assert!(items.len() > 1 && items.len() < 10, "{}", items.len());
    assert_eq!(items[0]["summary"], format!("{}…", "€".repeat(600)));
    assert!(serde_json::to_vec(&found.body).unwrap().len() <= LIST_LIMIT);
}

#[tokio::test]
async fn a_search_asks_for_ten_items_at_most() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;

    let refused = world.get(&alice, "/v1/search?q=refund&limit=11").await;

    assert_error(
        &refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
}
