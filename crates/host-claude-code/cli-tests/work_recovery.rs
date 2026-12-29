use std::path::PathBuf;
use std::process::Output;

use super::*;

#[path = "claim_recovery.rs"]
mod claim_recovery;
#[path = "legacy_review_resume.rs"]
mod legacy_review_resume;
#[path = "question_delivery.rs"]
mod question_delivery;
#[path = "workspace_recovery.rs"]
mod workspace_recovery;

fn succeeded(output: Output) -> Output {
    assert!(output.status.success(), "{}", text(&output.stderr));
    output
}

fn waiting(lab: &Lab, number: u32) -> (String, String) {
    let item = lab.item(number, "Wait for a refund decision");
    write(&lab.bin, "ask-implement", "");
    let started = succeeded(lab.yw(&["run", &item]));
    assert!(text(&started.stdout).contains("waits for your answer"));
    (item, Lab::key(&started))
}

fn journal(lab: &Lab, key: &str) -> PathBuf {
    fs::read_dir(lab.root.path().join("alice/state/runs"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join(key)
        .join("run.json")
}

fn json(output: Output) -> Value {
    serde_json::from_slice(&succeeded(output).stdout).unwrap()
}

#[test]
fn stopping_a_run_that_renewed_an_existing_claim_does_not_release_it() {
    let lab = lab(true);
    let item = lab.item(70, "An existing working claim");
    succeeded(lab.yw(&["claim", &item]));
    let original = lab.item_json(&item);
    write(&lab.bin, "ask-implement", "");
    let key = Lab::key(&succeeded(lab.yw(&["run", &item])));
    let before = lab.item_json(&item);
    assert_eq!(before["claim"]["state"], "working");
    assert_eq!(
        before["claim"]["claimed_at"],
        original["claim"]["claimed_at"]
    );
    succeeded(lab.yw(&["run", "stop", &key]));
    let after = lab.item_json(&item);
    assert_eq!(after["claim"], before["claim"], "{after}");
    assert_eq!(after["context"]["holds"], serde_json::json!([]));
}

#[test]
fn cleanup_releases_a_claim_created_before_its_success_response_was_lost() {
    let lab = lab(true);
    let item = lab.item(80, "Recover a claim created by the run");
    let id = lab.item_json(&item)["item"]["id"].as_u64().unwrap();
    lab.server
        .refuse_response_once("POST", &format!("/v1/items/{id}/claim"));
    let failed = succeeded(lab.yw(&["run", &item]));
    assert!(
        text(&failed.stdout).contains("failed"),
        "{}",
        text(&failed.stdout)
    );
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert!(!tree(&lab, &Lab::key(&failed)).exists());
    assert_eq!(lab.calls("implement"), 0);
}

#[test]
fn cleanup_does_not_release_a_borrowed_claim_when_its_renewal_response_was_lost() {
    let lab = lab(true);
    let item = lab.item(81, "Recover a claim the run only renewed");
    succeeded(lab.yw(&["claim", &item]));
    let before = lab.item_json(&item);
    let id = before["item"]["id"].as_u64().unwrap();
    lab.server
        .refuse_response_once("POST", &format!("/v1/items/{id}/claim"));
    let failed = succeeded(lab.yw(&["run", &item]));
    assert!(
        text(&failed.stdout).contains("failed"),
        "{}",
        text(&failed.stdout)
    );
    let after = lab.item_json(&item);
    assert_eq!(after["claim"]["state"], "working");
    assert_eq!(after["claim"]["claimed_at"], before["claim"]["claimed_at"]);
    assert_ne!(after["claim"]["session_id"], before["claim"]["session_id"]);
    assert!(!tree(&lab, &Lab::key(&failed)).exists());
}

#[test]
fn stopping_lifts_the_runs_question_hold_after_its_claim_has_gone() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 71);
    let before = lab.item_json(&item);
    assert_eq!(before["context"]["holds"].as_array().unwrap().len(), 1);
    succeeded(lab.yw(&["release", &item]));
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    succeeded(lab.yw(&["run", "stop", &key]));
    assert_eq!(
        lab.item_json(&item)["context"]["holds"],
        serde_json::json!([])
    );
}

#[test]
fn resuming_an_uncheckpointed_question_adopts_its_existing_note_and_hold() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 72);
    let before = lab.item_json(&item);
    let path = journal(&lab, &key);
    let mut record: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    record["told"] = Value::Bool(false);
    record["hold"] = Value::Null;
    fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
    succeeded(lab.yw(&["run", "resume", &key]));
    let after = lab.item_json(&item);
    assert_eq!(after["context"]["notes"], before["context"]["notes"]);
    assert_eq!(after["context"]["holds"], before["context"]["holds"]);
    succeeded(lab.yw(&["run", "stop", &key]));
    assert_eq!(
        lab.item_json(&item)["context"]["holds"],
        serde_json::json!([])
    );
}

#[test]
fn an_empty_answer_from_standard_input_keeps_the_question_and_hold() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 73);
    let before = lab.item_json(&item);
    let answer = lab.yw(&["run", "answer", &key, "-"]);
    assert!(!answer.status.success(), "{}", text(&answer.stdout));
    assert!(text(&answer.stderr).contains("An answer is 1 to"));
    assert_eq!(lab.item_json(&item)["context"], before["context"]);
    assert_eq!(lab.calls("implement"), 1);
}

#[test]
fn a_failed_lift_leaves_the_question_pending_and_a_retry_posts_one_answer() {
    let lab = lab(true);
    let (item, key) = waiting(&lab, 78);
    let before = lab.item_json(&item);
    let hold = before["context"]["holds"][0]["id"].as_u64().unwrap();
    let id = before["item"]["id"].as_u64().unwrap();
    lab.server
        .refuse_once("DELETE", &format!("/v1/items/{id}/holds/{hold}"));
    let first = lab.yw(&["run", "answer", &key, "Use a zero rate."]);
    assert!(!first.status.success(), "{}", text(&first.stdout));
    assert_eq!(lab.calls("implement"), 1);
    assert_eq!(
        lab.item_json(&item)["context"]["holds"],
        before["context"]["holds"]
    );
    succeeded(lab.yw(&["run", "answer", &key, "Use a zero rate."]));
    let after = lab.item_json(&item);
    assert_eq!(after["context"]["holds"], serde_json::json!([]));
    assert_eq!(
        after["context"]["notes"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|note| note["text"].as_str().unwrap().contains("Use a zero rate."))
            .count(),
        1
    );
    assert_eq!(lab.calls("implement"), 2);
}

#[test]
fn a_clean_tree_can_be_cleaned_up_after_required_issue_refs_fail() {
    let lab = lab(true);
    let path = lab.api.join(".git/yw/run.toml");
    let original = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        original.replacen("[run]\n", "[run]\nrefs = true\n", 1),
    )
    .unwrap();
    let added = json(lab.yw(&["new", "An item without an issue", "--json"]));
    let item = added["item"]["id"].as_u64().unwrap().to_string();
    let ran = lab.yw(&["run", &item]);
    let key = Lab::key(&ran);
    assert!(!key.is_empty(), "{}", text(&ran.stderr));
    let retained = text(&lab.yw(&["run", "status"]).stdout);
    assert!(retained.contains("failed"), "{retained}");
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert!(!tree(&lab, &key).exists());
    assert_eq!(lab.calls("implement"), 0);
}

#[test]
fn completed_handoffs_are_resumed_if_the_assigned_tree_still_needs_cleanup() {
    let lab = lab(true);
    let item = lab.item(74, "Keep the branch after cleanup");
    let key = Lab::key(&succeeded(lab.yw(&["run", &item])));
    let path = tree(&lab, &key);
    let branch = lab.branch(&item);
    let head = git(&lab.api, &["rev-parse", &branch]);
    git(
        &lab.api,
        &["worktree", "add", path.to_str().unwrap(), &branch],
    );
    succeeded(lab.yw(&["run", "resume", &key]));
    assert!(!path.exists());
    assert_eq!(git(&lab.api, &["rev-parse", &branch]), head);
    assert_eq!(lab.creates(), 1);
}

#[test]
fn a_remote_lookup_failure_after_making_the_run_tree_does_not_orphan_it() {
    let lab = lab(true);
    git(
        &lab.api,
        &[
            "remote",
            "set-url",
            "origin",
            lab.remote().to_str().unwrap(),
        ],
    );
    git(&lab.api, &["push", "origin", "main"]);
    let settings = lab.api.join(".git/yw/run.toml");
    let original = fs::read_to_string(&settings).unwrap();
    fs::write(
        &settings,
        original.replace("base = \"main\"", "base = \"origin/main\""),
    )
    .unwrap();
    let fixture = r#"here=$(cd "$(dirname "$0")" && pwd)
if [ "$3 $4" = 'worktree add' ]; then
  /usr/bin/git "$@" || exit "$?"
  touch "$here/tree-made"
  exit 0
fi
if [ "$3" = remote ] && [ "$#" -eq 3 ] && [ -f "$here/tree-made" ]; then
  touch "$here/remote-refused"
  exit 1
fi
"#;
    before_git(&lab, fixture);
    let item = lab.item(79, "A worktree must remain recoverable");
    let finished = succeeded(lab.yw(&["run", &item]));
    let key = Lab::key(&finished);
    assert!(
        lab.bin.join("remote-refused").exists(),
        "{}",
        text(&finished.stdout)
    );
    assert!(!tree(&lab, &key).exists());
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert_eq!(lab.calls("implement"), 0);
}

fn patch_forge(lab: &Lab, needle: &str, body: &str) {
    let gh = lab.bin.join("gh");
    let original = fs::read_to_string(&gh).unwrap();
    assert!(original.contains(needle), "{needle}");
    fs::write(
        &gh,
        original.replacen(needle, &format!("{needle}\n{body}"), 1),
    )
    .unwrap();
}

#[test]
fn a_look_at_the_pull_request_keeps_nobody_from_the_run() {
    let lab = lab(true);
    let item = lab.item(78, "Look at slow requests");
    let key = Lab::key(&succeeded(lab.yw(&["run", &item])));
    patch_forge(
        &lab,
        "\"GET repos/acme/api/pulls/\"*)",
        r#"
  if rm "$here/hangs" 2>/dev/null; then
    echo > "$here/looks"
    until [ -f "$here/may-answer" ] || [ ! -d "$here" ]; do sleep 0.05; done
  fi"#,
    );
    let closes = ["run", "tree", key.as_str(), "--close", "--once-over"];
    for looks in [&["run", "status"][..], &closes] {
        for file in ["looks", "may-answer"] {
            let _ = fs::remove_file(lab.bin.join(file));
        }
        write(&lab.bin, "hangs", "");
        let looking = lab
            .process(looks)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let from = Instant::now();
        while !lab.bin.join("looks").exists() && from.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let meanwhile = lab.yw(&["run", "resume", &key]);
        write(&lab.bin, "may-answer", "");
        let looked = looking.wait_with_output().unwrap();
        succeeded(meanwhile);
        succeeded(looked);
    }
}

#[test]
fn status_preserves_a_forge_retry_delay_and_clears_it_after_the_pr_is_read() {
    let lab = lab(true);
    let item = lab.item(75, "Keep forge retry advice");
    let key = Lab::key(&succeeded(lab.yw(&["run", &item])));
    patch_forge(
        &lab,
        "\"GET repos/acme/api/pulls/\"*)",
        r#"
  if [ -f "$here/status-rate-limit" ]; then
    printf 'HTTP/2 429 Too Many Requests\r\nRetry-After: 900\r\n\r\nPRIVATE_BODY\n'
    exit 1
  fi"#,
    );
    write(&lab.bin, "status-rate-limit", "");
    let status = json(lab.yw(&["run", "status", "--json"]));
    let log = text(&succeeded(lab.yw(&["run", "log", &key])).stdout);
    assert_eq!(
        status[0]["publication_retry_after_seconds"], 900,
        "{status}"
    );
    assert!(
        log.contains("retry after at least 900 seconds") && !log.contains("PRIVATE_BODY"),
        "{log}"
    );
    fs::remove_file(lab.bin.join("status-rate-limit")).unwrap();
    let recovered = json(lab.yw(&["run", "status", "--json"]));
    assert_eq!(recovered[0]["reason"], "waiting_for_person");
    assert!(recovered[0]["publication_retry_after_seconds"].is_null());
}

#[test]
fn a_successful_read_of_an_open_pr_clears_a_previous_status_error() {
    let lab = lab(true);
    let item = lab.item(76, "Recover publication diagnostics");
    succeeded(lab.yw(&["run", &item]));
    patch_forge(
        &lab,
        "\"GET repos/acme/api/pulls/\"*)",
        r#"
  if [ -f "$here/status-forbidden" ]; then
    printf 'HTTP/2 403 Forbidden\r\n\r\nPRIVATE_BODY\n'
    exit 1
  fi"#,
    );
    write(&lab.bin, "status-forbidden", "");
    let blocked = json(lab.yw(&["run", "status", "--json"]));
    assert_eq!(blocked[0]["reason"], "publication_pending");
    fs::remove_file(lab.bin.join("status-forbidden")).unwrap();
    let recovered = json(lab.yw(&["run", "status", "--json"]));
    assert_eq!(recovered[0]["reason"], "waiting_for_person", "{recovered}");
}

#[test]
fn stopping_during_forge_handoff_interrupts_the_read_before_acknowledgement() {
    let lab = lab(true);
    let item = lab.item(77, "Interrupt the handoff");
    patch_forge(
        &lab,
        "\"GET repos/acme/api/pulls/\"*)",
        r#"
  if [ -f "$here/pause-handoff" ]; then
    touch "$here/handoff-started"
    while [ -f "$here/pause-handoff" ]; do sleep .05; done
  fi"#,
    );
    write(&lab.bin, "pause-handoff", "");
    let mut running = lab
        .process(&["run", &item])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let at = Instant::now();
    while !lab.bin.join("handoff-started").exists() && at.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(10));
    }
    let did_start = lab.bin.join("handoff-started").exists();
    let sent = Command::new("kill")
        .args(["-TERM", &running.id().to_string()])
        .status()
        .unwrap();
    let at = Instant::now();
    let mut ended = false;
    // Left to itself, the read has two minutes.
    while at.elapsed() < Duration::from_secs(30) {
        if running.try_wait().unwrap().is_some() {
            ended = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    fs::remove_file(lab.bin.join("pause-handoff")).unwrap();
    let output = running.wait_with_output().unwrap();
    assert!(did_start && sent.success(), "{}", text(&output.stderr));
    assert!(ended, "the reader kept running after the stop signal");
    assert!(lab.item_json(&item)["claim"]["review"].is_null());
    let key = Lab::key(&output);
    succeeded(lab.yw(&["run", "resume", &key]));
    assert!(lab.item_json(&item)["claim"]["review"].is_object());
}
