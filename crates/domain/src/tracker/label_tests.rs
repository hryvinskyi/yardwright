use serde_json::json;
use time::OffsetDateTime;

use super::{Action, ActionOn, ActionPayload, ActionState, Arrival, blockers};
use crate::ids::{ActionId, ItemId, MemberId};

fn payload(label: &str) -> serde_json::Value {
    json!({
        "kind": "add_issue_label",
        "target": {"repo": "acme/widgets", "number": 7},
        "label": label,
        "run": "run-a",
        "event": "delivered",
        "event_ref": "release-1",
        "pr": "acme/widgets#10",
        "checked_sha": "a".repeat(40),
    })
}

#[test]
fn an_issue_label_accepts_a_name_and_refuses_empty_or_unsafe_names() {
    assert!(serde_json::from_value::<ActionPayload>(payload("factory: delivered")).is_ok());
    for label in ["", " padded", "two\nlines", &"a".repeat(101)] {
        assert!(
            serde_json::from_value::<ActionPayload>(payload(label)).is_err(),
            "{label:?}"
        );
    }
}

#[test]
fn labels_on_one_item_are_independent_but_wait_for_its_issue_to_open() {
    let delivery: ActionPayload = serde_json::from_value(payload("delivered")).unwrap();
    let at = OffsetDateTime::UNIX_EPOCH;
    let waiting = Action {
        id: ActionId(1),
        on: ActionOn::Item(ItemId(51)),
        key: None,
        author: Some(MemberId(11)),
        payload: delivery.clone(),
        login: None,
        state: ActionState::WaitingForToken,
        attempts: 0,
        not_before: None,
        last_error: None,
        result: None,
        version: 1,
        created_at: at,
        updated_at: at,
    };
    let mut removed = waiting.clone();
    removed.block(at, super::MEMBER_REMOVED).unwrap();
    assert!(removed.retry(at, MemberId(22)).is_err());
    assert_eq!(removed.author, Some(MemberId(11)));
    assert_eq!(removed.state, ActionState::Blocked);
    let next = Action {
        id: ActionId(2),
        state: ActionState::Queued,
        ..waiting.clone()
    };
    let opening = Action {
        id: ActionId(3),
        payload: serde_json::from_value(json!({
            "kind": "create_issue", "repo": "acme/widgets", "title": "Work", "body": "Details"
        }))
        .unwrap(),
        ..next.clone()
    };
    assert_eq!(
        delivery
            .kind()
            .rules()
            .arrival(std::slice::from_ref(&waiting)),
        Arrival::Insert { cancel: vec![] }
    );
    assert_eq!(
        blockers(&next, &[waiting, opening])
            .iter()
            .map(|action| action.id)
            .collect::<Vec<_>>(),
        [ActionId(3)]
    );
}
