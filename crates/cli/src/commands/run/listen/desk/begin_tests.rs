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
    let pull =
        json!({"pr": "acme/widgets#12", "head": "b".repeat(40), "way": way, "agreed": agreed});
    json!({"from": {"pull": pull}})
}

/// The commit that was seen stays in the order: a command names the pull request alone.
#[test]
fn a_start_in_a_pull_request_is_asked_of_the_command_by_its_name_and_keeps_what_was_seen() {
    let order = start(&from_pull("go_on", &json!({})));
    let RunOrderWork::Start { from: asked, .. } = &order else {
        panic!("{order:?}");
    };
    let wanted = wanted(&order).unwrap();
    assert!(
        matches!(&wanted, Wanted::Start { from, .. } if from.is_some() && from.as_deref() == asked.as_ref()),
        "{wanted:?}"
    );
    assert_eq!(arguments(&wanted), ["1", "--pull=acme/widgets#12"]);
}

/// The settings of the machine stay as they are, so the command has to say what is chosen for the run.
#[test]
fn what_is_chosen_for_one_run_reaches_the_command_that_starts_it() {
    let chosen = json!({
        "from": {"run": "r-0123456789ab"}, "branch": "alice/round", "opens": "draft",
    });
    let ready = json!({"opens": "ready"});
    for (more, says) in [
        (
            chosen,
            &["--from=r-0123456789ab", "--branch=alice/round", "--draft"][..],
        ),
        (ready, &["--ready"]),
    ] {
        let wanted = wanted(&start(&more)).unwrap();
        assert_eq!(arguments(&wanted), [&["1"][..], says].concat());
    }
}

#[test]
fn a_start_whose_choices_do_not_go_together_is_refused_with_what_does_not_fit() {
    let mut named = from_pull("go_on", &json!({}));
    named["branch"] = json!("alice/round");
    let refused = wanted(&start(&named)).unwrap_err();
    assert_eq!(refused.code, "run_start_misfit");
    let why = refused.message;
    assert!(why.contains("has the branch of that"), "{why}");
}

/// What a person agreed to is in the order alone; the command says it again for whoever reads that.
#[test]
fn the_way_and_the_words_of_a_start_from_a_pull_request_reach_the_command_as_they_were_given() {
    for (way, agreed, says) in [
        ("beside", json!({}), &["--beside"][..]),
        (
            "go_on",
            json!({"their_branch": true}),
            &["--push-to-their-branch"],
        ),
        (
            "beside",
            json!({"fork_code": true}),
            &["--beside", "--run-fork-code"],
        ),
    ] {
        let wanted = wanted(&start(&from_pull(way, &agreed))).unwrap();
        let command = [&["1", "--pull=acme/widgets#12"][..], says].concat();
        assert_eq!(arguments(&wanted), command);
    }
}

/// Each of them is agreed to by what it names, so the command has to name the same.
#[test]
fn an_order_about_an_open_pull_request_reaches_the_command_with_the_base_or_the_commit_it_names() {
    let (run, head) = ("r-0123456789ab", "b".repeat(40));
    for (order, command) in [
        (json!({"kind": "publish", "run": run}), vec!["publish", run]),
        (
            json!({"kind": "retarget", "run": run, "base": "release/2", "moved": true}),
            vec!["retarget", run, "--base=release/2"],
        ),
        (
            json!({"kind": "go_on_from", "run": run, "head": head}),
            vec!["go-on-from", run, &head],
        ),
    ] {
        let wanted = wanted(&serde_json::from_value(order).unwrap()).unwrap();
        assert_eq!(arguments(&wanted), command);
        assert_eq!(begins(&wanted).map(RunKey::as_str), Some(run));
    }
}
