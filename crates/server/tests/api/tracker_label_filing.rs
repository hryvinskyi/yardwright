use yw_domain::ids::ItemId;
use yw_domain::tracker::ActionKind;

use super::*;

const PATH: &str = "/v1/tracker/labels";

fn request(item: u64, pull: u64) -> Value {
    json!({
        "item": item, "repo": REPO, "number": 1, "pr": format!("{REPO}#{pull}"),
        "checked_sha": C1, "run": "run-refunds", "event": "delivered",
        "event_ref": "release-1", "label": "factory: delivered"
    })
}

#[tokio::test]
async fn an_associated_member_can_file_a_label_after_completion_and_replay_gets_one_action() {
    let mut hub = Hub::new().await;
    let pull = hub.in_review().await;
    hub.forge().await;
    hub.later(5);
    hub.github.merge_pull_request(REPO, pull, C1);
    hub.later(1);
    hub.forge().await;
    assert_eq!(hub.shown().await["item"]["status"], "done");
    let data = request(hub.item, pull);
    let before = hub.github.requests().len();
    let made = hub.world.post(&hub.bob, PATH, data.clone()).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let replayed = hub.world.post(&hub.bob, PATH, data.clone()).await;
    assert_eq!(replayed.status, StatusCode::OK, "{}", replayed.body);
    assert_eq!(replayed.body, made.body);
    assert_eq!(made.body["action"]["kind"], "add_issue_label");
    assert_eq!(made.body["action"]["state"], "queued");
    assert_eq!(made.body["action"]["author"], "bob");
    let mut different = data;
    different["event_ref"] = json!("release-2");
    let refused = hub.world.post(&hub.bob, PATH, different).await;
    assert_error(&refused, StatusCode::CONFLICT, "tracker_label_conflict");
    let mut tx = hub.world.store.read().await.unwrap();
    let actions = tx
        .tracker_actions_of(hub.bob.actor.project, ItemId(hub.item))
        .await
        .unwrap();
    assert_eq!(
        actions
            .iter()
            .filter(|action| action.payload.kind().key() == "add_issue_label")
            .count(),
        1
    );
    assert_eq!(hub.github.requests().len(), before);
}

#[tokio::test]
async fn unrelated_people_targets_and_missing_proof_cannot_file_a_label() {
    let hub = Hub::new().await;
    let pull = hub.in_review().await;
    let data = request(hub.item, pull);
    let different_pull = hub
        .world
        .post(&hub.bob, PATH, request(hub.item, pull + 10))
        .await;
    assert_error(&different_pull, StatusCode::FORBIDDEN, "forbidden");
    let other_person = hub.world.post(&hub.alice, PATH, data.clone()).await;
    assert_error(&other_person, StatusCode::FORBIDDEN, "forbidden");
    let mut wrong_issue = data.clone();
    wrong_issue["number"] = json!(2);
    let wrong = hub.world.post(&hub.bob, PATH, wrong_issue).await;
    assert_error(
        &wrong,
        StatusCode::UNPROCESSABLE_ENTITY,
        "tracker_label_target",
    );
    let mut unproven = data;
    unproven.as_object_mut().unwrap().remove("event_ref");
    let absent = hub.world.post(&hub.bob, PATH, unproven).await;
    assert_error(&absent, StatusCode::UNPROCESSABLE_ENTITY, "invalid_request");
    let mut tx = hub.world.store.read().await.unwrap();
    let actions = tx
        .tracker_actions_of(hub.bob.actor.project, ItemId(hub.item))
        .await
        .unwrap();
    assert!(
        actions
            .iter()
            .any(|action| action.payload.kind() == ActionKind::CreateIssue)
    );
    assert!(
        actions
            .iter()
            .all(|action| action.payload.kind().key() != "add_issue_label")
    );
}

#[tokio::test]
async fn a_project_without_tracking_refuses_label_filing() {
    let world = World::new().await;
    let alice = world.project("widgets", "alice").await;
    let answer = world.post(&alice, PATH, request(1, 7)).await;
    assert_error(&answer, StatusCode::CONFLICT, "tracker_off");
}
