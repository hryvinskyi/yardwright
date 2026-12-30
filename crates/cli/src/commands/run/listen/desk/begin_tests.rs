//! What this machine takes on of what the server passes to it, and the command that does it.

use serde_json::{Value, json};

use super::*;

/// The order to start a run of item 1 with `more` said of the start.
fn start(more: &Value) -> RunOrderWork {
    let mut order = json!({
        "kind": "start", "item": 1, "areas": [], "seen": "a".repeat(64),
    });
    for (key, value) in more.as_object().unwrap() {
        order[key] = value.clone();
    }
    serde_json::from_value(order).unwrap()
}

fn from_pull(way: &str, agreed: &Value) -> Value {
    let pull = json!({"number": 12, "head": "b".repeat(40), "way": way, "agreed": agreed});
    json!({"from": {"pull": pull}})
}

/// The commit that was seen stays in the order: a command names the pull request alone.
#[test]
fn a_start_in_a_pull_request_is_asked_of_the_command_by_its_number_and_keeps_what_was_seen() {
    let order = start(&from_pull("go_on", &json!({})));
    let RunOrderWork::Start { from: asked, .. } = &order else {
        panic!("{order:?}");
    };
    let wanted = wanted(&order).unwrap();
    assert!(
        matches!(&wanted, Wanted::Start { from, .. } if from == asked && from.is_some()),
        "{wanted:?}"
    );
    assert_eq!(arguments(&wanted), ["1", "--pull=12"]);
}

#[test]
fn a_start_that_this_yw_does_not_do_is_refused_and_not_done_in_another_way() {
    let mut named = from_pull("go_on", &json!({}));
    named["branch"] = json!("alice/round");
    for more in [
        from_pull("beside", &json!({})),
        from_pull("go_on", &json!({"their_branch": true})),
        from_pull("go_on", &json!({"fork_code": true})),
        json!({"from": {"run": "r-0123456789ab"}}),
        json!({"branch": "alice/round"}),
        json!({"opens": "draft"}),
        named,
    ] {
        let refused = wanted(&start(&more)).unwrap_err();
        assert_eq!(refused.code, "run_order_unknown", "{more}");
    }
}
