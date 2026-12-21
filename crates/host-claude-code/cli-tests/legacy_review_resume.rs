use super::*;

#[test]
fn resuming_an_unacknowledged_legacy_review_preserves_it_for_manual_reconciliation() {
    let lab = lab(true);
    let item = lab.item(94, "An unconfirmed legacy handoff");
    let started = succeeded(lab.yw(&["run", &item]));
    let key = Lab::key(&started);
    let path = journal(&lab, &key);
    let mut record: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let fields = record.as_object_mut().unwrap();
    fields.remove("publication");
    fields.remove("acknowledged");
    record["told"] = Value::Bool(false);
    fs::write(path, serde_json::to_vec(&record).unwrap()).unwrap();

    let before = lab.item_json(&item);
    let id = before["item"]["id"].as_u64().unwrap();
    let plain = format!("/v1/items/{id}/review");
    let guarded = format!("/v1/items/{id}/review/run");
    let calls = || {
        (
            lab.server.requests_to(&plain),
            lab.server.requests_to(&guarded),
        )
    };
    let reviewed = calls();
    let resumed = succeeded(lab.yw(&["run", "resume", &key]));
    assert_eq!(calls(), reviewed, "resume recorded an unverified review");
    assert_eq!(lab.item_json(&item)["claim"], before["claim"]);
    assert!(text(&resumed.stdout).contains("original claim and checked commit evidence"));
}
