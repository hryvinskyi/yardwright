//! What a caller that predates pages and evidence is answered: the whole list in the shape it
//! always had, unless it asks for a page or names a client that reads pages; and a completion whose
//! body carries the session it was sent from.

use std::collections::BTreeSet;

use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};

use crate::support::{Answer, PEER, Person, World, assert_error, request};

/// Another program's agent, which names no `yw` version.
const FORGE: &str = "tracker-sync/1.4";
/// The last client before pages.
const BEFORE_PAGES: &str = "yw/0.2.9";
/// The last client before subtasks.
const BEFORE_SUBTASKS: &str = "yw/0.7.1";
/// The first client that reads pages.
const READS_PAGES: &str = "yw/0.3.0";

/// More items than one page holds unless asked otherwise.
const ITEMS: usize = 25;

async fn get_as(world: &World, who: &Person, path: &str, agent: &str) -> Answer {
    let mut request = request(Method::GET, path, Some(&who.token), None);
    request
        .headers_mut()
        .insert(header::USER_AGENT, agent.parse().unwrap());
    world.send(request, PEER).await
}

fn keys(answer: &Answer) -> BTreeSet<&str> {
    answer
        .body
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

fn count(list: &Value) -> usize {
    list.as_array().unwrap().len()
}

/// alice's project with [`ITEMS`] items, each claimed by alice when `claimed`.
async fn project(claimed: bool) -> (World, Person) {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let session = world.session(&alice, "desk").await;
    for number in 1..=ITEMS {
        let item = world
            .item(&alice, Some(&format!("gh:acme/api#{number}")), "Work")
            .await;
        if claimed {
            let claim = world
                .post(
                    &alice,
                    &format!("/v1/items/{item}/claim"),
                    json!({"session_id": session}),
                )
                .await;
            assert_eq!(claim.status, StatusCode::OK, "{}", claim.body);
        }
    }
    (world, alice)
}

#[tokio::test]
async fn a_holders_items_come_whole_unless_a_page_is_asked_for_or_the_client_reads_pages() {
    let (world, alice) = project(true).await;
    let held = "/v1/items?status=claimed&holder=alice";

    for agent in [FORGE, BEFORE_PAGES] {
        let whole = get_as(&world, &alice, held, agent).await;
        assert_eq!(whole.status, StatusCode::OK, "{}", whole.body);
        assert_eq!(count(&whole.body["items"]), ITEMS, "{agent}");
        assert_eq!(keys(&whole), BTreeSet::from(["items"]), "{agent}");
    }

    let first = get_as(&world, &alice, held, READS_PAGES).await;
    assert_eq!(count(&first.body["items"]), 20);
    let cursor = first.body["next"].as_str().unwrap().to_owned();

    let limited = get_as(&world, &alice, &format!("{held}&limit=5"), FORGE).await;
    assert_eq!(count(&limited.body["items"]), 5);
    assert!(limited.body["next"].is_string(), "{}", limited.body);

    let rest = get_as(&world, &alice, &format!("{held}&cursor={cursor}"), FORGE).await;
    assert_eq!(count(&rest.body["items"]), ITEMS - 20);
    assert_eq!(rest.body["next"], Value::Null);
}

#[tokio::test]
async fn the_ready_list_comes_whole_to_a_client_before_pages_and_paged_to_one_that_reads_them() {
    let (world, alice) = project(false).await;

    let whole = get_as(&world, &alice, "/v1/ready", BEFORE_PAGES).await;
    assert_eq!(whole.status, StatusCode::OK, "{}", whole.body);
    assert_eq!(count(&whole.body["ready"]), ITEMS);
    assert_eq!(keys(&whole), BTreeSet::from(["excluded", "ready"]));

    let paged = get_as(&world, &alice, "/v1/ready", READS_PAGES).await;
    assert_eq!(count(&paged.body["ready"]), 20);
    assert!(paged.body["next"].is_string(), "{}", paged.body);
}

#[tokio::test]
async fn an_items_history_leaves_out_for_a_client_before_subtasks_what_it_cannot_read() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let parent = world.item(&alice, None, "Refunds").await;
    let item = world.item(&alice, None, "Export totals").await;
    let edited = world
        .call(
            Method::PATCH,
            &format!("/v1/items/{item}"),
            Some(&alice.token),
            Some(json!({"parent": parent, "reason": "split up"})),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);

    let kinds = |answer: &Answer| -> Vec<String> {
        let events = answer.body["events"].as_array().unwrap();
        let kind = |event: &Value| event["kind"].as_str().unwrap().to_owned();
        events.iter().map(kind).collect()
    };
    let path = format!("/v1/items/{item}/history?limit=1");
    let current = get_as(&world, &alice, &path, FORGE).await;
    assert_eq!(kinds(&current), ["item_changed"]);
    let old = get_as(&world, &alice, &path, BEFORE_SUBTASKS).await;
    assert_eq!(kinds(&old), [""; 0], "{}", old.body);
    let next = old.body["next"].as_str().unwrap();
    let rest = get_as(
        &world,
        &alice,
        &format!("{path}&cursor={next}"),
        BEFORE_SUBTASKS,
    )
    .await;
    assert_eq!(kinds(&rest), ["item_created"], "the page after goes on");
}

#[tokio::test]
async fn a_completion_may_name_its_session_and_a_field_no_completion_takes_is_refused() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    let session = world.session(&alice, "desk").await;
    let mut items = Vec::new();
    for number in 1..=2 {
        let item = world
            .item(&alice, Some(&format!("gh:acme/api#{number}")), "Work")
            .await;
        let claim = world
            .post(
                &alice,
                &format!("/v1/items/{item}/claim"),
                json!({"session_id": session}),
            )
            .await;
        assert_eq!(claim.status, StatusCode::OK, "{}", claim.body);
        items.push(item);
    }

    let named = world
        .post(
            &alice,
            &format!("/v1/items/{}/done", items[0]),
            json!({"session_id": session}),
        )
        .await;
    assert_eq!(named.status, StatusCode::OK, "{}", named.body);

    let made_up = world
        .post(
            &alice,
            &format!("/v1/items/{}/done", items[1]),
            json!({"finished_by": "alice"}),
        )
        .await;
    assert_error(&made_up, StatusCode::BAD_REQUEST, "invalid_json");
}
