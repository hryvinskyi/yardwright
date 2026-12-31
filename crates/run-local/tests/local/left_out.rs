//! What a candidate lacks of the version before it, with real git.

use std::fs;

use yw_domain::commit::CommitSha;
use yw_domain::proposal::{HowLeft, LeftOut, ProposedCandidate, ProposedName};
use yw_run_local::{NotCompared, left_out};

use crate::assembled_commits::{bench, change, commit, joined};
use crate::trees::{Bench, git};

/// A candidate of `changes` on `base`, joined in their order.
fn candidate(
    bench: &Bench,
    digit: char,
    base: (&str, &CommitSha),
    changes: &[(&str, &CommitSha)],
) -> ProposedCandidate {
    let whole = (changes.iter()).fold(base.1.clone(), |onto, (_, revision)| {
        joined(&bench.trees, &onto, revision)
    });
    let changes: Vec<_> = (changes.iter())
        .map(|(name, revision)| {
            serde_json::json!({"name": name, "revision": revision, "title": "", "item": null, "adds": 1})
        })
        .collect();
    let proposed = serde_json::json!({
        "candidate": digit.to_string().repeat(64),
        "name": "release",
        "recipient": "production",
        "base": {"name": base.0, "commit": base.1},
        "commit": whole,
        "changes": changes,
        "check": {"by": ["tests"], "at": "2026-03-02T08:00:00Z", "host": "bob-mac"},
        "way": {"program": "example.deploy", "version": "2.1.0", "settings": {}, "variables": [], "digest": "c".repeat(64)},
        "way_back": null,
        "by_hand": [],
    });
    serde_json::from_value(proposed).unwrap()
}

/// The base and the changes that are told of, each with what is known of it.
fn told(left: &LeftOut) -> (Option<HowLeft>, Vec<(&str, HowLeft)>) {
    let changes = left.changes.iter();
    (
        left.base.as_ref().map(|base| base.how),
        changes.map(|one| (one.name.as_str(), one.how)).collect(),
    )
}

#[test]
fn a_candidate_that_stands_on_an_older_release_lacks_what_the_last_one_stood_on() {
    let bench = bench();
    let main = commit(&bench.remote, "main");
    let one = change(&bench, "one", "main", "one.txt", "one\n");
    let two = change(&bench, "two", "main", "two.txt", "two\n");
    let three = change(&bench, "three", "main", "three.txt", "three\n");
    let first = candidate(&bench, '1', ("v1", &main), &[("#1", &one)]);
    let last = candidate(&bench, '2', ("v2", &first.commit), &[("#2", &two)]);

    let behind = candidate(&bench, '3', ("v1", &main), &[("#2", &two), ("#3", &three)]);
    let left = left_out(&bench.trees, &behind, &last).unwrap();
    assert_eq!(left.since, last.candidate);
    assert_eq!(told(&left), (Some(HowLeft::Missing), vec![]));

    let without = candidate(&bench, '4', ("v2", &first.commit), &[("#3", &three)]);
    let left = left_out(&bench.trees, &without, &last).unwrap();
    assert_eq!(told(&left), (None, vec![("#2", HowLeft::Missing)]));

    let after = candidate(&bench, '5', ("v3", &last.commit), &[("#3", &three)]);
    assert!(left_out(&bench.trees, &after, &last).unwrap().is_nothing());
}

#[test]
fn a_change_that_the_base_took_in_as_one_commit_is_held_until_somebody_takes_it_out() {
    let bench = bench();
    let main = commit(&bench.remote, "main");
    let one = change(&bench, "one", "main", "one.txt", "one\n");
    let two = change(&bench, "two", "main", "two.txt", "two\n");
    let last = candidate(&bench, '1', ("main", &main), &[("#1", &one)]);
    let dir = &bench.remote;
    git(dir, &["merge", "-q", "--squash", "one"]);
    git(dir, &["commit", "-q", "-m", "Change one (#1)"]);
    git(&bench.checkout, &["fetch", "-q"]);
    let squashed = commit(dir, "main");
    let next = candidate(&bench, '2', ("main", &squashed), &[("#2", &two)]);
    assert!(left_out(&bench.trees, &next, &last).unwrap().is_nothing());

    git(dir, &["rm", "-q", "one.txt"]);
    git(dir, &["commit", "-q", "-m", "Without one"]);
    git(&bench.checkout, &["fetch", "-q"]);
    let taken_out = commit(dir, "main");
    let next = candidate(&bench, '3', ("main", &taken_out), &[("#2", &two)]);
    let left = left_out(&bench.trees, &next, &last).unwrap();
    assert_eq!(told(&left), (None, vec![("#1", HowLeft::Missing)]));
}

#[test]
fn what_cannot_be_told_of_one_change_hides_nothing_of_the_others() {
    let bench = bench();
    let main = commit(&bench.remote, "main");
    let nowhere = CommitSha::parse(&"e".repeat(40)).unwrap();
    let text = |one: &str| format!("{one}\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\n");
    let disputed = change(&bench, "disputed", "main", "lines.txt", &text("ONE"));
    let other = change(&bench, "other", "main", "lines.txt", &text("uno"));
    let before = change(&bench, "before", "main", "same.txt", "before\n");
    let after = change(&bench, "after", "main", "same.txt", "after\n");
    let gone = change(&bench, "gone", "main", "gone.txt", "gone\n");
    let mut last = candidate(
        &bench,
        '1',
        ("main", &main),
        &[
            ("#1", &disputed),
            ("#2", &before),
            ("#3", &gone),
            ("#4", &gone),
        ],
    );
    last.changes[3].revision = nowhere.clone();
    let next = candidate(
        &bench,
        '2',
        ("main", &main),
        &[("#5", &other), ("#2", &after)],
    );
    let left = left_out(&bench.trees, &next, &last).unwrap();
    let changes = vec![
        ("#1", HowLeft::Unclear),
        ("#2", HowLeft::OtherRevision),
        ("#3", HowLeft::Missing),
        ("#4", HowLeft::Unclear),
    ];
    assert_eq!(told(&left), (None, changes));

    let mut elsewhere = last;
    elsewhere.commit = nowhere.clone();
    elsewhere.base.commit = nowhere.clone();
    for change in &mut elsewhere.changes {
        change.revision = nowhere.clone();
    }
    let compared = left_out(&bench.trees, &next, &elsewhere);
    assert!(
        matches!(compared, Err(NotCompared::NothingHere)),
        "{compared:?}"
    );
}

#[test]
fn the_remote_that_the_version_before_came_from_is_asked_for_its_commits() {
    let bench = bench();
    let main = commit(&bench.remote, "main");
    let two = change(&bench, "two", "main", "two.txt", "two\n");
    let next = candidate(&bench, '2', ("main", &main), &[("#2", &two)]);
    fs::write(bench.remote.join("one.txt"), "one\n").unwrap();
    git(&bench.remote, &["add", "."]);
    git(&bench.remote, &["commit", "-q", "-m", "One"]);
    let there = commit(&bench.remote, "main");
    let mut last = next.clone();
    last.commit = there.clone();
    last.base.commit = there;
    last.changes.clear();
    git(&bench.checkout, &["remote", "rename", "origin", "hub"]);
    git(&bench.checkout, &["remote", "add", "mirror", "nowhere"]);

    let unasked = left_out(&bench.trees, &next, &last);
    let Err(NotCompared::NoRemoteToAsk(remotes)) = unasked else {
        panic!("{unasked:?}");
    };
    assert_eq!(remotes, ["hub", "mirror"]);
    last.base.name = ProposedName::parse("hub/main").unwrap();
    let left = left_out(&bench.trees, &next, &last).unwrap();
    assert_eq!(told(&left), (Some(HowLeft::Missing), vec![]));
}
