use serde_json::{from_value, json, to_value};

use super::*;
use crate::run::commands::{CommandsFault, CommandsPlace};

#[test]
fn what_stands_is_told_as_one_look_with_what_a_choice_needs() {
    let digest = "0".repeat(64);
    let told = json!({
        "folder": "/srv/widgets", "files": 7, "has_settings": false,
        "components": [
            {"root": "", "kind": "npm", "name": "widgets", "file": "package.json", "packages": 2, "is_known": true},
            {"root": "docs", "kind": "docs", "documents": 3, "is_known": false, "by": "example.docs"},
        ],
        "proposals": [{
            "id": "check::npm:test", "root": "", "kind": "npm", "name": "test",
            "commands": [{"text": "npm run test", "program": "npm", "is_here": false}],
            "runs": [{"text": "node --test", "more": 4}],
            "said_by": [{"file": "package.json", "line": 3}, {"file": "README.md"}],
            "certainty": "named", "in_workflow": true, "part": "checks", "row": "test",
            "stands": "changed", "now": "npm test", "is_marked": true,
        }],
        "without_room": 1,
        "not_named": [{"part": "prepare", "row": "npm", "command": "npm ci"}],
        "questions": [{"root": "web", "kind": "npm", "files": ["package-lock.json", "yarn.lock"]}],
        "uncovered": [{"extension": "zig", "files": 5}],
        "not_read": {
            "files": [{"file": "web/package.json", "why": "it is too large"}],
            "commands": {".github/workflows/ci.yml": 2},
            "unfit_commands": 1, "packages": 2, "components": 3, "proposals": 4, "unnamed_files": 5,
            "repositories": ["vendor/other"],
        },
        "base": {"unsaid": {"why": {"unknown": "origin"}, "begins": "origin/main"}},
        "not_told": 6, "digest": digest, "made": ["k-1"],
    });
    let standing: StandingProject = from_value(told.clone()).unwrap();
    assert_eq!(
        standing.found.components[0].holds,
        ComponentHolds::Packages(2)
    );
    assert_eq!(to_value(&standing).unwrap(), told);
}

#[test]
fn a_person_takes_a_proposal_leaves_it_or_says_the_command_and_adds_checks_of_their_own() {
    let read = |draft| from_value::<ProjectDraft>(draft);
    let draft = read(json!({
        "proposals": {"one": "take", "two": "leave", "three": {"set": "make test"}},
        "checks": [{"name": "own", "command": "./own"}],
    }));
    let draft = draft.unwrap();
    let said = ["one", "two", "three"].map(|id| draft.proposals[id].clone());
    let set = ProposalChoice::Set("make test".to_owned());
    assert_eq!(said, [ProposalChoice::Take, ProposalChoice::Leave, set]);
    assert_eq!(draft.checks[0].command, "./own");
    for unread in [
        json!({"proposal": {}}),
        json!({"proposals": {"one": "maybe"}}),
        json!({"checks": [{"name": "own", "command": "./own", "timeout": 5}]}),
    ] {
        assert!(read(unread.clone()).is_err(), "{unread}");
    }
}

#[test]
fn a_row_that_cannot_be_is_told_by_its_name_beside_its_place() {
    let refused = CommandsFieldRefused {
        place: CommandsPlace {
            part: CommandsPart::Checks,
            row: Some(1),
            field: None,
        },
        why: CommandsFault::Twice,
    };
    let name = Some("lint".to_owned());
    let refusal = ProjectRefusal::Choice(ChoiceFault::Row { name, refused });
    let told = to_value(&refusal).unwrap();
    assert_eq!(told["choice"]["row"]["name"], "lint", "{told}");
    assert_eq!(from_value::<ProjectRefusal>(told).unwrap(), refusal);
}
