use super::*;

#[tokio::test]
async fn only_the_managed_runs_own_worktree_can_report_its_branch() {
    let team = team().await;
    let world = &team.world;
    let who = &team.alice;
    world.settings(who, two_repositories()).await;
    let item = world.item(who, None, "Update invoice totals").await;
    let run = "r-000000000003";
    let owner = session(world, who, "laptop", &format!("laptop/{run}")).await;
    let ordinary = team.sessions[1];
    took(&take(world, who, owner, json!({"item": item})).await);
    took(&take(world, who, ordinary, json!({"item": item})).await);
    took(&take(world, who, owner, json!({"item": item, "agent": "other"})).await);
    let claim = world
        .post(
            who,
            &format!("/v1/items/{item}/claim-for-run"),
            json!({"session_id": owner, "run": run, "branches": {"api": "alice/initial"}}),
        )
        .await;
    assert_eq!(claim.status, StatusCode::OK, "{}", claim.body);
    let current = format!("/v1/items/{item}");
    for (sender, holder, tree, agent, reported, expected) in [
        (
            owner,
            ordinary,
            "worktree2",
            None,
            "alice/other",
            "alice/initial",
        ),
        (
            owner,
            owner,
            "worktree3",
            Some("other"),
            "alice/agent",
            "alice/initial",
        ),
        (
            ordinary,
            owner,
            "worktree1",
            None,
            "alice/managed",
            "alice/managed",
        ),
    ] {
        let answer = world
            .post(
                who,
                "/v1/worktrees/beat",
                json!({"session_id": sender, "machine": MACHINE, "pool": POOL, "repo": "api",
                    "beats": [{"worktree": tree, "holder_session": holder, "agent": agent,
                        "seen_at": "2026-03-02T09:00:00Z", "branch": reported}]}),
            )
            .await;
        assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
        assert_eq!(answer.body["kept"][0]["worktree"], tree);
        let detail = world.get(who, &current).await;
        assert_eq!(detail.body["claim"]["branches"]["api"], expected);
    }
}
