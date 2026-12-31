//! What a machine offers to begin a run from, and what it says of a conflict and of deleted work.

use serde_json::{Value, json};

use super::ask::{MachineAnswer, RunWant};
use super::conflicts::BaseConflicts;
use super::deletion::WorkDeletion;
use super::foreign_line::ForeignLine;
use super::starts::Starts;
use super::tree::{OpenedTree, RunTrees};

fn pull(number: u64) -> Value {
    json!({
        "pr": format!("acme/widgets#{number}"), "title": "Round <b>half</b> up", "author": "bob",
        "branch": "bob/12-rates", "base": "main", "head": "a".repeat(40),
        "is_own": false, "is_draft": true, "is_fork": false,
    })
}

fn run(number: usize) -> Value {
    json!({
        "run": format!("r-{number:012x}"), "item": 42, "branch": "alice/42-round",
        "pull": "acme/widgets#7",
    })
}

fn starts(pulls: u64, branches: usize, runs: usize) -> Value {
    let branches: Vec<String> = (0..branches).map(|n| format!("release-{n}")).collect();
    json!({
        "pulls": {"listed": {"pulls": (1..=pulls).map(pull).collect::<Vec<_>>(), "rest": "more"}},
        "branches": branches,
        "all_branches": true,
        "runs": (0..runs).map(run).collect::<Vec<_>>(),
        "all_runs": false,
    })
}

#[test]
fn a_machine_offers_50_pull_requests_1000_branches_and_50_runs_at_most() {
    let read = |told: Value| serde_json::from_value::<Starts>(told);
    let most = starts(50, 1000, 50);
    assert_eq!(
        serde_json::to_value(read(most.clone()).unwrap()).unwrap(),
        most
    );
    for beyond in [starts(51, 0, 0), starts(0, 1001, 0), starts(0, 0, 51)] {
        assert!(read(beyond).is_err());
    }
}

#[test]
fn a_machine_offers_its_branches_and_runs_when_the_forge_does_not_answer() {
    let mut told = starts(0, 1, 1);
    told["pulls"] = json!({"unread": {"why": "the forge does not answer"}});
    let read: Starts = serde_json::from_value(told.clone()).unwrap();
    assert_eq!(serde_json::to_value(read).unwrap(), told);
}

#[test]
fn a_machine_names_the_commit_a_pull_request_shows_in_full() {
    let mut told = starts(1, 0, 0);
    told["pulls"]["listed"]["pulls"][0]["head"] = json!("aaaaaaa");
    let refused = serde_json::from_value::<Starts>(told).unwrap_err();
    assert!(refused.to_string().contains("in full"), "{refused}");
}

#[test]
fn what_others_wrote_is_told_on_one_line_with_its_hidden_characters_and_no_control_ones() {
    for (text, told) in [
        ("Round\thalf\r\nup\u{7}", "Round half up"),
        ("Round \u{202e}half", "Round \u{202e}half"),
        ("", ""),
        (&"a".repeat(301), &"a".repeat(300)),
    ] {
        assert_eq!(ForeignLine::of(text).as_str(), told, "{text:?}");
    }
    assert!(ForeignLine::parse("Round\nhalf").is_err());
    assert!(ForeignLine::parse(&"a".repeat(301)).is_err());
}

#[test]
fn each_answer_about_a_conflict_and_about_deleted_work_is_told_apart() {
    for told in [
        json!({"standing": "reckoning"}),
        json!({"standing": "none"}),
        json!({"standing": "in_files", "files": {"names": ["src/rates.rs"], "whole": true}}),
        json!({"standing": "unnamed"}),
        json!({"standing": "unknown", "why": "git there is older than 2.41"}),
    ] {
        let read: BaseConflicts = serde_json::from_value(told.clone()).unwrap();
        assert_eq!(serde_json::to_value(read).unwrap(), told);
    }
    for told in [
        json!({"standing": "deleting"}),
        json!({"standing": "deleted"}),
        json!({
            "standing": "only_here", "tip": "a".repeat(40),
            "commits": [{"commit": "b".repeat(40), "title": ""}], "more": 3,
        }),
        json!({"standing": "kept", "why": "the tree has changes that are saved nowhere"}),
    ] {
        let read: WorkDeletion = serde_json::from_value(told.clone()).unwrap();
        assert_eq!(serde_json::to_value(read).unwrap(), told);
    }
}

#[test]
fn a_machine_names_20_of_the_commits_that_would_be_lost_at_most() {
    let read = |count: usize| {
        let commit = json!({"commit": "b".repeat(40), "title": "Round half up"});
        serde_json::from_value::<WorkDeletion>(json!({
            "standing": "only_here", "tip": "a".repeat(40),
            "commits": vec![commit; count], "more": 0,
        }))
    };
    assert!(read(20).is_ok());
    assert!(read(21).is_err());
}

#[test]
fn a_conflict_and_deleted_work_are_answered_each_by_its_own_answer_alone() {
    let trees = MachineAnswer::Trees {
        trees: RunTrees {
            own: None,
            opened: OpenedTree::Closed { why: None },
        },
    };
    let conflicts = MachineAnswer::Conflicts {
        conflicts: BaseConflicts::None,
    };
    let deletion = MachineAnswer::Deletion {
        deletion: WorkDeletion::Deleted,
    };
    for (want, answered) in [
        (RunWant::Trees, [true, false, false]),
        (RunWant::Conflicts, [false, true, false]),
        (RunWant::DeleteWork { loses: None }, [false, false, true]),
    ] {
        let by = [&trees, &conflicts, &deletion].map(|answer| want.is_answered_by(answer));
        assert_eq!(by, answered, "{want:?}");
    }
}
