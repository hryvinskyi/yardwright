use super::*;

async fn moved_base_notices(team: &Team, who: &Person) -> usize {
    team.told(who)
        .await
        .iter()
        .filter(|(_, body)| body.starts_with("Base moved:"))
        .count()
}

#[tokio::test]
async fn run_settlement_leaves_the_merge_and_its_radar_notices_to_the_importer() {
    let team = Team::new().await;
    on_branches(&team).await;
    share_a_file(&team).await;
    let cara = team.world.member(&team.alice, "cara", Role::Member).await;
    let session = team.world.session(&cara, "desktop").await;
    let item = team
        .world
        .item(&cara, Some("gh:acme/api#3"), "Search")
        .await;
    let claim = team
        .world
        .post(
            &cara,
            &format!("/v1/items/{item}/claim"),
            json!({"session_id": session}),
        )
        .await;
    assert_eq!(claim.status, StatusCode::OK, "{}", claim.body);
    let beat = team
        .world
        .post(
            &cara,
            "/v1/heartbeat",
            json!({"session_id": session, "checkout": checkout_of(session),
                   "repo": "api", "branch": "cara/search"}),
        )
        .await;
    assert_eq!(beat.status, StatusCode::OK, "{}", beat.body);
    let footprint = team
        .footprint(
            item,
            json!({"repo": "api", "branch": "cara/search", "base": "main",
                   "base_at": "2026-03-02T08:30:00Z", "base_sha": "abcd2345",
                   "paths": ["config/app.yaml"]}),
        )
        .await;
    assert_eq!(footprint.status, StatusCode::OK, "{}", footprint.body);

    let pr = "acme/api#9";
    let review = team
        .world
        .post(
            &team.bob,
            &format!("/v1/items/{}/review", team.bobs),
            json!({"pr": pr, "head": BRANCHES[1]}),
        )
        .await;
    assert_eq!(review.status, StatusCode::OK, "{}", review.body);
    let settle_path = format!("/v1/items/{}/review/run/settle", team.bobs);
    let settlement = json!({"pr":pr, "claimed_at":review.body["claim"]["claimed_at"],
        "state":"merged", "base":"main", "merged_at":"2026-03-02T08:00:00Z",
        "evidence":"Checked commit 1111111111111111111111111111111111111111."});
    let moved = || async {
        let status = team.world.get(&team.alice, "/v1/status").await;
        status.body["overlaps"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|overlap| overlap["kind"] == "main_moved" && overlap["pr"] == pr)
            .map(|overlap| overlap["items"][0]["id"].as_u64().unwrap())
            .collect::<Vec<_>>()
    };
    let pending = team
        .world
        .post(&team.bob, &settle_path, settlement.clone())
        .await;
    assert_eq!(
        moved().await,
        Vec::<u64>::new(),
        "a member's report cannot move the base"
    );
    assert_eq!(moved_base_notices(&team, &team.alice).await, 0);
    assert_error(&pending, StatusCode::CONFLICT, "run_merge_pending");

    let reported = team
        .world
        .post(
            &team.worker,
            "/v1/prs/merged",
            json!({"pr":pr, "base":"main", "merged_at":"2026-03-02T08:00:00Z"}),
        )
        .await;
    assert_eq!(reported.status, StatusCode::OK, "{}", reported.body);
    assert_eq!(reported.body["claim"], "completed", "{}", reported.body);
    assert_eq!(
        moved().await,
        [team.alices],
        "only the branch based before the merge"
    );
    assert_eq!(moved_base_notices(&team, &team.alice).await, 1);
    assert_eq!(moved_base_notices(&team, &cara).await, 0);

    let settled = team.world.post(&team.bob, &settle_path, settlement).await;
    assert_eq!(settled.status, StatusCode::OK, "{}", settled.body);
    assert_eq!(settled.body, json!({"completed":true}));
    assert_eq!(moved_base_notices(&team, &team.alice).await, 1);
}
