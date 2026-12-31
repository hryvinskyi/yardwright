use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use time::Duration;

use yw_domain::member::Role;

use crate::support::{Answer, Person, World, assert_error, two_repositories};

const FIRST: &str = "r-000000000001";
const SECOND: &str = "r-000000000002";

async fn run_session(world: &World, who: &Person, run: &str) -> u64 {
    let answer = world
        .post(
            who,
            "/v1/sessions",
            json!({"host": "laptop", "label": format!("laptop/{run}"), "agent": "cli"}),
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    answer.body["session_id"].as_u64().unwrap()
}

async fn take(world: &World, who: &Person, session: u64, item: u64) {
    take_of(world, who, "c0ffee42", session, item).await;
}

async fn take_of(world: &World, who: &Person, pool: &str, session: u64, item: u64) {
    let answer = world
        .post(
            who,
            "/v1/worktrees/take",
            json!({"session_id": session, "machine": "0123456789abcdef0123456789abcdef",
                "pool": pool, "names": ["worktree1", "worktree2"],
                "purpose": "Update billing", "item": item}),
        )
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.body["outcome"], "took", "{}", answer.body);
}

async fn claim(world: &World, who: &Person, session: u64, item: u64, run: &str) -> Answer {
    world
        .post(
            who,
            &format!("/v1/items/{item}/claim-for-run"),
            json!({"session_id": session, "run": run, "areas": ["api:billing"]}),
        )
        .await
}

#[tokio::test]
async fn a_signed_in_person_can_discover_what_the_server_does_for_runs() {
    let world = World::new().await;
    let who = world.project("acme", "alice").await;
    let path = "/v1/runs/capabilities";
    let answer = world.get(&who, path).await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.body, json!({"pool": true, "sessions": true}));
    let unauthenticated = world.call(Method::GET, path, None, None).await;
    assert_eq!(unauthenticated.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_run_claim_requires_its_named_session_and_a_live_hold_for_the_item() {
    let world = World::new().await;
    let who = world.project("acme", "alice").await;
    world.settings(&who, two_repositories()).await;
    let item = world.item(&who, None, "Update invoice totals").await;
    let other = world.item(&who, None, "Update refunds").await;
    let session = run_session(&world, &who, FIRST).await;
    let no_hold = claim(&world, &who, session, item, FIRST).await;
    assert_error(&no_hold, StatusCode::CONFLICT, "run_worktree_required");
    take(&world, &who, session, item).await;
    let wrong_key = claim(&world, &who, session, item, SECOND).await;
    assert_error(&wrong_key, StatusCode::CONFLICT, "run_session_mismatch");
    let other_item = claim(&world, &who, session, other, FIRST).await;
    assert_error(&other_item, StatusCode::CONFLICT, "run_worktree_required");
    world.fakes.clock.advance(Duration::days(1));
    let silent = claim(&world, &who, session, item, FIRST).await;
    assert_error(&silent, StatusCode::CONFLICT, "run_worktree_required");
}

#[tokio::test]
async fn run_and_plain_renewals_cannot_move_a_run_claim_to_another_session() {
    let world = World::new().await;
    let who = world.project("acme", "alice").await;
    world.settings(&who, two_repositories()).await;
    let item = world.item(&who, None, "Update invoice totals").await;
    let first = run_session(&world, &who, FIRST).await;
    let second = run_session(&world, &who, SECOND).await;
    take(&world, &who, first, item).await;
    take(&world, &who, second, item).await;
    let started = claim(&world, &who, first, item, FIRST).await;
    assert_eq!(started.status, StatusCode::OK, "{}", started.body);
    assert_eq!(started.body["claim"]["run"], FIRST);

    let stolen = claim(&world, &who, second, item, SECOND).await;
    assert_error(&stolen, StatusCode::CONFLICT, "run_claim_conflict");
    let plain = world
        .post(
            &who,
            &format!("/v1/items/{item}/claim"),
            json!({"session_id": second}),
        )
        .await;
    assert_error(&plain, StatusCode::CONFLICT, "run_claim_conflict");
    let renewed = claim(&world, &who, first, item, FIRST).await;
    assert_eq!(renewed.status, StatusCode::OK, "{}", renewed.body);
    assert_eq!(renewed.body["outcome"], "renewed");
    assert_eq!(renewed.body["claim"]["session_id"], first);
    assert_eq!(renewed.body["claim"]["run"], FIRST);
}

#[tokio::test]
async fn concurrent_runs_can_hold_the_same_area_but_an_edit_touches_only_its_run_claim() {
    let world = World::new().await;
    let who = world.project("acme", "alice").await;
    world.settings(&who, two_repositories()).await;
    let a = world.item(&who, None, "Update invoice totals").await;
    let b = world.item(&who, None, "Update refunds").await;
    let first = run_session(&world, &who, FIRST).await;
    let second = run_session(&world, &who, SECOND).await;
    let mut before = Vec::new();
    for (item, session, run) in [(a, first, FIRST), (b, second, SECOND)] {
        take(&world, &who, session, item).await;
        let started = claim(&world, &who, session, item, run).await;
        assert_eq!(started.status, StatusCode::OK, "{}", started.body);
        assert_eq!(started.body["claim"]["areas"], json!(["api:billing"]));
        before.push(started.body["claim"]["last_seen"].clone());
        world.fakes.clock.advance(Duration::SECOND);
    }
    let edited = world
        .post(
            &who,
            "/v1/edit-check",
            json!({"session_id": first, "repo": "api", "paths": ["src/billing/invoice.rs"],
                "reserve": true}),
        )
        .await;
    assert_eq!(edited.status, StatusCode::OK, "{}", edited.body);
    assert_eq!(edited.body["verdicts"][0]["verdict"], "allowed");
    let a = world.get(&who, &format!("/v1/items/{a}")).await;
    let b = world.get(&who, &format!("/v1/items/{b}")).await;
    assert_ne!(a.body["claim"]["last_seen"], before[0]);
    assert_eq!(b.body["claim"]["last_seen"], before[1]);
}

const PULL: &str = "acme/api#12";

/// The claim of `who` on a new item, in review with [`PULL`]: the item and the claim.
async fn in_review(world: &World, who: &Person) -> (u64, Value) {
    let item = world.item(who, None, "Update invoice totals").await;
    let session = world.session(who, "laptop").await;
    let claimed = world
        .post(
            who,
            &format!("/v1/items/{item}/claim"),
            json!({"session_id": session, "areas": ["api:billing"]}),
        )
        .await;
    assert_eq!(claimed.status, StatusCode::OK, "{}", claimed.body);
    let review = world
        .post(
            who,
            &format!("/v1/items/{item}/review"),
            json!({"pr": PULL, "head": "alice/42-round"}),
        )
        .await;
    assert_eq!(review.status, StatusCode::OK, "{}", review.body);
    (item, review.body["claim"].clone())
}

/// Asks for the claim `seen` on the item for the run [`FIRST`], which works in a pool.
async fn take_on(world: &World, who: &Person, session: u64, item: u64, seen: &Value) -> Answer {
    world
        .post(
            who,
            &format!("/v1/items/{item}/claim/take-on"),
            json!({"session_id": session, "run": FIRST, "in_pool": true, "pr": PULL,
                "claimed_at": seen["claimed_at"], "renewed_at": seen["renewed_at"]}),
        )
        .await
}

#[tokio::test]
async fn a_claim_in_review_passes_to_a_run_of_a_pool_and_back_and_its_member_claims_it_again() {
    let world = World::new().await;
    let who = world.project("acme", "alice").await;
    world.settings(&who, two_repositories()).await;
    let (item, given) = in_review(&world, &who).await;
    let session = run_session(&world, &who, FIRST).await;
    let no_tree = take_on(&world, &who, session, item, &given).await;
    assert_error(&no_tree, StatusCode::CONFLICT, "run_worktree_required");
    take(&world, &who, session, item).await;
    world.fakes.clock.advance(Duration::MINUTE);

    let taken = take_on(&world, &who, session, item, &given).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    let run_of = |answer: &Answer| answer.body["claim"]["run"].clone();
    let kept = |claim: &Value| {
        ["areas", "claimed_at", "state", "review", "branches"].map(|field| claim[field].clone())
    };
    assert_eq!(run_of(&taken), FIRST);
    assert_eq!(kept(&taken.body["claim"]), kept(&given));

    let back = format!("/v1/items/{item}/claim/pass-back");
    let body = json!({"run": FIRST, "claimed_at": given["claimed_at"]});
    for _ in 0..2 {
        let returned = world.post(&who, &back, body.clone()).await;
        assert_eq!(returned.status, StatusCode::OK, "{}", returned.body);
        assert_eq!(run_of(&returned), Value::Null);
        assert_eq!(kept(&returned.body["claim"]), kept(&given));
    }
    let path = format!("/v1/items/{item}/claim");
    let shell = world.session(&who, "laptop").await;
    let again = world.post(&who, &path, json!({"session_id": shell})).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(kept(&again.body["claim"]), kept(&given));

    let history = world.get(&who, &format!("/v1/items/{item}/history")).await;
    let passes: Vec<&Value> = history.body["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|event| event["kind"] == "claim_passed")
        .map(|event| &event["payload"]["to"])
        .collect();
    assert_eq!(passes, ["member", "run"], "newest first");
}

#[tokio::test]
async fn a_claim_passes_neither_to_nor_from_the_run_of_a_member_who_does_not_hold_it() {
    let world = World::new().await;
    let alice = world.project("acme", "alice").await;
    world.settings(&alice, two_repositories()).await;
    let bob = world.member(&alice, "bob", Role::Member).await;
    let (item, given) = in_review(&world, &alice).await;
    let session = run_session(&world, &bob, FIRST).await;
    take(&world, &bob, session, item).await;
    let taken = take_on(&world, &bob, session, item, &given).await;
    let back = world
        .post(
            &bob,
            &format!("/v1/items/{item}/claim/pass-back"),
            json!({"run": FIRST, "claimed_at": given["claimed_at"]}),
        )
        .await;
    for refused in [&taken, &back] {
        assert_error(refused, StatusCode::FORBIDDEN, "not_holder");
        assert_eq!(refused.body["error"]["details"]["holder"], "alice");
    }
    let stands = world.get(&alice, &format!("/v1/items/{item}")).await;
    assert_eq!(stands.body["claim"], given);
}

#[tokio::test]
async fn a_run_that_took_one_claim_on_takes_on_no_other() {
    let world = World::new().await;
    let who = world.project("acme", "alice").await;
    world.settings(&who, two_repositories()).await;
    let session = run_session(&world, &who, FIRST).await;
    let (first, given) = in_review(&world, &who).await;
    let (second, other) = in_review(&world, &who).await;
    for (pool, item) in [("c0ffee42", first), ("c0ffee43", second)] {
        take_of(&world, &who, pool, session, item).await;
    }
    let taken = take_on(&world, &who, session, first, &given).await;
    assert_eq!(taken.status, StatusCode::OK, "{}", taken.body);
    let refused = take_on(&world, &who, session, second, &other).await;
    assert_error(&refused, StatusCode::CONFLICT, "run_claim_conflict");
}
