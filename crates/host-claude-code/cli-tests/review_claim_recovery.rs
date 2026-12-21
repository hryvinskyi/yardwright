use super::*;

fn waiting_journal(lab: &Lab, item: &str) -> (std::path::PathBuf, Value) {
    let started = lab.yw(&["run", item]);
    assert!(started.status.success(), "{}", text(&started.stderr));
    let key = Lab::key(&started);
    let path = fs::read_dir(lab.root.path().join("alice/state/runs"))
        .unwrap()
        .map(|entry| entry.unwrap().path().join(&key).join("run.json"))
        .find(|path| path.is_file())
        .unwrap();
    let mut record: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let fields = record.as_object_mut().unwrap();
    fields.remove("publication");
    fields.remove("acknowledged");
    record["told"] = Value::Bool(true);
    (path, record)
}

fn status(lab: &Lab) -> Value {
    let output = lab.yw(&["run", "status", "--json"]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let status: Value = serde_json::from_slice(&output.stdout).unwrap();
    status[0].clone()
}

#[test]
fn legacy_review_without_an_original_claim_stamp_reports_missing_evidence() {
    let lab = lab(true);
    let item = lab.item(90, "A legacy publication without a claim stamp");
    let (path, mut record) = waiting_journal(&lab, &item);
    record.as_object_mut().unwrap().remove("primary");
    fs::write(path, serde_json::to_vec(&record).unwrap()).unwrap();
    fs::write(lab.bin.join("state"), "CLOSED").unwrap();
    let status = status(&lab);
    assert_eq!(
        status["publication_pending_detail"]["code"], "legacy_evidence_missing",
        "{status}"
    );
    assert_eq!(lab.item_json(&item)["claim"]["state"], "in_review");
}

#[test]
fn legacy_review_with_checked_commit_and_original_claim_can_settle_a_close() {
    let lab = lab(true);
    let item = lab.item(91, "A legacy publication with saved evidence");
    let (path, record) = waiting_journal(&lab, &item);
    fs::write(path, serde_json::to_vec(&record).unwrap()).unwrap();
    fs::write(lab.bin.join("state"), "CLOSED").unwrap();
    let status = status(&lab);
    assert_eq!(status["state"], "rejected", "{status}");
    assert_eq!(lab.item_json(&item)["claim"]["state"], "working");
    assert_eq!(
        (lab.creates(), lab.calls("implement"), lab.calls("review")),
        (1, 1, 1)
    );
}

#[test]
fn related_selection_refuses_another_managed_runs_claim_before_starting_work() {
    let lab = lab(true);
    let pool = lab.root.path().join("api-worktrees");
    super::managed_guest::prepare(&lab, &pool);
    let held = lab.item(92, "First run needs a refund decision");
    let other = lab.item(93, "Second run changes invoice totals");
    fs::write(lab.bin.join("ask-implement"), "").unwrap();
    let started = lab.yw(&["run", &held]);
    assert!(started.status.success(), "{}", text(&started.stderr));
    let refused = lab.yw(&["run", &other, "--related", &held]);
    assert!(!refused.status.success(), "{}", text(&refused.stdout));
    assert!(
        text(&refused.stderr).contains("another managed run"),
        "{}",
        text(&refused.stderr)
    );
    assert_eq!(lab.calls("implement"), 1);
    assert_eq!(lab.item_json(&other)["claim"], Value::Null);
}
