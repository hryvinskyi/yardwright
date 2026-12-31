//! A proposal as the server tells it, for the tests of what is done with one.

use serde_json::{Value, json};

use yw_client::api::ShownProposal;

/// A proposal in a list, with what `more` says of it.
pub(super) fn proposal(digit: char, more: &Value) -> Value {
    let mut proposal = json!({
        "id": 12,
        "candidate": digit.to_string().repeat(64),
        "name": "release",
        "recipient": "production",
        "commit": digit.to_string().repeat(40),
        "changes": 1,
        "by": "bob",
        "at": "2026-03-02T09:00:00Z",
        "state": "closed",
        "approved": {"by": "alice", "at": "2026-03-02T10:00:00Z"},
        "led": null,
        "closed": {"by": "carol", "at": "2026-03-02T11:00:00Z"},
        "end": null,
    });
    put(&mut proposal, more);
    proposal
}

/// Candidate `a` as it is proposed.
pub(super) fn proposed() -> Value {
    let commit = "a".repeat(40);
    json!({
        "candidate": "a".repeat(64),
        "name": "release",
        "recipient": "production",
        "base": {"name": "main", "commit": "b".repeat(40)},
        "commit": commit,
        "changes": [{"name": "#12", "revision": commit, "title": "", "item": null, "adds": 2}],
        "check": {"by": ["tests"], "at": "2026-03-02T08:00:00Z", "host": "bob-mac"},
        "way": {
            "program": "example.deploy",
            "version": "2.1.0",
            "settings": {"service": "\"shop\""},
            "variables": ["SHOP_TOKEN"],
            "digest": "c".repeat(64),
        },
        "way_back": null,
        "by_hand": [],
    })
}

/// Candidate `a`, whose publication began, with what `more` says of it.
pub(super) fn shown(more: &Value) -> ShownProposal {
    let mut shown = json!({
        "proposal": proposal('a', &json!({"state": "publishing", "closed": null})),
        "proposed": proposed(),
        "key": "aaaaaaaaaaaa-12",
        "thread_id": null,
        "refused": null,
        "outside": null,
        "approval_stands": true,
        "overtaken": null,
        "approvers": ["alice"],
        "last_live": null,
        "failed_since": null,
    });
    put(&mut shown, more);
    serde_json::from_value(shown).unwrap()
}

/// Has the object `told` say what `more` says, and leaves the rest of it.
pub(super) fn put(told: &mut Value, more: &Value) {
    for (key, value) in more.as_object().unwrap() {
        if value.is_object() && told[key].is_object() {
            put(&mut told[key], value);
        } else {
            told[key] = value.clone();
        }
    }
}
