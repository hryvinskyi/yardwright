use super::*;

#[tokio::test]
async fn run_handoff_verifies_the_current_claims_managed_owner() {
    let team = team().await;
    let world = &team.world;
    let who = &team.alice;
    world.settings(who, two_repositories()).await;
    let item = world.item(who, None, "Update invoice totals").await;
    let run = "r-000000000003";
    let owner = session(world, who, "laptop", &format!("laptop/{run}")).await;
    took(&take(world, who, owner, json!({"item": item})).await);
    let claim = world
        .post(
            who,
            &format!("/v1/items/{item}/claim-for-run"),
            json!({"session_id": owner, "run": run}),
        )
        .await;
    assert_eq!(claim.status, StatusCode::OK, "{}", claim.body);
    let path = format!("/v1/items/{item}/review/run");
    let mut report = json!({"claimed_at": claim.body["claim"]["claimed_at"],
        "pr": "acme/api#7", "head": "alice/managed"});
    let related = world.post(who, &path, report.clone()).await;
    assert_error(&related, StatusCode::CONFLICT, "run_review_changed");
    report["run"] = json!("r-000000000004");
    let wrong = world.post(who, &path, report.clone()).await;
    assert_error(&wrong, StatusCode::CONFLICT, "run_review_changed");
    report["run"] = json!(run);
    let approved = world.post(who, &path, report.clone()).await;
    assert_eq!(approved.status, StatusCode::OK, "{}", approved.body);
    assert_eq!(approved.body["acknowledged"], true);

    let worker = world.member(who, "worker", Role::Importer).await;
    let merged = world
        .post(
            &worker,
            "/v1/prs/merged",
            json!({
                "pr":"acme/api#7","base":"main","merged_at":"2026-03-02T10:00:00Z",
                "files":["src/billing/round.rs"]
            }),
        )
        .await;
    assert_eq!(merged.status, StatusCode::OK, "{}", merged.body);
    report["run"] = json!("r-000000000004");
    let replay = world.post(who, &path, report.clone()).await;
    assert_eq!(replay.status, StatusCode::OK, "{}", replay.body);
    assert_eq!(replay.body["acknowledged"], true);
}
