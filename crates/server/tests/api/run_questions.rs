use super::*;

const RUN: &str = "r-question";
const INBOX: &str = "/v1/run-questions";

async fn note(team: &Team, item: u64, turn: u32, kind: &str, text: &str) -> Answer {
    team.world
        .post(
            &team.alice,
            &format!("/v1/items/{item}/notes"),
            json!({"text": text, "run_note": {"run": RUN, "turn": turn, "kind": kind}}),
        )
        .await
}

async fn hold(team: &Team, item: u64, turn: u32) -> u64 {
    let made = team
        .world
        .post(
            &team.alice,
            &format!("/v1/items/{item}/run-question-hold"),
            json!({"run": RUN,"turn": turn}),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    made.body["hold"]["id"].as_u64().unwrap()
}

fn question(turn: u32) -> String {
    format!(
        "Run {RUN} asks:\n1. Which rate?\n\nAnswer with: yw run answer {RUN} \"<your answer>\"\n\nQuestion turn {turn}."
    )
}

#[tokio::test]
async fn the_owner_can_queue_a_current_answer_and_the_cli_replays_the_same_note() {
    let team = Team::new().await;
    let item = team.world.item(&team.alice, None, "Round the bill").await;
    let endpoint = format!("{INBOX}/{item}/{RUN}/1/answer");
    assert_eq!(
        note(&team, item, 1, "question", &question(1)).await.status,
        StatusCode::CREATED
    );
    let no_hold = team.world.get(&team.alice, INBOX).await;
    assert_eq!(no_hold.status, StatusCode::OK, "{}", no_hold.body);
    assert_eq!(no_hold.body, json!({"questions": []}));
    let current = hold(&team, item, 1).await;

    let visible = team.world.get(&team.alice, INBOX).await;
    assert_eq!(
        visible.body,
        json!({"questions": [
            {"item": item, "run": RUN, "turn": 1, "question": "1. Which rate?", "answer": null}
        ]})
    );
    assert_error(
        &team
            .world
            .post(&team.alice, &endpoint, json!({"answer":" \n "}))
            .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "invalid_note",
    );
    for text in ["  20 percent  ", "20 percent"] {
        let saved = team
            .world
            .post(&team.alice, &endpoint, json!({"answer": text}))
            .await;
        assert_eq!(saved.status, StatusCode::OK, "{}", saved.body);
        assert_eq!(saved.body, json!({"ok": true}));
    }
    let different = team
        .world
        .post(&team.alice, &endpoint, json!({"answer":"21 percent"}))
        .await;
    assert_error(&different, StatusCode::CONFLICT, "run_note_changed");
    let same = note(
        &team,
        item,
        1,
        "answer",
        &format!("Answer to run {RUN}:\n20 percent"),
    )
    .await;
    assert_eq!(same.status, StatusCode::OK, "{}", same.body);
    assert_eq!(same.body["existing"], true);
    let still_waiting = team.world.get(&team.alice, INBOX).await;
    assert_eq!(still_waiting.body["questions"][0]["answer"], "20 percent");

    let lifted = team
        .world
        .delete(
            &team.alice,
            &format!("/v1/items/{item}/holds/{current}?reason=answered"),
        )
        .await;
    assert_eq!(lifted.status, StatusCode::OK, "{}", lifted.body);
    assert_eq!(
        team.world.get(&team.alice, INBOX).await.body,
        json!({"questions":[]})
    );
    let stale = team
        .world
        .post(&team.alice, &endpoint, json!({"answer":"20 percent"}))
        .await;
    assert_error(&stale, StatusCode::NOT_FOUND, "not_found");
}

#[tokio::test]
async fn only_the_owner_sees_current_turns_with_both_a_keyed_question_and_hold() {
    let team = Team::new().await;
    let item = team.world.item(&team.alice, None, "Round the bill").await;
    let other = team.world.project("elsewhere", "alice").await;
    let plain = team
        .world
        .post(
            &team.alice,
            &format!("/v1/items/{item}/notes"),
            json!({"text":question(1)}),
        )
        .await;
    assert_eq!(plain.status, StatusCode::CREATED, "{}", plain.body);
    hold(&team, item, 1).await;
    let earlier = format!("{INBOX}/{item}/{RUN}/1/answer");
    let reply = || json!({"answer": "20 percent"});
    assert_eq!(
        team.world.get(&team.alice, INBOX).await.body,
        json!({"questions":[]})
    );
    assert_error(
        &team.world.post(&team.alice, &earlier, reply()).await,
        StatusCode::NOT_FOUND,
        "not_found",
    );

    for turn in [1, 2] {
        assert_eq!(
            note(&team, item, turn, "question", &question(turn))
                .await
                .status,
            StatusCode::CREATED
        );
    }
    let current = hold(&team, item, 2).await;
    let active = format!("{INBOX}/{item}/{RUN}/2/answer");
    let view = team.world.get(&team.alice, INBOX).await;
    assert_eq!(view.body["questions"].as_array().unwrap().len(), 1);
    assert_eq!(view.body["questions"][0]["turn"], 2);

    for viewer in [&team.bob, &other] {
        assert_eq!(
            team.world.get(viewer, INBOX).await.body,
            json!({"questions":[]})
        );
        assert_error(
            &team.world.post(viewer, &active, reply()).await,
            StatusCode::NOT_FOUND,
            "not_found",
        );
    }
    assert_error(
        &team.world.post(&team.alice, &earlier, reply()).await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
    let lifted = team
        .world
        .delete(
            &team.alice,
            &format!("/v1/items/{item}/holds/{current}?reason=closed"),
        )
        .await;
    assert_eq!(lifted.status, StatusCode::OK, "{}", lifted.body);
    assert_eq!(
        team.world.get(&team.alice, INBOX).await.body,
        json!({"questions":[]})
    );
    assert_error(
        &team.world.post(&team.alice, &earlier, reply()).await,
        StatusCode::NOT_FOUND,
        "not_found",
    );
}

#[tokio::test]
async fn own_words_left_empty_answer_no_question_that_offers_choices() {
    let team = Team::new().await;
    let item = team.world.item(&team.alice, None, "Round the fee").await;
    let offering = question(1).replace("rate?\n", "rate?\n   a) None\n");
    note(&team, item, 1, "question", &offering).await;
    hold(&team, item, 1).await;
    let answer = format!("{INBOX}/{item}/{RUN}/1/answer");
    let empty = team
        .world
        .post(&team.alice, &answer, json!({"answer": " "}))
        .await;
    assert_error(
        &empty,
        StatusCode::UNPROCESSABLE_ENTITY,
        "run_answer_incomplete",
    );
}
