use axum::http::StatusCode;
use serde_json::{Value, json};
use time::Duration;

use super::Team;
use crate::support::Answer;

const PR: &str = "acme/api#7";
const CHECKED: &str = "Checked commit 1111111111111111111111111111111111111111.";

async fn item(team: &Team) -> Value {
    team.world
        .get(&team.bob, &format!("/v1/items/{}", team.item))
        .await
        .body
}

async fn handoff(team: &Team, claimed_at: &Value) -> Answer {
    team.world
        .post(
            &team.bob,
            &format!("/v1/items/{}/review/run", team.item),
            json!({"claimed_at": claimed_at, "pr": PR, "head": "bob/run"}),
        )
        .await
}

async fn settle(team: &Team, claimed_at: &Value, base: &str) -> Answer {
    team.world.post(
        &team.bob, &format!("/v1/items/{}/review/run/settle", team.item),
        json!({"claimed_at": claimed_at, "pr": PR, "state": "merged", "base": base, "evidence": CHECKED}),
    ).await
}

#[tokio::test]
async fn an_existing_merge_recovers_the_handoff_and_records_the_checks_once() {
    let team = Team::new().await;
    let claimed_at = item(&team).await["claim"]["claimed_at"].clone();
    assert_eq!(
        team.review(&team.bob, PR, false).await.status,
        StatusCode::OK
    );
    assert_eq!(team.merged(PR).await.status, StatusCode::OK);
    assert!(item(&team).await["claim"].is_null());

    let recovered = handoff(&team, &claimed_at).await;
    assert_eq!(recovered.status, StatusCode::OK, "{}", recovered.body);
    for _ in 0..2 {
        let settled = settle(&team, &claimed_at, "main").await;
        assert_eq!(settled.status, StatusCode::OK, "{}", settled.body);
    }
    let completed = item(&team).await;
    assert_eq!(completed["item"]["status"], "done");
    let evidence = completed["context"]["evidence"].as_array().unwrap();
    assert_eq!(evidence.len(), 1);
    assert!(evidence[0].to_string().contains(CHECKED));
}

#[tokio::test]
async fn a_merge_to_an_unprotected_branch_returns_the_original_claim_to_work() {
    let team = Team::new().await;
    let claimed_at = item(&team).await["claim"]["claimed_at"].clone();
    assert_eq!(
        team.review(&team.bob, PR, false).await.status,
        StatusCode::OK
    );
    let settled = settle(&team, &claimed_at, "feature").await;
    assert_eq!(settled.status, StatusCode::OK, "{}", settled.body);
    let current = item(&team).await;
    assert_eq!(current["claim"]["state"], "working");
    assert_eq!(current["claim"]["claimed_at"], claimed_at);
    assert_eq!(current["context"]["evidence"], json!([]));
}

#[tokio::test]
async fn tracker_settlement_with_more_to_follow_recovers_without_reopening_the_review() {
    let team = Team::new().await;
    let claimed_at = item(&team).await["claim"]["claimed_at"].clone();
    assert_eq!(
        team.review(&team.bob, PR, true).await.status,
        StatusCode::OK
    );
    assert_eq!(team.merged(PR).await.status, StatusCode::OK);
    let current = item(&team).await;
    assert_eq!(current["claim"]["state"], "working");
    let recovered = handoff(&team, &claimed_at).await;
    assert_eq!(recovered.status, StatusCode::OK, "{}", recovered.body);
    let settled = settle(&team, &claimed_at, "main").await;
    assert_eq!(settled.status, StatusCode::OK, "{}", settled.body);
    assert_eq!(item(&team).await["claim"], current["claim"]);
}

#[tokio::test]
async fn a_replacement_claim_is_not_completed_even_if_it_records_the_same_pull_request() {
    replacement_claim(Duration::seconds(1)).await;
}

#[tokio::test]
async fn two_claims_started_at_the_same_instant_leave_the_identity_ambiguous() {
    replacement_claim(Duration::ZERO).await;
}

async fn replacement_claim(wait: Duration) {
    let team = Team::new().await;
    let original = item(&team).await["claim"]["claimed_at"].clone();
    assert_eq!(
        team.review(&team.bob, PR, false).await.status,
        StatusCode::OK
    );
    let released = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{}/release", team.item),
            json!({}),
        )
        .await;
    assert_eq!(released.status, StatusCode::OK);
    team.world.fakes.clock.advance(wait);
    let session = team.world.session(&team.bob, "other-desk").await;
    let renewed = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{}/claim", team.item),
            json!({"session_id": session, "areas": []}),
        )
        .await;
    assert_eq!(renewed.status, StatusCode::OK);
    assert_eq!(
        team.review(&team.bob, PR, false).await.status,
        StatusCode::OK
    );
    let current = item(&team).await;
    assert_eq!(current["claim"]["claimed_at"] == original, wait.is_zero());
    let settlement = settle(&team, &original, "main").await;
    assert_eq!(
        settlement.status,
        StatusCode::CONFLICT,
        "{}",
        settlement.body
    );
    assert_eq!(item(&team).await["claim"], current["claim"]);
}

#[tokio::test]
async fn a_dropped_pull_request_has_no_authoritative_end() {
    let team = Team::new().await;
    let claimed_at = item(&team).await["claim"]["claimed_at"].clone();
    assert_eq!(
        team.review(&team.bob, PR, false).await.status,
        StatusCode::OK
    );
    let dropped = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{}/review/drop", team.item),
            json!({"pr": PR}),
        )
        .await;
    assert_eq!(dropped.status, StatusCode::OK, "{}", dropped.body);
    let settled = settle(&team, &claimed_at, "main").await;
    assert_eq!(settled.status, StatusCode::CONFLICT, "{}", settled.body);
    assert_eq!(item(&team).await["claim"]["state"], "working");
}
