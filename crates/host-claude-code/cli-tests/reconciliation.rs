use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::process::Stdio;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use yw_test_server::{TestServer, two_repositories};

use super::{Lab, PROGRAM, text};

const TOKEN: &str = "ghp_madeUpAliceToken0000000000000000006";
const LABEL_ROUTE: &str = "/v1/tracker/labels";
const VERIFIER: &str = r#"#!/bin/sh
IFS= read -r facts || [ -n "$facts" ] || exit 1
printf '%s\n' "$facts" >> verifier-calls
[ -f proof ] || exit 1
IFS= read -r proof < proof || [ -n "$proof" ] || exit 1
case "$proof" in
    stalled) sleep 20; exit 1 ;;
esac
printf '{"facts":%s,"event_ref":"event-7","proof":"%s"}\n' "$facts" "$proof"
"#;

fn tracking_lab(event: &str, enabled: bool) -> Lab {
    let server = TestServer::with_tracker().unwrap();
    let lab = Lab::on(server, &[PROGRAM], true);
    lab.server
        .accept_tracker_token(TOKEN, "alice-gh", Some(&["repo", "project"]))
        .unwrap();
    lab.server.tracker_signs_in(TOKEN, "alice-gh");
    let mut set_token = lab
        .process(&["tracker", "token", "set"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    set_token
        .stdin
        .take()
        .unwrap()
        .write_all(TOKEN.as_bytes())
        .unwrap();
    let set = set_token.wait_with_output().unwrap();
    assert!(set.status.success(), "{}", text(&set.stderr));
    let mut settings = two_repositories();
    settings["tracker"] = json!({
        "kind": "github",
        "board": {"owner": "acme", "number": 1, "owner_type": "organization"},
        "repos": ["acme/api"], "default_repo": "acme/api", "reader": "alice",
    });
    lab.server.settings(&lab.alice, settings).unwrap();
    let verifier = lab.bin.join("verify-label");
    fs::write(&verifier, VERIFIER).unwrap();
    fs::set_permissions(&verifier, fs::Permissions::from_mode(0o700)).unwrap();
    let digest: String = Sha256::digest(VERIFIER.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let path = lab.api.join(".git/yw/run.toml");
    let mut policy = fs::read_to_string(&path).unwrap();
    policy.push_str("\n[run.labels]\n");
    if enabled {
        policy.push_str(&format!("{event} = \"factory: {event}\"\n"));
    }
    policy.push_str(&format!(
        "[run.labels.{event}_verifier]\nprogram = {:?}\nsha256 = \"{digest}\"\ntimeout = \"3s\"\n",
        verifier.canonicalize().unwrap()
    ));
    fs::write(path, policy).unwrap();
    lab
}

fn counts(lab: &Lab) -> u64 {
    let status = lab.yw(&["--json", "tracker", "status"]);
    assert!(status.status.success(), "{}", text(&status.stderr));
    let json: Value = serde_json::from_slice(&status.stdout).unwrap();
    json["actions"]["queued"].as_u64().unwrap_or_default()
}

#[test]
fn a_run_that_a_listener_tells_of_is_waited_for() {
    let lab = tracking_lab("delivered", true);
    let ran = lab.yw(&["run", &lab.item(31, "Round the refund")]);
    let key = Lab::key(&ran);
    // As a process holds it that only settles the run: with no word of who it is.
    let hold = fs::File::open(lab.journal(&key).with_file_name("driver")).unwrap();
    hold.try_lock().unwrap();
    let reconciled = std::thread::scope(|scope| {
        let reconciling = scope.spawn(|| lab.yw(&["run", "reconcile", &key]));
        std::thread::sleep(Duration::from_secs(2));
        hold.unlock().unwrap();
        reconciling.join().unwrap()
    });
    assert!(reconciled.status.success(), "{}", text(&reconciled.stderr));
}

#[test]
fn a_verified_release_queues_a_label_for_each_linked_issue_once_without_a_merge() {
    let lab = tracking_lab("delivered", true);
    let first = lab.item(31, "Round the refund");
    let second = lab.item(32, "Show the rounded amount");
    let claim = lab.yw(&["claim", &second]);
    assert!(claim.status.success(), "{}", text(&claim.stderr));
    let ran = lab.yw(&["run", &first, "--related", &second]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    let queued = counts(&lab);
    fs::write(lab.bin.join("proof"), "release_inclusion").unwrap();
    for attempt in 1..=2 {
        let reconciled = lab.yw(&["run", "reconcile", &key]);
        assert!(reconciled.status.success(), "{}", text(&reconciled.stderr));
        assert_eq!(
            lab.server.requests_to(LABEL_ROUTE),
            2,
            "attempt {attempt}: {}",
            text(&reconciled.stdout)
        );
    }
    assert_eq!(counts(&lab), queued + 2);
    assert_eq!(
        lab.item_json(&first)["claim"]["review"]["prs"][0],
        "acme/api#7"
    );
    assert_eq!(
        fs::read_to_string(lab.bin.join("verifier-calls"))
            .unwrap()
            .lines()
            .count(),
        2
    );
    assert!(!lab.calls_of("forge").contains("/labels"));
}

#[test]
fn a_terminal_run_needs_factory_closure_proof_before_filing_its_opted_in_label() {
    let lab = tracking_lab("closed", true);
    let item = lab.item(31, "Round the refund");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    fs::write(lab.bin.join("state"), "CLOSED").unwrap();
    let status = lab.yw(&["run", "status"]);
    assert!(
        text(&status.stdout).contains("closed without a merge"),
        "{}",
        text(&status.stdout)
    );
    assert_eq!(lab.server.requests_to(LABEL_ROUTE), 0);
    for proof in [None, Some("manual_closure"), Some("stalled")] {
        if let Some(proof) = proof {
            fs::write(lab.bin.join("proof"), proof).unwrap();
        }
        let started = Instant::now();
        let pending = lab.yw(&["run", "reconcile", &key]);
        assert!(pending.status.success(), "{}", text(&pending.stderr));
        assert!(
            text(&pending.stdout).contains("pending"),
            "{}",
            text(&pending.stdout)
        );
        if proof == Some("stalled") {
            assert!(
                text(&pending.stdout).contains("verifier timed out"),
                "{}",
                text(&pending.stdout)
            );
        }
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(lab.server.requests_to(LABEL_ROUTE), 0);
    }
    fs::write(lab.bin.join("proof"), "factory_closure").unwrap();
    let verifier = lab.bin.join("verify-label");
    fs::write(
        &verifier,
        format!("{VERIFIER}\n# changed after the run started\n"),
    )
    .unwrap();
    let changed = lab.yw(&["run", "reconcile", &key]);
    assert!(changed.status.success(), "{}", text(&changed.stderr));
    assert!(text(&changed.stdout).contains("pending"));
    assert_eq!(lab.server.requests_to(LABEL_ROUTE), 0);
    fs::write(verifier, VERIFIER).unwrap();
    let filed = lab.yw(&["run", "reconcile", &key]);
    assert!(filed.status.success(), "{}", text(&filed.stderr));
    assert_eq!(
        lab.server.requests_to(LABEL_ROUTE),
        1,
        "{}",
        text(&filed.stdout)
    );
}

#[test]
fn factory_closure_evidence_alone_does_not_opt_in_to_a_label() {
    let lab = tracking_lab("closed", false);
    let item = lab.item(31, "Round the refund");
    let ran = lab.yw(&["run", &item]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    fs::write(lab.bin.join("proof"), "factory_closure").unwrap();
    let reconciled = lab.yw(&["run", "reconcile", &Lab::key(&ran)]);
    assert!(reconciled.status.success(), "{}", text(&reconciled.stderr));
    assert_eq!(lab.server.requests_to(LABEL_ROUTE), 0);
    assert!(!lab.bin.join("verifier-calls").is_file());
}

#[test]
fn an_issue_opened_after_the_claim_is_pinned_before_verification() {
    let lab = tracking_lab("delivered", true);
    let first = lab.item(31, "Round the refund");
    let ran = lab.yw(&["run", &first]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    let path = fs::read_dir(lab.root.path().join("alice/state/runs"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|p| p.path().join(&key).join("run.json"))
        .find(|p| p.is_file())
        .unwrap();
    let read = || serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();
    let mut record = read();
    let issue = record["primary"]["issue"].take();
    assert!(!issue.is_null());
    fs::write(&path, serde_json::to_vec(&record).unwrap()).unwrap();
    let pending = lab.yw(&["run", "reconcile", &key]);
    assert!(pending.status.success(), "{}", text(&pending.stderr));
    assert_eq!(read()["primary"]["issue"], issue);
    assert_eq!(lab.server.requests_to(LABEL_ROUTE), 0);
    fs::write(lab.bin.join("proof"), "release_inclusion").unwrap();
    let sent = lab.yw(&["run", "reconcile", &key]);
    assert!(sent.status.success(), "{}", text(&sent.stderr));
    assert_eq!(
        lab.server.requests_to(LABEL_ROUTE),
        1,
        "{}",
        text(&sent.stdout)
    );
}

#[test]
fn a_run_vouches_for_the_commit_that_it_published_and_for_none_that_it_found_in_the_pull_request() {
    let lab = tracking_lab("delivered", true);
    let ran = lab.yw(&["run", &lab.item(31, "Round the refund")]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let key = Lab::key(&ran);
    let journal = lab.journal(&key);
    let mut record: Value = serde_json::from_slice(&fs::read(&journal).unwrap()).unwrap();
    let published = record["publication"]["target"].clone();
    record["publication"]["phase"] = json!({"began_in": {"pull": "acme/api#7"}});
    record["publication"]["target"]["head"] = json!("c".repeat(40));
    fs::write(lab.bin.join("proof"), "release_inclusion").unwrap();
    let calls = lab.bin.join("verifier-calls");
    let mut reconciles = |earlier: Value| {
        record["text_of"] = earlier;
        fs::write(&journal, serde_json::to_vec(&record).unwrap()).unwrap();
        let reconciled = lab.yw(&["run", "reconcile", &key]);
        assert!(reconciled.status.success(), "{}", text(&reconciled.stderr));
        text(&reconciled.stdout)
    };

    let out = reconciles(json!([]));
    assert!(out.contains("pending"), "{out}");
    assert!(!calls.exists(), "{out}");
    assert_eq!(lab.server.requests_to(LABEL_ROUTE), 0);

    let out = reconciles(json!([published]));
    assert_eq!(lab.server.requests_to(LABEL_ROUTE), 1, "{out}");
    let facts: Value = serde_json::from_slice(&fs::read(&calls).unwrap()).unwrap();
    assert_eq!(facts["checked_sha"], published["head"]);
}
