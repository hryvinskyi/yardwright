use serde_json::json;

use super::*;

/// The context of an item with one merged pull request deployed to `deployed_to`, and one note
/// written on GitHub by `tracker_author` when given.
fn context(deployed_to: &[&str], tracker_author: Option<&str>) -> ItemContext {
    serde_json::from_value(json!({
        "stage": "claimed", "severity": null, "module": null, "environment": null,
        "work_type": null, "summary": "", "link": null,
        "holds": [], "holds_left_out": 0,
        "pull_requests": [{"pr": "acme/widgets#7", "state": "merged",
                           "merge_commit": "2222222222222222222222222222222222222222",
                           "deployed_to": deployed_to}],
        "pull_requests_left_out": 0,
        "links": [], "links_left_out": 0, "footprints": [], "footprints_left_out": 0,
        "evidence": [], "evidence_left_out": 0,
        "notes": [{"id": 1, "author": "alice", "at": "2026-03-02T09:00:00Z",
                   "text": "Seen on the export too.", "published": false,
                   "tracker_author": tracker_author}],
        "notes_left_out": 0,
    }))
    .unwrap()
}

#[test]
fn a_pull_request_names_where_its_merge_was_deployed_and_an_outside_note_its_github_login() {
    let mut text = String::new();
    context_text(
        &mut text,
        ItemId(12),
        &context(&["production", "staging"], Some("dave-gh")),
    );
    assert!(
        text.contains("Pull request acme/widgets#7 (merged, deployed to production, staging)"),
        "{text}"
    );
    assert!(
        text.contains("dave-gh on GitHub: Seen on the export too."),
        "{text}"
    );

    let mut text = String::new();
    context_text(&mut text, ItemId(12), &context(&[], None));
    assert!(
        text.contains("Pull request acme/widgets#7 (merged)"),
        "{text}"
    );
    assert!(text.contains("alice: Seen on the export too."), "{text}");
}

#[test]
fn a_line_of_history_says_when_only_a_newer_yw_reads_the_event() {
    let line = |kind: &str, payload: serde_json::Value| {
        let event = serde_json::from_value(json!({
            "id": 12, "at": "2026-03-02T09:00:00Z", "kind": kind, "payload": payload,
            "members": {"2": "alice"}
        }));
        event_line(&event.unwrap())
    };
    let known = line(
        "item_moved",
        json!({"item": 7, "by": 2, "reason": "sooner", "before": "V", "after": "F"}),
    );
    assert!(known.ends_with(" item_moved"), "{known}");
    let newer = line("item_praised", json!({"item": 7}));
    assert!(
        newer.ends_with(" item_praised (a newer yw reads what it says)"),
        "{newer}"
    );
}

#[test]
fn a_check_that_was_recorded_already_says_how_a_later_one_is_told_apart() {
    let answer = |commit: Option<&str>| {
        let recorded = json!({
            "item": 12, "existing": true,
            "outcome": {
                "result": "passed", "commit": commit, "summary": "The totals agree",
                "needs_person": null, "hold": null, "by": "bob", "at": "2026-03-02T09:00:00Z",
                "standing": "current",
            },
        });
        qa_recorded_text(&serde_json::from_value(recorded).unwrap())
    };
    let same = "Nothing changed: this outcome of #12 is recorded already.";
    assert_eq!(answer(Some("3f2a91c")), same);
    assert_eq!(
        answer(None),
        format!("{same} If the work was checked again, name the commit with --commit.")
    );
}

#[test]
fn the_last_qa_outcome_is_a_line_that_says_when_it_is_about_other_work() {
    let line = |commit: Option<&str>, standing: &str| {
        let mut answer = serde_json::to_value(context(&[], None)).unwrap();
        answer["qa"] = json!({
            "result": "blocked", "commit": commit, "summary": "The invoice shows two addresses",
            "needs_person": null, "hold": null, "by": "bob", "at": "2026-03-02T09:00:00Z",
            "standing": standing,
        });
        let mut text = String::new();
        context_text(
            &mut text,
            ItemId(12),
            &serde_json::from_value(answer).unwrap(),
        );
        text.lines()
            .find(|line| line.starts_with("QA "))
            .map(str::to_owned)
    };
    let full = Some("3f2a91c04b5d6e7f8091a2b3c4d5e6f708192a3b");
    let said = "QA blocked at 3f2a91c, by bob: The invoice shows two addresses";
    assert_eq!(line(full, "current").as_deref(), Some(said));
    assert_eq!(
        line(full, "other_commit"),
        Some(format!("{said} (the pull request is at another commit)"))
    );
    assert_eq!(
        line(full, "went_back"),
        Some(format!("{said} (the work went back since)"))
    );
    assert_eq!(
        line(None, "current").as_deref(),
        Some("QA blocked, by bob: The invoice shows two addresses")
    );
}
