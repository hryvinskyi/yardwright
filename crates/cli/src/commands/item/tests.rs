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
