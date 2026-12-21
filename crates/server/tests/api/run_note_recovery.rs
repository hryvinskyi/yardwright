use super::*;

fn run_note(text: &str, turn: u32, kind: &str) -> Value {
    json!({"text": text, "run_note": {"run": "r-demo", "turn": turn, "kind": kind}})
}

fn legacy_question(question: &str) -> String {
    format!("Run r-demo asks:\n1. {question}\nAnswer with: yw run answer r-demo \"<your answer>\"")
}

#[tokio::test]
async fn identical_question_text_creates_a_note_for_each_turn() {
    let team = Team::new().await;
    let item = team.world.item(&team.alice, None, "Decide the rate").await;
    let path = format!("/v1/items/{item}/notes");
    let first = team
        .world
        .post(&team.bob, &path, run_note("Which rate?", 1, "question"))
        .await;
    assert_eq!(first.status, StatusCode::CREATED, "{}", first.body);
    let second = team
        .world
        .post(&team.bob, &path, run_note("Which rate?", 2, "question"))
        .await;
    assert_eq!(second.status, StatusCode::CREATED, "{}", second.body);
    assert_ne!(first.body["note"]["id"], second.body["note"]["id"]);
}

#[tokio::test]
async fn a_plain_item_note_is_never_adopted_as_a_run_question() {
    let team = Team::new().await;
    let item = team.world.item(&team.alice, None, "Decide the rate").await;
    let path = format!("/v1/items/{item}/notes");
    let text = "Which rate?";
    let plain = team
        .world
        .post(&team.bob, &path, json!({"text": text}))
        .await;
    assert_eq!(plain.status, StatusCode::CREATED, "{}", plain.body);
    let asked = team
        .world
        .post(&team.bob, &path, run_note(text, 1, "question"))
        .await;
    assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
    assert_ne!(asked.body["note"]["id"], plain.body["note"]["id"]);
}

#[tokio::test]
async fn a_legacy_question_is_bound_only_to_its_original_turn() {
    let team = Team::new().await;
    let item = team.world.item(&team.alice, None, "Decide the rate").await;
    let path = format!("/v1/items/{item}/notes");
    let question = legacy_question("Which rate?");
    let original = team
        .world
        .post(&team.bob, &path, json!({"text": question}))
        .await;
    assert_eq!(original.status, StatusCode::CREATED, "{}", original.body);
    let retry = team
        .world
        .post(
            &team.bob,
            &path,
            run_note(&format!("{question}\n\nQuestion turn 1."), 1, "question"),
        )
        .await;
    assert_eq!(retry.status, StatusCode::OK, "{}", retry.body);
    assert_eq!(retry.body["note"]["id"], original.body["note"]["id"]);
    let changed = team
        .world
        .post(&team.bob, &path, run_note("Is it taxable?", 1, "question"))
        .await;
    assert_error(&changed, StatusCode::CONFLICT, "run_note_changed");
}

#[tokio::test]
async fn an_old_answer_after_the_second_question_is_recovered_for_that_turn() {
    let team = Team::new().await;
    let item = team.world.item(&team.alice, None, "Decide the rate").await;
    let path = format!("/v1/items/{item}/notes");
    let answer = "Answer to run r-demo:\nUse the zero rate.";
    let mut answers = Vec::new();
    for question in ["Which rate?", "What rate applies to refunds?"] {
        let asked = team
            .world
            .post(&team.bob, &path, json!({"text": legacy_question(question)}))
            .await;
        assert_eq!(asked.status, StatusCode::CREATED, "{}", asked.body);
        let answered = team
            .world
            .post(&team.bob, &path, json!({"text": answer}))
            .await;
        assert_eq!(answered.status, StatusCode::CREATED, "{}", answered.body);
        answers.push(answered.body["note"]["id"].clone());
    }
    let retry = team
        .world
        .post(&team.bob, &path, run_note(answer, 2, "answer"))
        .await;
    assert_eq!(retry.status, StatusCode::OK, "{}", retry.body);
    assert_eq!(retry.body["note"]["id"], answers[1]);
}
