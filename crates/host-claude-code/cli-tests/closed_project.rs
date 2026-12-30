//! A run at work whose project takes no changes any more.

use super::clean_up::{BEAT, begun, log, wait_until, wait_until_over};
use super::diagnostics::{prepared_slot, settings};
use super::*;
use crate::support::canonical;

#[test]
fn a_run_stops_when_its_project_is_to_be_deleted_and_says_when_and_where_its_work_is() {
    let lab = lab(true);
    settings(&lab, "worktree = 'pool'");
    let slot = prepared_slot(&lab);
    let item = lab.item(270, "Skip refunds of zero");
    fs::write(lab.bin.join("hang-implement"), "").unwrap();
    // It asks for its hold every half a minute, and soon again when the server did not hear it.
    lab.server.refuse_once("POST", BEAT);
    let (mut running, key) = begun(&lab, &item);
    wait_until(&mut running, "its agent works", || {
        lab.bin.join("agent").exists() && lab.server.requests_to(BEAT) > 0
    });
    let browser = lab.server.browser(&lab.alice).unwrap();
    browser
        .change("/ui/api/project/end", &json!({"slug": "acme"}))
        .unwrap();

    wait_until_over(&mut running);
    let ended = running.wait_with_output().unwrap();
    let said = text(&ended.stderr);
    assert_eq!(ended.status.code(), Some(1), "{said}");
    let when = "its project is to be deleted on 2026-03-09 09:00 UTC, as alice asked";
    assert!(
        said.contains(&format!("Run {key} stops: {when}.")),
        "{said}"
    );
    let branch = lab.branch(&item);
    let stays = format!("What run {key} did stays on this machine, on the branch {branch} in ");
    let (_, place) = said.split_once(&stays).expect(&said);
    let (tree, _) = place.split_once(". If the project is kept").expect(&said);
    assert_eq!(canonical(tree.as_ref()), canonical(&slot));
    let log = log(&lab, &key);
    assert!(log.contains("stop_project"), "{log}");
    assert!(!log.contains("stop_lease"), "{log}");
    assert!(!agent_runs(&lab));
    assert!(git(&lab.api, &["show", &format!("{branch}:refund.rs")]).contains("skip_zero"));

    let kept = lab.yw(&["admin", "project", "keep"]);
    assert!(kept.status.success(), "{}", text(&kept.stderr));
    let resumed = lab.yw(&["run", "resume", &key]);
    assert!(resumed.status.success(), "{}", text(&resumed.stderr));
    assert_eq!(lab.item_json(&item)["claim"], Value::Null);
    assert_eq!(lab.server.requests_to("/v1/worktrees/release"), 1);
}
