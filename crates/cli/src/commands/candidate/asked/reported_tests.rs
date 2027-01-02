use std::fs;

use serde_json::{Value, json};

use super::testing::{Bench, answer, change, commit_called, record};

/// The report of a candidate whose record says what `more` does.
fn report_of(more: &Value) -> Value {
    let bench = Bench::new();
    bench.keep(record('a', more));
    bench.report('a')
}

/// The failure of the command called `step`.
fn failure(step: &str) -> Value {
    json!({"kind": "step", "step": step, "has_started": true})
}

/// How a command ended that failed or did `not` start, and the file with what it printed.
fn step(name: &str, end: &Value, took_ms: u64) -> Value {
    json!({"step": name, "end": end, "took_ms": took_ms, "output": name})
}

fn failed() -> Value {
    json!({"kind": "failed", "how": "exit status 1"})
}

/// A trial of `changes` in which the commands `failing` failed.
fn trial(number: u32, changes: &[&str], failing: &[&str]) -> Value {
    let steps: Vec<Value> = failing
        .iter()
        .map(|name| step(name, &failed(), 0))
        .collect();
    json!({
        "number": number, "purpose": "narrowing", "changes": changes, "tree": "used",
        "outcome": {"kind": "ran", "commit": commit_called(9), "steps": steps},
    })
}

/// The verdict that the changes `found` break a check together.
fn broken(found: &[&str], needed: &[&str], unproven: &Value, stopped: &Value) -> Value {
    json!({
        "kind": "broken", "failure": failure("tests"), "also_failed": ["lint"],
        "found": {
            "changes": found, "needed": needed, "comes_back": true, "unproven": unproven,
            "stopped": stopped,
        },
    })
}

fn list(those: &Value) -> Value {
    json!({"first": those, "more": 0})
}

#[test]
fn a_report_says_what_the_record_does_and_names_each_change_by_its_place() {
    let with = |mut change: Value, more: [(&str, Value); 3]| {
        for (key, value) in more {
            change[key] = value;
        }
        change
    };
    let totals = with(
        change("totals", 1, &["#11"]),
        [
            ("title", json!("Totals of a cart")),
            ("item", json!("gh:acme/widgets#42")),
            ("adds", json!(2)),
        ],
    );
    let whole = json!({
        "number": 1, "purpose": "whole", "changes": ["totals", "taxes"], "tree": "clean",
        "outcome": {"kind": "joined", "commit": commit_called(9)},
    });
    let mut told = report_of(&json!({
        "candidate": {
            "changes": [totals, change("taxes", 2, &["totals"])],
            "in_base": [change("#11", 3, &[])],
            "left_out": [
                {"name": "rates", "commits": 3, "still_in": 1, "brought_by": ["taxes"]},
            ],
            "blockers_read": "some",
            "most_seconds": 5401,
        },
        "tried_at": "2026-03-02T09:10:00Z",
        "trials": [whole],
        "verdict": {"kind": "passed"},
    }));
    let place = "a".repeat(64);
    for apart in ["trials", "verdict"] {
        told.as_object_mut().unwrap().remove(apart).unwrap();
    }
    assert_eq!(
        told,
        json!({
            "candidate": place, "name": "release", "recipient": "production",
            "base": {"name": "origin/main", "commit": commit_called(0)},
            "commit": commit_called(9),
            "changes": [
                {
                    "name": "totals", "revision": commit_called(1), "title": "Totals of a cart",
                    "item": "gh:acme/widgets#42", "adds": 2,
                },
                {
                    "name": "taxes", "revision": commit_called(2), "title": "", "item": null,
                    "adds": 1,
                },
            ],
            // What the base holds is no change of the candidate, so it has no place.
            "needs": list(&json!([
                {"change": 1, "needs": 0, "known_from": "the list of changes says so"},
            ])),
            "blockers": "some",
            "in_base": list(&json!(["#11"])),
            "left_out": list(&json!([
                {"name": "rates", "commits": 3, "still_in": 1, "brought_by": list(&json!([1]))},
            ])),
            "prepared_by": list(&json!(["install"])),
            "checked_by": list(&json!(["lint", "tests"])),
            "most_trials": 25, "minutes": 91,
            "machine": {"name": "bob-mac", "system": "macos aarch64", "git": "git version 2.53.0"},
            "began_at": "2026-03-02T09:00:00Z", "tried_at": "2026-03-02T09:10:00Z",
            "earlier_trials": 0, "printed": [], "reproduce": [],
            "may_go_on": false, "has_items": false,
        })
    );
}

#[test]
fn an_item_is_told_only_as_a_reference_that_hides_nothing() {
    for (item, told) in [
        ("7", json!("7")),
        ("desk:7\u{200b}", Value::Null),
        ("no item", Value::Null),
    ] {
        let mut totals = change("totals", 1, &[]);
        totals["item"] = json!(item);
        let report = report_of(&json!({"candidate": {"changes": [totals]}}));
        assert_eq!(report["changes"][0]["item"], told, "{item}");
    }
}

#[test]
fn each_trial_is_told_by_the_way_it_ended() {
    let passed = json!({"kind": "passed"});
    let not_started = json!({"kind": "not_started"});
    let ran = |steps: &[Value]| json!({"kind": "ran", "commit": commit_called(9), "steps": steps});
    let quiet = |name, end| step(name, end, 0);
    let mut trials = Vec::new();
    let mut expected = Vec::new();
    for (purpose, tree, outcome, seconds, told) in [
        (
            "whole",
            "clean",
            ran(&[step("lint", &passed, 900), step("tests", &passed, 600)]),
            2,
            json!({"kind": "passed"}),
        ),
        (
            "whole_again",
            "used",
            ran(&[
                quiet("install", &passed),
                quiet("lint", &failed()),
                quiet("tests", &not_started),
            ]),
            0,
            json!({"kind": "failed", "step": "lint", "how": "exit status 1", "others": 1}),
        ),
        (
            "base",
            "clean",
            ran(&[quiet("lint", &not_started), quiet("tests", &failed())]),
            0,
            json!({"kind": "not_started", "step": "lint", "others": 1}),
        ),
        (
            "narrowing",
            "clean",
            json!({"kind": "joined", "commit": commit_called(9)}),
            0,
            json!({"kind": "joined"}),
        ),
        (
            "found_again",
            "clean",
            json!({"kind": "conflict", "change": "taxes", "files": ["cart.rs"]}),
            0,
            json!({"kind": "conflict", "change": 1, "files": list(&json!(["cart.rs"]))}),
        ),
        (
            "narrowing",
            "clean",
            json!({"kind": "no_answer", "why": "what it printed is in /srv/bob/trials-1/tests.log"}),
            0,
            json!({"kind": "no_answer", "why": "what it printed is in tests.log"}),
        ),
    ] {
        let number = trials.len() + 1;
        trials.push(json!({
            "number": number, "purpose": purpose, "changes": ["taxes"], "tree": tree,
            "outcome": outcome,
        }));
        expected.push(json!({
            "number": number, "purpose": purpose, "changes": [1], "in_used_tree": tree == "used",
            "seconds": seconds, "outcome": told,
        }));
    }
    let report = report_of(&json!({"trials": trials}));
    assert_eq!(report["trials"], json!(expected));
}

#[test]
fn the_last_hundred_trials_are_told_and_how_many_there_were_before() {
    let trials: Vec<Value> = (1..=101).map(|number| trial(number, &[], &[])).collect();
    let report = report_of(&json!({"trials": trials}));
    let told = report["trials"].as_array().unwrap();
    assert_eq!((told.len(), &told[0]["number"]), (100, &json!(2)));
    assert_eq!(report["earlier_trials"], 1);
}

#[test]
fn each_verdict_is_told_with_whether_more_trials_would_tell_more() {
    let conflict = json!({"kind": "conflict", "change": "taxes"});
    for (verdict, told, may_go_on) in [
        (Value::Null, Value::Null, true),
        (json!({"kind": "passed"}), json!({"kind": "passed"}), false),
        (
            json!({"kind": "no_answer", "why": "what it printed is in /srv/bob/trials-1/tests.log"}),
            json!({"kind": "no_answer", "why": "what it printed is in tests.log"}),
            true,
        ),
        (
            json!({"kind": "unsteady", "failure": failure("tests"), "changes": ["taxes"]}),
            json!({"kind": "unsteady", "failure": failure("tests"), "changes": [1]}),
            false,
        ),
        (
            json!({"kind": "base_fails", "failure": failure("tests")}),
            json!({"kind": "base_fails", "failure": failure("tests")}),
            false,
        ),
        (
            json!({
                "kind": "broken", "failure": conflict, "also_failed": [],
                "found": {
                    "changes": ["totals", "taxes"], "needed": [], "comes_back": true,
                    "unproven": [], "stopped": null,
                },
            }),
            json!({
                "kind": "broken", "failure": {"kind": "conflict", "change": 1},
                "also_failed": list(&json!([])), "changes": [0, 1], "needed": [],
                "comes_back": true, "unproven": list(&json!([])),
                "without": list(&json!([[0], [1]])), "stopped": null,
            }),
            false,
        ),
    ] {
        let report = report_of(&json!({"verdict": verdict}));
        let is = (&report["verdict"], &report["may_go_on"]);
        assert_eq!(is, (&told, &json!(may_go_on)));
    }
}

#[test]
fn what_can_be_left_out_takes_with_it_all_that_cannot_be_joined_without_it() {
    let mut duties = change("duties", 3, &[]);
    duties["item"] = json!("gh:acme/widgets#42");
    let changes = [
        change("totals", 1, &[]),
        change("taxes", 2, &["totals"]),
        duties,
        change("rates", 4, &["taxes"]),
    ];
    let unproven = json!([{"without": ["duties"], "trial": 4}, {"without": ["taxes", "rates"], "trial": null}]);
    for stopped in ["trials", "time", "no_answers"] {
        let found = ["totals", "taxes", "duties"];
        let report = report_of(&json!({
            "candidate": {"changes": changes},
            "verdict": broken(&found, &["totals"], &unproven, &json!(stopped)),
        }));
        assert_eq!(
            report["verdict"],
            json!({
                "kind": "broken", "failure": failure("tests"),
                "also_failed": list(&json!(["lint"])), "changes": [0, 1, 2], "needed": [0],
                "comes_back": true,
                "unproven": list(&json!([
                    {"without": [2], "trial": 4}, {"without": [1, 3], "trial": null},
                ])),
                // Another one needs the totals, and that one is there already.
                "without": list(&json!([[1, 3], [2]])), "stopped": stopped,
            })
        );
        assert_eq!(report["has_items"], true);
    }
}

#[test]
fn what_cannot_be_told_is_answered_with_a_reason_that_quotes_no_record() {
    let short = "a".repeat(12);
    let unreadable = format!(
        "What is kept of candidate {short} cannot be read. yw candidate report {short} says why."
    );
    let bench = Bench::new();
    let answered = || bench.answer(json!({"do": "report", "candidate": "a".repeat(64)}));
    assert_eq!(answered(), json!({"refused": "no_record"}));
    let journal = bench.keep(record('a', &json!({})));
    let newer =
        format!("Candidate {short} was checked by a newer yw. Update yw to read what came of it.");
    for (text, why) in [
        (r#"{"version": 2}"#, &newer),
        (
            r#"{"version": 1, "candidate": "deploy --token"}"#,
            &unreadable,
        ),
    ] {
        fs::write(journal.dir().join("candidate.json"), text).unwrap();
        assert_eq!(answered(), json!({"refused": {"unreadable": why}}));
    }

    let many: Vec<Value> = (0..501).map(|n| change(&format!("c{n}"), n, &[])).collect();
    let too_many = format!(
        "Candidate {short} has more than 500 changes, and a page is told of 500 at most. \
         yw candidate report {short} shows them all."
    );
    for (more, why) in [
        // No yw writes these.
        (json!({"trials": [trial(1, &["rates"], &[])]}), &unreadable),
        (
            json!({"verdict": broken(&["rates"], &[], &json!([]), &Value::Null)}),
            &unreadable,
        ),
        (json!({"candidate": {"changes": many}}), &too_many),
    ] {
        bench.keep(record('a', &more));
        assert_eq!(
            answered(),
            json!({"refused": {"unreadable": why}}),
            "{more}"
        );
    }
}

/// Has the command called `name` have printed `text` in a trial of candidate `a`.
fn printed(bench: &Bench, name: &str, text: &str) {
    let id = "a".repeat(64);
    let outputs = bench.journals().journal(&id.try_into().unwrap());
    let outputs = outputs.outputs("trials-1");
    fs::create_dir_all(&outputs).unwrap();
    fs::write(outputs.join(name), text).unwrap();
}

/// A record in which `tests` fails because of the taxes, after trials of all changes with other failures.
fn failing_together(others: &[&str]) -> Value {
    let failing = [&["tests"], others].concat();
    let mut trials = [
        trial(1, &["totals", "taxes"], &failing),
        trial(2, &["totals", "taxes"], &failing),
        trial(3, &["taxes"], &["tests"]),
        trial(4, &["taxes"], &["tests"]),
    ];
    for trial in &mut trials {
        let number = trial["number"].clone();
        for step in trial["outcome"]["steps"].as_array_mut().unwrap() {
            let name = step["step"].as_str().unwrap();
            step["output"] = json!(format!("{number}-{name}"));
        }
    }
    json!({
        "trials": trials, "verdict": broken(&["taxes"], &[], &json!([]), &Value::Null),
    })
}

#[test]
fn of_what_failing_commands_printed_five_ends_are_told_those_of_the_failure_first() {
    let bench = Bench::new();
    bench.keep(record(
        'a',
        &failing_together(&["lint", "types", "links", "docs", "size"]),
    ));
    for number in 1..=4 {
        // What the types printed in the second trial is gone.
        for name in ["tests", "lint", "links", "docs", "size"] {
            let name = format!("{number}-{name}");
            printed(&bench, &name, &format!("{name} differ\n"));
        }
    }
    let report = bench.report('a');
    let told = report["printed"].as_array().unwrap();
    let ends: Vec<_> = told
        .iter()
        .map(|one| one["tail"].as_str().unwrap())
        .collect();
    assert_eq!(
        ends,
        [
            "1-tests differ\n",
            "4-tests differ\n",
            "2-lint differ\n",
            "2-links differ\n",
            "2-docs differ\n",
        ]
    );
    let file = told[2]["file"].as_str().unwrap().to_owned();
    assert_eq!(
        told[2],
        json!({
            "trial": 2, "step": "lint", "how": "exit status 1", "tail": "2-lint differ\n",
            "is_cut": false, "file": file,
        })
    );
    let beside = "/state/candidates/";
    assert!(file.starts_with(&format!("~{beside}")), "{file}");
    assert!(file.ends_with("/trials-1/2-lint"), "{file}");

    let elsewhere = bench.listener(bench.checkout(), &[("HOME", "/home/bob")]);
    let want = json!({"do": "report", "candidate": "a".repeat(64)});
    let file = answer(want, &elsewhere)["report"]["printed"][2]["file"].take();
    let whole = format!("{}{beside}", bench.home().display());
    assert!(file.as_str().unwrap().starts_with(&whole), "{file}");
}

#[test]
fn an_end_is_told_as_cut_also_when_all_that_was_looked_at_fits() {
    let bench = Bench::new();
    bench.keep(record('a', &failing_together(&[])));
    // Of the sequences that colour it, which are not told, only whole ones fit into what is looked at.
    let coloured = "\u{1b}[0m".repeat(20_000);
    printed(
        &bench,
        "1-tests",
        &format!("the first line\n{coloured}\ntaxes mismatch\n"),
    );
    printed(&bench, "4-tests", "taxes mismatch\n");
    let report = bench.report('a');
    let told = report["printed"].as_array().unwrap().iter();
    let told: Vec<_> = told.map(|one| (&one["tail"], &one["is_cut"])).collect();
    assert_eq!(
        told,
        [
            (&json!("taxes mismatch\n"), &json!(true)),
            (&json!("taxes mismatch\n"), &json!(false)),
        ]
    );
}

#[test]
fn a_last_line_longer_than_all_that_is_looked_at_is_told_by_its_end() {
    let bench = Bench::new();
    bench.keep(record('a', &failing_together(&[])));
    for after in ["\n", "\n\n", "\n\u{1b}[0m"] {
        let line = format!("{}mismatch{after}", "x".repeat(40_000));
        printed(&bench, "1-tests", &line);
        let told = bench.report('a')["printed"][0].take();
        let tail = told["tail"].as_str().unwrap().trim_end();
        assert!(tail.ends_with("xmismatch"), "{after:?}: {told}");
        assert_eq!(told["is_cut"], true);
    }
}

#[test]
fn the_failure_is_shown_again_by_lines_of_git_alone_and_by_twenty_at_most() {
    let short = "a".repeat(12);
    let mut lines = vec![
        format!(
            "git worktree add --detach ../candidate-{short} {}",
            commit_called(0)
        ),
        format!("cd ../candidate-{short}"),
        format!("git merge --no-edit {}", commit_called(2)),
    ];
    let taxes = json!({"verdict": broken(&["taxes"], &[], &json!([]), &Value::Null)});
    assert_eq!(report_of(&taxes)["reproduce"], json!(lines));

    let unsteady = |count: u32| {
        let changes: Vec<Value> = (1..=count)
            .map(|n| change(&format!("c{n}"), n, &[]))
            .collect();
        let names: Vec<&Value> = changes.iter().map(|one| &one["name"]).collect();
        let verdict = json!({"kind": "unsteady", "failure": failure("tests"), "changes": names});
        report_of(&json!({"candidate": {"changes": changes}, "verdict": verdict}))["reproduce"]
            .take()
    };
    lines.truncate(2);
    lines.extend((1..=18).map(|n| format!("git merge --no-edit {}", commit_called(n))));
    assert_eq!(unsteady(18), json!(lines));
    assert_eq!(unsteady(19), json!([]));
}
