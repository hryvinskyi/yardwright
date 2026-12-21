use super::*;

#[test]
fn a_question_hold_can_be_recorded_and_lifted_when_item_holds_are_truncated() {
    use yw_client::api::{HoldRequest, HoldUntil, ReasonRequest};
    use yw_client::server_url::ServerUrl;
    use yw_client::token::Token;
    use yw_client::{Client, ClientOptions};
    use yw_domain::ids::{HoldId, ItemId};

    let lab = lab(true);
    let reference = lab.item(84, "Ask a question amid other holds");
    let item = ItemId(lab.item_json(&reference)["item"]["id"].as_u64().unwrap());
    lab.server
        .refuse_once("POST", &format!("/v1/items/{item}/notes"));
    write(&lab.bin, "ask-implement", "");
    let started = succeeded(lab.yw(&["run", &reference]));
    let key = Lab::key(&started);
    assert!(text(&started.stdout).contains("waits for your answer"));

    let client = Client::new(
        ServerUrl::parse(&lab.server.url()).unwrap(),
        Token::parse(&lab.alice.token).unwrap(),
        ClientOptions::default(),
    )
    .unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        for n in 0..40 {
            client
                .hold(
                    item,
                    &HoldRequest {
                        until: HoldUntil::NeedsPerson {},
                        text: format!("Wait for decision {n}: {}", "x".repeat(165)),
                    },
                )
                .await
                .unwrap();
        }
    });
    assert!(
        lab.item_json(&reference)["context"]["holds_left_out"]
            .as_u64()
            .unwrap()
            > 0
    );

    succeeded(lab.yw(&["run", "resume", &key]));
    let path = journal(&lab, &key);
    let mut record: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let hold = HoldId(
        record["hold"]
            .as_u64()
            .unwrap_or_else(|| panic!("the run's hold was not recorded: {}", record["hold"])),
    );
    record["hold"] = Value::Null;
    fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
    succeeded(lab.yw(&["run", "stop", &key]));
    let answer = runtime.block_on(client.lift(
        item,
        hold,
        &ReasonRequest {
            reason: "Finished".to_owned(),
        },
    ));
    assert_eq!(answer.unwrap_err().code(), "hold_not_found");
}

#[test]
fn an_answer_is_recorded_before_lifting_the_hold() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 81);
    let before = lab.item_json(&item);
    let id = before["item"]["id"].as_u64().unwrap();
    lab.server
        .refuse_once("POST", &format!("/v1/items/{id}/notes"));
    let refused = lab.yw(&["run", "answer", &key, "Use a zero rate."]);
    assert!(!refused.status.success());
    assert_eq!(
        lab.item_json(&item)["context"]["holds"],
        before["context"]["holds"]
    );
    assert_eq!(lab.calls("implement"), 1);
    succeeded(lab.yw(&["run", "answer", &key, "Use a zero rate."]));
    assert_eq!(lab.calls("implement"), 2);
}

#[test]
fn a_first_question_is_posted_despite_truncated_item_notes() {
    let lab = lab(true);
    let item = lab.item(82, "Wait for a refund decision");
    for n in 0..8 {
        succeeded(lab.yw(&["note", &item, &format!("note {n}: {}", "x".repeat(1850))]));
    }
    let before = lab.item_json(&item);
    assert!(before["context"]["notes_left_out"].as_u64().unwrap() > 0);
    write(&lab.bin, "ask-implement", "");
    let started = succeeded(lab.yw(&["run", &item]));
    let key = Lab::key(&started);
    let after = lab.item_json(&item);
    assert_eq!(after["context"]["holds"].as_array().unwrap().len(), 1);
    assert!(
        after["context"]["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|note| note["text"]
                .as_str()
                .unwrap()
                .contains(&format!("Run {key} asks:")))
    );
}

#[test]
fn a_recorded_answer_cannot_be_replaced_and_the_same_text_is_allowed_on_another_turn() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 83);
    let item_detail = lab.item_json(&item);
    let id = item_detail["item"]["id"].as_u64().unwrap();
    let hold = item_detail["context"]["holds"][0]["id"].as_u64().unwrap();
    let answer = |text| lab.yw(&["run", "answer", &key, text]);
    lab.server
        .refuse_once("DELETE", &format!("/v1/items/{id}/holds/{hold}"));
    assert!(!answer("Use a zero rate.").status.success());
    assert!(!answer("Use a nonzero rate.").status.success());
    assert_eq!(lab.calls("implement"), 1);
    write(&lab.bin, "ask-implement", "");
    succeeded(answer("Use a zero rate."));
    let pending = lab.item_json(&item);
    assert_eq!(pending["context"]["holds"].as_array().unwrap().len(), 1);
    succeeded(answer("Use a zero rate."));
    let completed = lab.item_json(&item);
    let notes = completed["context"]["notes"].as_array().unwrap();
    assert_eq!(
        notes
            .iter()
            .filter(|note| note["text"].as_str().unwrap().contains("Use a zero rate."))
            .count(),
        2
    );
    assert_eq!(lab.calls("implement"), 3);
}
