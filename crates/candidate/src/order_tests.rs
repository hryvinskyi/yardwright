//! In which order changes are joined, and what keeps them from it.

use std::collections::BTreeSet;

use super::*;
use crate::change::{Need, Revision};

fn name(text: &str) -> ChangeName {
    ChangeName::parse(text).unwrap()
}

/// A change that needs those named, as the project says.
fn change(called: &str, needs: &[&str]) -> Change {
    let needs = needs.iter().map(|one| Need {
        of: Needed::Change(name(one)),
        known_from: "the project".to_owned(),
    });
    Change {
        name: name(called),
        revision: Revision::parse("a".repeat(40)).unwrap(),
        needs: needs.collect(),
        is_in_base: false,
    }
}

fn without(names: &[&str]) -> BTreeSet<ChangeName> {
    names.iter().map(|one| name(one)).collect()
}

fn names(changes: &[Change]) -> Vec<&str> {
    changes.iter().map(|one| one.name.as_str()).collect()
}

#[test]
fn a_change_comes_after_all_that_it_needs_and_else_as_it_was_given() {
    for (given, wanted) in [
        (vec![change("a", &[]), change("b", &[])], vec!["a", "b"]),
        (
            vec![
                change("top", &["middle"]),
                change("middle", &["low"]),
                change("beside", &[]),
                change("low", &[]),
            ],
            vec!["beside", "low", "middle", "top"],
        ),
    ] {
        let arranged = arrange(given, &without(&[])).unwrap();
        assert_eq!(names(&arranged.order), wanted);
    }
}

#[test]
fn what_the_base_holds_is_not_joined_and_whoever_needs_it_has_it() {
    let held = Change {
        is_in_base: true,
        ..change("held", &["gone long ago"])
    };
    // To leave it out takes nothing away either: it is in the base all the same.
    for (left_out, in_base) in [(without(&[]), vec!["held"]), (without(&["held"]), vec![])] {
        let changes = vec![change("new", &["held"]), held.clone()];
        let arranged = arrange(changes, &left_out).unwrap();
        assert_eq!(names(&arranged.order), ["new"]);
        assert_eq!(names(&arranged.in_base), in_base);
    }
}

#[test]
fn a_change_left_out_takes_none_with_it_in_silence() {
    let changes = || {
        vec![
            change("#12", &[]),
            change("#13", &["#12"]),
            change("#14", &[]),
        ]
    };
    let arranged = arrange(changes(), &without(&["#12", "#13"])).unwrap();
    assert_eq!(names(&arranged.order), ["#14"]);
    let refused = arrange(changes(), &without(&["#12"])).unwrap_err();
    assert_eq!(
        refused,
        [Problem::LeftOut {
            change: name("#13"),
            needs: name("#12"),
            known_from: "the project".to_owned(),
        }]
    );
}

#[test]
fn all_that_is_wrong_is_said_at_once() {
    let outside = Need {
        of: Needed::Outside("#7 Rename the column".to_owned()),
        known_from: "the tracker".to_owned(),
    };
    let waits = Change {
        needs: vec![outside],
        ..change("waits", &[])
    };
    let changes = vec![
        change("one", &["two"]),
        change("two", &["one"]),
        change("behind", &["one"]),
        change("itself", &["itself"]),
        waits,
        change("lost", &["nobody"]),
        change("same", &[]),
        change("same", &[]),
    ];
    let missing = |change: &str, needs: &str, known_from: &str| Problem::Missing {
        change: name(change),
        needs: needs.to_owned(),
        known_from: known_from.to_owned(),
    };
    assert_eq!(
        arrange(changes, &without(&["unknown"])).unwrap_err(),
        [
            Problem::Twice(name("same")),
            Problem::NotThere(name("unknown")),
            missing("waits", "#7 Rename the column", "the tracker"),
            missing("lost", "nobody", "the project"),
            Problem::Cycle(vec![name("one"), name("two")]),
            Problem::Cycle(vec![name("itself")]),
        ]
    );
    let round = Problem::Cycle(vec![name("one"), name("two")]).to_string();
    assert!(round.ends_with("one → two → one"), "{round}");
}

#[test]
fn nothing_to_join_is_a_problem_of_its_own() {
    let held = Change {
        is_in_base: true,
        ..change("held", &[])
    };
    for (changes, left_out) in [
        (vec![], without(&[])),
        (vec![held], without(&[])),
        (vec![change("only", &[])], without(&["only"])),
    ] {
        assert_eq!(arrange(changes, &left_out), Err(vec![Problem::Nothing]));
    }
}
