use super::*;

#[test]
fn cleanup_releases_a_replacement_claim_when_its_acquisition_response_is_lost() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 82);
    let before = lab.item_json(&item);
    let id = before["item"]["id"].as_u64().unwrap();
    assert_eq!(before["claim"]["state"], "working");
    succeeded(lab.yw(&["release", &item]));
    lab.server.advance(time::Duration::SECOND);

    lab.server
        .refuse_response_once("POST", &format!("/v1/items/{id}/claim"));
    assert!(
        !lab.yw(&["run", "answer", &key, "Use a zero rate."])
            .status
            .success()
    );
    assert_eq!(lab.item_json(&item)["claim"]["state"], "working");
    succeeded(lab.yw(&["run", "stop", &key]));

    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert_eq!(lab.calls("implement"), 1);
}
