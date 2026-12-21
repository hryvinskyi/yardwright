use super::*;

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
