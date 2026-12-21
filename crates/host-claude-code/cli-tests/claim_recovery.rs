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
    let failed = succeeded(lab.yw(&["run", "answer", &key, "Use a zero rate."]));
    assert!(text(&failed.stdout).contains("failed"));

    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert_eq!(lab.calls("implement"), 1);
}
