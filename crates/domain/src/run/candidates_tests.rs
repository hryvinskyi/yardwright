//! What is asked about the candidates of a checkout, what it answers, and which answer is one to which ask.

use serde_json::{Value, json};

use super::candidates::{
    CandidateAnswer, CandidateReport, CandidateWant, CandidatesHere, OutputTail, RecordsPlace,
    ShortLine, WhyCode,
};

fn candidate() -> String {
    "c".repeat(64)
}

fn commit() -> String {
    "a".repeat(40)
}

/// What a checkout has that kept one candidate and lost another, and began two things.
fn here() -> Value {
    json!({
        "place": "0123456789abcdef01234567",
        "scenarios": {"told": {"first": [{
            "name": "release", "base": {"ref": "origin/main"}, "recipient": "production",
            "lists_changes": true, "checks": {"first": ["test"], "more": 0},
            "trials": 25, "minutes": 120, "publication": "browser",
            "lacks": {
                "changes": {"first": [], "more": 0}, "checks": {"first": ["DATABASE_URL"], "more": 0},
                "publication": {"first": [], "more": 0},
            },
        }], "more": 0}},
        "kept": [
            {
                "kind": "read", "candidate": candidate(), "name": "release",
                "recipient": "production", "began_at": "2026-03-02T09:00:00Z",
                "standing": "checking", "trials": 3, "most_trials": 25, "may_be_proposed": false,
            },
            {"kind": "unreadable", "candidate": "d".repeat(64), "why": "it was written down by a newer yw"},
        ],
        "has_more": false,
        "processes": [
            {
                "key": "k-2", "kind": "check", "candidate": null, "proposal": null,
                "began_at": "2026-03-02T09:00:00Z", "state": {"kind": "runs"},
            },
            {
                "key": "k-1", "kind": "publish", "candidate": candidate(), "proposal": 7,
                "began_at": "2026-03-02T08:00:00Z",
                "state": {"kind": "refused", "code": "not_approved", "words": "Nobody approved it."},
            },
        ],
        "is_busy_in_terminal": false,
    })
}

/// The report on three changes, of which the first and the last break a check together.
fn report() -> Value {
    let change = |name: &str, item: Value| {
        json!({
            "name": name, "revision": commit(), "title": "Round half up", "item": item, "adds": 2,
        })
    };
    let step = json!({"kind": "step", "step": "test", "has_started": true});
    json!({
        "candidate": candidate(), "name": "release", "recipient": "production",
        "base": {"name": "origin/main", "commit": commit()}, "commit": commit(),
        "changes": [
            change("feature-a", json!("gh:acme/widgets#42")), change("feature-b", json!("43")),
            change("feature-c", Value::Null),
        ],
        "needs": {
            "first": [{"change": 1, "needs": 0, "known_from": "it holds its commits"}], "more": 0,
        },
        "blockers": "all",
        "in_base": {"first": ["feature-d"], "more": 0},
        "left_out": {"first": [{
            "name": "feature-e", "commits": 3, "still_in": 1,
            "brought_by": {"first": [2], "more": 0},
        }], "more": 0},
        "prepared_by": {"first": ["install"], "more": 0},
        "checked_by": {"first": ["lint", "test"], "more": 0},
        "most_trials": 25, "minutes": 120,
        "machine": {"name": "bob-mac", "system": "macos aarch64", "git": "git version 2.53.0"},
        "began_at": "2026-03-02T09:00:00Z", "tried_at": "2026-03-02T09:10:00Z",
        "trials": [
            {
                "number": 1, "purpose": "whole", "changes": [0, 1, 2], "in_used_tree": false,
                "seconds": 90,
                "outcome": {"kind": "failed", "step": "test", "how": "exit status 1", "others": 0},
            },
            {
                "number": 2, "purpose": "narrowing", "changes": [0, 2], "in_used_tree": true,
                "seconds": 0,
                "outcome": {
                    "kind": "conflict", "change": 2, "files": {"first": ["src/rates.rs"], "more": 0},
                },
            },
        ],
        "earlier_trials": 0,
        "verdict": {
            "kind": "broken", "failure": step, "also_failed": {"first": ["lint"], "more": 0},
            "changes": [0, 2], "needed": [0], "comes_back": true,
            "unproven": {"first": [{"without": [0, 1], "trial": 2}], "more": 0},
            "without": {"first": [[0, 1], [2]], "more": 0}, "stopped": "time",
        },
        "printed": [{
            "trial": 1, "step": "test", "how": "exit status 1", "tail": "one\n\ttwo\n",
            "is_cut": true, "file": "/home/bob/trials-1/1-test.log",
        }],
        "reproduce": [format!("git merge --no-edit {}", commit())],
        "may_go_on": true, "has_items": true,
    })
}

fn want(told: Value) -> CandidateWant {
    serde_json::from_value(told).unwrap()
}

/// One of each kind that is asked, by its name.
fn wants() -> [(&'static str, CandidateWant); 9] {
    let of = |does: &str| json!({"do": does, "key": "k-1", "candidate": candidate()});
    let publish = json!({
        "do": "publish", "key": "k-1", "candidate": candidate(), "proposal": 7,
    });
    [
        ("look", want(json!({"do": "look"}))),
        (
            "report",
            want(json!({"do": "report", "candidate": candidate()})),
        ),
        (
            "check",
            want(json!({"do": "check", "key": "k-1", "scenario": "release", "changes": "listed"})),
        ),
        (
            "again",
            want(json!({"do": "again", "key": "k-1", "candidate": candidate(), "how": "go_on"})),
        ),
        ("stop", want(json!({"do": "stop", "key": "k-1"}))),
        ("propose", want(of("propose"))),
        ("publish", want(publish)),
        ("tell", want(of("tell"))),
        ("remove", want(of("remove"))),
    ]
}

#[test]
fn each_answer_is_one_to_the_kinds_of_asks_that_it_fits_and_reads_the_same_on_both_sides() {
    let begun = ["check", "again", "propose", "publish", "tell", "remove"];
    let refused = |why: Value| json!({ "refused": why });
    for (told, fits) in [
        (json!({"here": here()}), &["look"][..]),
        (json!({"report": report()}), &["report"]),
        (json!("began"), &begun),
        (json!("stops"), &["stop"]),
        (json!("over"), &["stop"]),
        (
            refused(json!("no_record")),
            &["report", "again", "propose", "publish", "tell", "remove"],
        ),
        (
            refused(json!("no_scenario")),
            &["check", "again", "publish"],
        ),
        (refused(json!("not_among_them")), &["again"]),
        (refused(json!("runs")), &begun),
        (refused(json!("too_late")), &begun),
        (refused(json!("not_from_browser")), &["publish"]),
        (refused(json!({"not_started": "No such program."})), &begun),
        (
            refused(json!({"unreadable": "It is not valid."})),
            &[
                "look", "report", "check", "again", "propose", "publish", "tell", "remove",
            ],
        ),
    ] {
        let answer: CandidateAnswer = serde_json::from_value(told.clone()).unwrap();
        assert_eq!(serde_json::to_value(&answer).unwrap(), told);
        let wants = wants();
        let answered = wants
            .iter()
            .filter(|(_, want)| want.is_answered_by(&answer));
        let answered: Vec<&str> = answered.map(|(name, _)| *name).collect();
        assert_eq!(answered, fits, "{answer:?}");
    }
}

#[test]
fn what_is_asked_reads_the_same_on_both_sides() {
    for told in [
        json!({"do": "look"}),
        json!({"do": "look", "candidate": candidate()}),
        json!({
            "do": "check", "key": "k-1", "scenario": "release",
            "changes": {"branches": ["feature-a", "alice/42-round"]},
        }),
        json!({
            "do": "again", "key": "k-1", "candidate": candidate(), "how": {"without": [0, 3]},
        }),
    ] {
        assert_eq!(serde_json::to_value(want(told.clone())).unwrap(), told);
    }
}

#[test]
fn between_1_and_500_changes_are_picked_each_once() {
    let branches = |count: usize| {
        let names: Vec<String> = (0..count).map(|n| format!("feature-{n}")).collect();
        json!({"do": "check", "key": "k-1", "scenario": "release", "changes": {"branches": names}})
    };
    let mut twice = branches(2);
    twice["changes"]["branches"][1] = json!("feature-0");
    let places = |places: Value| {
        let how = json!({ "without": places });
        json!({"do": "again", "key": "k-1", "candidate": candidate(), "how": how})
    };
    for (told, is_read) in [
        (branches(500), true),
        (branches(501), false),
        (branches(0), false),
        (twice, false),
        (places(json!([3, 3])), false),
    ] {
        let read = serde_json::from_value::<CandidateWant>(told.clone());
        assert_eq!(read.is_ok(), is_read, "{told}");
    }
}

/// Whether a `T` is still read of `told` once the value at `path` is another.
fn reads_with<T: serde::de::DeserializeOwned>(told: &Value, path: &str, other: Value) -> bool {
    let mut told = told.clone();
    *told.pointer_mut(path).unwrap() = other;
    serde_json::from_value::<T>(told).is_ok()
}

#[test]
fn a_report_that_names_a_change_it_does_not_have_is_refused() {
    let conflict = |change: u16| json!({"kind": "conflict", "change": change});
    let verdict = |failure: Value, changes: Value| json!({"kind": "unsteady", "failure": failure, "changes": changes});
    let step = json!({"kind": "step", "step": "test", "has_started": true});
    for path in [
        "/needs/first/0/change",
        "/needs/first/0/needs",
        "/left_out/first/0/brought_by/first/0",
        "/trials/0/changes/0",
        "/trials/1/outcome/change",
        "/verdict/changes/0",
        "/verdict/needed/0",
        "/verdict/unproven/first/0/without/1",
        "/verdict/without/first/1/0",
    ] {
        let reads = |place: u16| reads_with::<CandidateReport>(&report(), path, json!(place));
        assert!(reads(2) && !reads(3), "{path}");
    }
    for (last, beyond) in [
        (
            verdict(conflict(2), json!([])),
            verdict(conflict(3), json!([])),
        ),
        (
            verdict(step.clone(), json!([2])),
            verdict(step.clone(), json!([3])),
        ),
        (
            json!({"kind": "base_fails", "failure": conflict(2)}),
            json!({"kind": "base_fails", "failure": conflict(3)}),
        ),
    ] {
        let reads = |verdict| reads_with::<CandidateReport>(&report(), "/verdict", verdict);
        assert!(reads(last) && !reads(beyond.clone()), "{beyond}");
    }
}

#[test]
fn a_list_that_is_longer_than_it_may_be_is_refused() {
    let longer = |told: &Value, path: &str, count: usize| {
        let one = told.pointer(path).unwrap()[0].clone();
        json!(vec![one; count])
    };
    for (path, most) in [
        ("/changes", 500),
        ("/trials", 100),
        ("/trials/0/changes", 500),
        ("/printed", 5),
        ("/reproduce", 20),
        ("/in_base/first", 50),
        ("/verdict/changes", 500),
        ("/verdict/needed", 500),
    ] {
        let told = report();
        let reads = |count| reads_with::<CandidateReport>(&told, path, longer(&told, path, count));
        assert!(reads(most) && !reads(most + 1), "{path}");
    }
    for (path, most) in [("/kept", 21), ("/processes", 50)] {
        let told = here();
        let reads = |count| reads_with::<CandidatesHere>(&told, path, longer(&told, path, count));
        assert!(reads(most) && !reads(most + 1), "{path}");
    }
}

#[test]
fn a_work_item_that_holds_a_hidden_character_is_refused() {
    let reads =
        |item: &str| reads_with::<CandidateReport>(&report(), "/changes/0/item", json!(item));
    assert!(reads("jira:ACME-1") && !reads("jira:ACME-1\u{202e}"));
}

#[test]
fn a_place_of_records_is_24_digits_and_a_code_has_64_signs_at_most() {
    for (text, is_place) in [
        ("0123456789abcdef01234567", true),
        ("0123456789abcdef0123456", false),
        ("0123456789ABCDEF01234567", false),
    ] {
        assert_eq!(RecordsPlace::parse(text).is_ok(), is_place, "{text}");
    }
    for (text, is_code) in [
        ("not_approved", true),
        (&"a".repeat(65), false),
        ("not approved", false),
    ] {
        assert_eq!(WhyCode::parse(text).is_ok(), is_code, "{text}");
    }
}

#[test]
fn a_short_line_is_cut_between_two_characters() {
    let told = ShortLine::of(&format!("a\n{}", "é".repeat(200)));
    assert_eq!(told.as_str(), format!("a {}", "é".repeat(127)));
    assert!(ShortLine::parse(&"a".repeat(257)).is_err());
}

#[test]
fn the_end_of_what_was_printed_starts_with_a_line_and_holds_nothing_a_terminal_acts_on() {
    let most = OutputTail::MAX_BYTES;
    let line = |bytes: usize| format!("{}\n", "a".repeat(bytes - 1));
    let accents = "é".repeat(most);
    for (what, printed, end, is_cut) in [
        ("as much as fits", line(most), line(most), false),
        (
            "a line that is cut",
            format!("{}{}", line(100), line(most - 50)),
            line(most - 50),
            true,
        ),
        (
            "a cut between two lines",
            format!("{}{}{}", line(100), line(50), line(most - 50)),
            format!("{}{}", line(50), line(most - 50)),
            true,
        ),
        (
            "one line that is too long",
            format!("{}\n", "b".repeat(most)),
            format!("{}\n", "b".repeat(most - 1)),
            true,
        ),
        (
            "a letter where it is cut",
            format!("{accents}c"),
            format!("{}c", "é".repeat(most / 2 - 1)),
            true,
        ),
        (
            "colours and the ends of lines of another system",
            "\u{1b}[1;31mfailed\u{1b}[0m\r\n\tat 3\u{7}\n".to_owned(),
            "failed\n\tat 3\n".to_owned(),
            false,
        ),
        (
            "a last line that is too long, with nothing but an empty one after it",
            format!("{}\n\n", "a".repeat(most)),
            format!("{}\n\n", "a".repeat(most - 2)),
            true,
        ),
        (
            "a link, the name of a window and the letters of another set",
            "\u{1b}]8;;https://example.com/1\u{1b}\\log\u{1b}]8;;\u{7} \u{1b}]0;make test\u{7}is \u{1b}(Bhere\u{1b}7\n\
             \u{1b}]0;make\nlint\n"
                .to_owned(),
            "log is here\n\nlint\n".to_owned(),
            false,
        ),
    ] {
        let (tail, cut) = OutputTail::of(&printed);
        assert!(tail.as_str() == end && cut == is_cut, "{what}");
        assert_eq!(OutputTail::parse(tail.as_str()), Ok(tail), "{what}");
    }
    assert!(OutputTail::parse(&"a".repeat(most + 1)).is_err());
    assert!(OutputTail::parse("\u{1b}[2J").is_err());
}
