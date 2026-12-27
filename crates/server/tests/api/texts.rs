//! The texts a member saves for themself, through the router and through the browser's door.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use yw_domain::member::Role;

use crate::support::{Person, World, assert_error};
use crate::ui_support::sign_in;

const TEXTS: &str = "/v1/texts";

async fn texts(world: &World, who: &Person) -> Value {
    let read = world.get(who, TEXTS).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    read.body
}

#[tokio::test]
async fn a_member_saves_renames_and_deletes_texts_that_nobody_else_reads() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    let steps = json!({"words": "Steps,\nexpected, actual"});
    let kept = |name: &str| json!({"texts": [{"name": name, "words": "Steps,\nexpected, actual"}]});

    for _ in 0..2 {
        let saved = world.put(&bob, "/v1/texts/Bug-Report", steps.clone()).await;
        assert_eq!((saved.status, saved.body), (StatusCode::OK, json!({})));
    }
    assert_eq!(texts(&world, &bob).await, kept("bug-report"));
    assert_eq!(
        texts(&world, &alice).await,
        json!({"texts": []}),
        "an admin"
    );
    let taken = world
        .put(&bob, "/v1/texts/bug-report", json!({"words": "Other"}))
        .await;
    assert_error(&taken, StatusCode::CONFLICT, "text_name_taken");
    assert_eq!(texts(&world, &bob).await, kept("bug-report"));

    let mut renamed = steps.clone();
    renamed["instead_of"] = json!("bug-report");
    for _ in 0..2 {
        let saved = world.put(&bob, "/v1/texts/defect", renamed.clone()).await;
        assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
        assert_eq!(texts(&world, &bob).await, kept("defect"));
    }
    let gone = world.put(&bob, "/v1/texts/other", renamed).await;
    assert_error(&gone, StatusCode::NOT_FOUND, "not_found");

    for _ in 0..2 {
        let deleted = world.delete(&bob, "/v1/texts/defect").await;
        assert_eq!((deleted.status, deleted.body), (StatusCode::OK, json!({})));
    }
    assert_eq!(texts(&world, &bob).await, json!({"texts": []}));
}

#[tokio::test]
async fn a_text_that_breaks_a_rule_is_refused_by_the_field_that_breaks_it() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    for (path, body, field) in [
        ("/v1/texts/two%20words", json!({"words": "Steps"}), "name"),
        ("/v1/texts/bug", json!({}), "words"),
        ("/v1/texts/bug", json!({"words": "a\u{7}b"}), "words"),
        (
            "/v1/texts/bug",
            json!({"words": "Steps", "instead_of": "two words"}),
            "instead_of",
        ),
    ] {
        let refused = world.put(&alice, path, body.clone()).await;
        assert_error(
            &refused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
        );
        assert_eq!(refused.body["error"]["details"]["field"], field, "{body}");
    }
    let refused = world.delete(&alice, "/v1/texts/two%20words").await;
    assert_error(
        &refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_request",
    );
    assert_eq!(texts(&world, &alice).await, json!({"texts": []}));
}

#[tokio::test]
async fn an_integration_has_no_saved_texts() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let board = world.member(&alice, "board", Role::Importer).await;
    let bug = "/v1/texts/bug";
    for refused in [
        world.get(&board, TEXTS).await,
        world.put(&board, bug, json!({"words": "Steps"})).await,
        world.delete(&board, bug).await,
    ] {
        assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
    }
}

#[tokio::test]
async fn a_page_reads_and_changes_the_texts_of_whoever_is_signed_in() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let browser = sign_in(&world, &alice).await;
    let bug = "/ui/api/texts/bug";
    let body = Some(json!({"words": "Steps"}));
    let saved = browser.script(&world, Method::PUT, bug, body).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
    let read = browser
        .script(&world, Method::GET, "/ui/api/texts", None)
        .await;
    assert_eq!(
        read.body,
        json!({"texts": [{"name": "bug", "words": "Steps"}]})
    );
    assert_eq!(texts(&world, &alice).await, read.body);
    let deleted = browser.script(&world, Method::DELETE, bug, None).await;
    assert_eq!(deleted.status, StatusCode::OK, "{}", deleted.body);
    assert_eq!(texts(&world, &alice).await, json!({"texts": []}));
}
