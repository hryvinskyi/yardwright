use axum::http::StatusCode;
use serde_json::json;
use yw_app::ports::Store;
use yw_app::records::SourceKey;
use yw_domain::ids::HoldId;

use super::Team;

#[tokio::test]
async fn a_scripted_hold_keeps_its_key_when_a_run_asks_on_the_same_item() {
    let team = Team::new().await;
    let item = team.world.item(&team.alice, None, "Refund rounding").await;
    let scripted = format!("/v1/items/{item}/holds");
    let question = format!("/v1/items/{item}/run-question-hold");
    let body = || json!({"until": {"kind": "needs_person"}, "text": "Finance decides"});
    let original = team.world.post(&team.alice, &scripted, body()).await;
    assert_eq!(original.status, StatusCode::CREATED, "{}", original.body);
    let hold = original.body["hold"]["id"].as_u64().unwrap();

    // A project may already store this key from before it could record run questions.
    let key = format!(
        "run-question:{}:{item}:r-example:1",
        team.alice.actor.member
    );
    let mut tx = team.world.store.begin().await.unwrap();
    tx.set_hold_source_key(
        team.alice.actor.project,
        HoldId(hold),
        &SourceKey::parse(&key).unwrap(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();

    let mut replay = body();
    replay["source_key"] = json!(key);
    let answer = team
        .world
        .post(&team.alice, &scripted, replay.clone())
        .await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert_eq!(answer.body["hold"]["id"], hold);
    assert_eq!(answer.body["existing"], true);

    let asked = team
        .world
        .post(
            &team.alice,
            &question,
            json!({"run": "r-example", "turn": 1}),
        )
        .await;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
    let run_hold = asked.body["hold"]["id"].as_u64().unwrap();
    assert_ne!(run_hold, hold);

    let found = team
        .world
        .get(&team.alice, &format!("{question}?run=r-example&turn=1"))
        .await;
    assert_eq!(found.status, StatusCode::OK, "{}", found.body);
    assert_eq!(found.body["hold"], run_hold);
    let again = team.world.post(&team.alice, &scripted, replay).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.body["hold"]["id"], hold);
}
