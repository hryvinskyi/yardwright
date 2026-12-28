//! The labels of a project and of its items, through the router and through the browser's door.

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};

use yw_domain::member::Role;

use crate::support::{Answer, Person, World, assert_error};
use crate::ui_support::sign_in;

const LABELS: &str = "/v1/labels";

async fn labels(world: &World, who: &Person) -> Value {
    let read = world.get(who, LABELS).await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    read.body["labels"].clone()
}

async fn save(world: &World, who: &Person, body: Value) {
    let saved = world.put(who, LABELS, body).await;
    assert_eq!((saved.status, saved.body), (StatusCode::OK, json!({})));
}

async fn create(world: &World, who: &Person, title: &str, labels: &[&str]) -> u64 {
    let body = json!({"title": title, "labels": labels});
    let created = world.post(who, "/v1/items", body).await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    created.body["item"]["id"].as_u64().unwrap()
}

async fn edit(world: &World, who: &Person, item: u64, mut change: Value) -> Answer {
    change["reason"] = json!("sorted");
    let path = format!("/v1/items/{item}");
    let token = Some(who.token.as_str());
    world.call(Method::PATCH, &path, token, Some(change)).await
}

/// The titles of the items the list answers `query` with.
async fn listed(world: &World, who: &Person, query: &str) -> Vec<String> {
    let page = world.get(who, &format!("/v1/items?{query}")).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let items = page.body["items"].as_array().unwrap();
    let titles = items.iter().map(|item| item["title"].as_str().unwrap());
    titles.map(str::to_owned).collect()
}

#[tokio::test]
async fn a_label_a_member_saves_renames_and_deletes_is_so_for_the_whole_project() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    let board = world.member(&alice, "board", Role::Importer).await;
    save(&world, &bob, json!({"name": "Area/UI", "colour": "red"})).await;
    save(&world, &bob, json!({"name": "docs"})).await;
    create(&world, &bob, "Align the totals", &["area/ui"]).await;
    let kept = |called: &str| {
        json!([
            {"name": called, "colour": "red", "items": 1},
            {"name": "docs", "colour": "gray", "items": 0},
        ])
    };
    assert_eq!(labels(&world, &board).await, kept("area/ui"));

    let taken = json!({"name": "docs", "instead_of": "area/ui"});
    let taken = world.put(&alice, LABELS, taken).await;
    assert_error(&taken, StatusCode::CONFLICT, "label_name_taken");
    let gone = json!({"name": "design", "instead_of": "bug"});
    let gone = world.put(&alice, LABELS, gone).await;
    assert_error(&gone, StatusCode::NOT_FOUND, "not_found");
    let renamed = json!({"name": "a/b c", "instead_of": "area/ui"});
    save(&world, &alice, renamed).await;
    assert_eq!(labels(&world, &bob).await, kept("a/b c"));

    let deleted = world.delete(&bob, "/v1/labels?name=a%2Fb%20c").await;
    assert_eq!(
        (deleted.status, deleted.body),
        (StatusCode::OK, json!({"items": 1}))
    );
    let left = json!([{"name": "docs", "colour": "gray", "items": 0}]);
    assert_eq!(labels(&world, &alice).await, left);
    for refused in [
        world.put(&board, LABELS, json!({"name": "bug"})).await,
        world.delete(&board, "/v1/labels?name=docs").await,
        world
            .post(
                &board,
                "/v1/items",
                json!({"title": "A", "labels": ["docs"]}),
            )
            .await,
    ] {
        assert_error(&refused, StatusCode::FORBIDDEN, "forbidden");
    }
    assert_eq!(labels(&world, &alice).await, left);
}

#[tokio::test]
async fn labels_that_break_a_rule_are_refused_by_the_field_that_breaks_it() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let many: Vec<String> = (0..21).map(|n| format!("n{n}")).collect();
    for name in &many {
        save(&world, &alice, json!({"name": name})).await;
    }
    let item = create(&world, &alice, "Align the totals", &["n0"]).await;
    let saves = |body| world.put(&alice, LABELS, body);
    let creates = |body| world.post(&alice, "/v1/items", body);
    for (refused, field) in [
        (saves(json!({"colour": "red"})).await, "name"),
        (saves(json!({"name": "none"})).await, "name"),
        (
            saves(json!({"name": "a", "colour": "#f00"})).await,
            "colour",
        ),
        (
            saves(json!({"name": "a", "instead_of": "?"})).await,
            "instead_of",
        ),
        (world.delete(&alice, LABELS).await, "name"),
        (
            creates(json!({"title": "A", "labels": ["?"]})).await,
            "labels",
        ),
        (
            creates(json!({"title": "A", "labels": many})).await,
            "labels",
        ),
        (
            edit(&world, &alice, item, json!({"add_labels": many})).await,
            "add_labels",
        ),
        (
            edit(&world, &alice, item, json!({"remove_labels": ["?"]})).await,
            "remove_labels",
        ),
        (
            edit(
                &world,
                &alice,
                item,
                json!({"add_labels": ["n1"], "remove_labels": ["n1"]}),
            )
            .await,
            "remove_labels",
        ),
        (world.get(&alice, "/v1/items?label=bug,").await, "label"),
    ] {
        assert_error(
            &refused,
            StatusCode::UNPROCESSABLE_ENTITY,
            "invalid_request",
        );
        assert_eq!(refused.body["error"]["details"]["field"], field);
    }
}

#[tokio::test]
async fn an_item_shows_its_labels_wherever_it_is_read_and_is_found_by_them() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    for name in ["bug", "docs", "ui"] {
        save(&world, &alice, json!({"name": name})).await;
    }
    let totals = create(&world, &alice, "Align the totals", &["ui", "bug"]).await;
    create(&world, &alice, "Explain the totals", &["docs"]).await;
    create(&world, &alice, "Export the totals", &[]).await;

    let change = json!({"add_labels": ["docs"], "remove_labels": ["ui", "gone"]});
    let edited = edit(&world, &bob, totals, change).await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    let now = json!(["bug", "docs"]);
    assert_eq!(edited.body["item"]["labels"], now);
    assert_eq!(
        edited.body["changes"],
        json!([{"field": "labels", "before": "bug, ui", "after": "bug, docs"}])
    );
    let shown = world.get(&bob, &format!("/v1/items/{totals}")).await;
    assert_eq!(shown.body["context"]["labels"], now);
    let list = world.get(&bob, "/v1/items?label=bug").await;
    assert_eq!(list.body["items"][0]["labels"], now);

    let unknown = edit(&world, &bob, totals, json!({"add_labels": ["bgu"]})).await;
    assert_error(&unknown, StatusCode::UNPROCESSABLE_ENTITY, "unknown_label");
    assert_eq!(
        unknown.body["error"]["details"],
        json!({"label": "bgu", "labels": ["bug", "docs", "ui"]})
    );

    for (query, titles) in [
        (
            "label=docs",
            ["Align the totals", "Explain the totals"].as_slice(),
        ),
        ("label=bug,None", &["Align the totals", "Export the totals"]),
        ("label=ui", &[]),
        ("label=gone", &[]),
    ] {
        assert_eq!(listed(&world, &bob, query).await, titles, "{query}");
    }

    let sent = |label: &str| json!({"ref": "gh:acme/widgets#42", "title": "A", "labels": [label]});
    let made = world.post(&bob, "/v1/items", sent("bug")).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let found = world.post(&bob, "/v1/items", sent("ui")).await;
    assert_eq!(found.status, StatusCode::OK, "{}", found.body);
    assert_eq!(found.body["labels"], json!(["bug"]), "it keeps its own");
}

#[tokio::test]
async fn a_page_reads_and_changes_the_labels_as_whoever_is_signed_in() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let browser = sign_in(&world, &alice).await;
    let path = "/ui/api/labels";
    let body = Some(json!({"name": "bug"}));
    let saved = browser.script(&world, Method::PUT, path, body).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
    let read = browser.script(&world, Method::GET, path, None).await;
    assert_eq!(
        read.body["labels"],
        json!([{"name": "bug", "colour": "gray", "items": 0}])
    );
    assert_eq!(read.body["labels"], labels(&world, &alice).await);
    let named = "/ui/api/labels?name=bug";
    let deleted = browser.script(&world, Method::DELETE, named, None).await;
    assert_eq!(deleted.status, StatusCode::OK, "{}", deleted.body);
    assert_eq!(labels(&world, &alice).await, json!([]));
}
