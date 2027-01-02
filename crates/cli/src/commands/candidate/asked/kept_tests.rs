use std::fs::{self, File};
use std::path::Path;
use std::process;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use yw_domain::item::SendingKey;

use super::super::journal::Journal;
use super::testing::{Bench, answer, here, record};
use super::work::AskedDir;
use crate::commands::kept::Alone;

/// Has the record of the candidate be written `minutes` after a certain moment.
fn written_at(journal: &Journal, minutes: u64) {
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_772_000_000 + minutes * 60);
    let record = File::options()
        .write(true)
        .open(journal.dir().join("candidate.json"));
    record.unwrap().set_modified(at).unwrap();
}

fn id(number: u32) -> String {
    format!("{number:064}")
}

/// The candidates that `here` tells of, in its order.
fn ids(here: &Value) -> Vec<String> {
    let kept = here["kept"].as_array().unwrap().iter();
    kept.map(|one| one["candidate"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_twenty_written_last_are_told_and_the_one_that_is_asked_for() {
    let bench = Bench::new();
    // The one that began last was written first.
    for number in 0..22 {
        let journal = bench.keep(record(
            'a',
            &json!({
                "candidate": {"id": id(number)},
                "began_at": format!("2026-03-02T09:{:02}:00Z", 59 - number),
            }),
        ));
        written_at(&journal, u64::from(number));
    }
    let newest: Vec<String> = (2..22).map(id).collect();
    let told = bench.look();
    assert_eq!(
        (ids(&told), &told["has_more"]),
        (newest.clone(), &json!(true))
    );

    let asked = |number| {
        let want = json!({"do": "look", "candidate": id(number)});
        here(bench.answer(want))
    };
    let with_the_first: Vec<String> = [id(0)].into_iter().chain(newest.clone()).collect();
    let told = asked(0);
    assert_eq!(
        (ids(&told), &told["has_more"]),
        (with_the_first.clone(), &json!(true))
    );
    assert_eq!(ids(&asked(5)), newest);
    assert_eq!(ids(&asked(99)), newest);

    let journals = bench.journals();
    journals
        .journal(&id(1).try_into().unwrap())
        .remove()
        .unwrap();
    let told = asked(0);
    assert_eq!(
        (ids(&told), &told["has_more"]),
        (with_the_first, &json!(false))
    );
}

#[test]
fn a_record_that_cannot_be_read_is_told_behind_the_others_with_a_reason_that_quotes_nothing() {
    let bench = Bench::new();
    written_at(&bench.keep(record('c', &json!({}))), 1);
    for (minutes, digit, text) in [
        (2, 'b', r#"{"version": 2}"#),
        (
            3,
            'a',
            r#"{"version": 1, "candidate": "deploy --token example"}"#,
        ),
    ] {
        let journal = bench.keep(record(digit, &json!({})));
        fs::write(journal.dir().join("candidate.json"), text).unwrap();
        written_at(&journal, minutes);
    }
    let kept = bench.look()["kept"].take();
    let unreadable = |digit: &str, why: &str| json!({"kind": "unreadable", "candidate": digit.repeat(64), "why": why});
    assert_eq!(
        kept,
        json!([
            {
                "kind": "read", "candidate": "c".repeat(64), "name": "release",
                "recipient": "production", "began_at": "2026-03-02T09:00:00Z", "standing": "open",
                "trials": 0, "most_trials": 25, "may_be_proposed": false,
            },
            unreadable("a", "it cannot be read, and yw candidate list says why"),
            unreadable("b", "it was written down by a newer yw"),
        ])
    );
}

/// Failures, the way a verdict tells them.
fn failure() -> Value {
    json!({"kind": "step", "step": "tests", "has_started": true})
}

/// Of the candidates of `here`, by their digits, what is said under `key`.
fn said(here: &Value, key: &str) -> Vec<(char, Value)> {
    let kept = here["kept"].as_array().unwrap().iter();
    let mut said: Vec<_> = kept
        .map(|one| {
            let digit = one["candidate"].as_str().unwrap().chars().next().unwrap();
            (digit, one[key].clone())
        })
        .collect();
    said.sort_by_key(|(digit, _)| *digit);
    said
}

#[test]
fn a_candidate_stands_as_its_verdict_says_and_only_one_that_passed_may_be_proposed() {
    let bench = Bench::new();
    let found = json!({
        "changes": ["totals"], "needed": [], "comes_back": true, "unproven": [], "stopped": null,
    });
    for (digit, name, verdict) in [
        ('a', "release", json!({"kind": "passed"})),
        (
            'b',
            "release",
            json!({"kind": "no_answer", "why": "the time was up"}),
        ),
        (
            'c',
            "release",
            json!({"kind": "unsteady", "failure": failure(), "changes": ["totals"]}),
        ),
        (
            'd',
            "release",
            json!({"kind": "base_fails", "failure": failure()}),
        ),
        (
            'e',
            "release",
            json!({
                "kind": "broken", "failure": failure(), "also_failed": [], "found": found,
            }),
        ),
        ('f', "test", json!({"kind": "passed"})),
    ] {
        bench.keep(record(
            digit,
            &json!({"candidate": {"name": name}, "verdict": verdict}),
        ));
    }
    let scenario = |name: &str| {
        format!(
            "[[candidates]]\nname = \"{name}\"\nbase = \"main\"\nrecipient = \"production\"\n\
             [[candidates.checks]]\nname = \"tests\"\ncommand = \"make test\"\n"
        )
    };
    let file = format!(
        "{}{}[candidates.publication]\nmanifest = \"/opt/deploy.toml\"\n",
        scenario("test"),
        scenario("release")
    );
    fs::write(bench.release_file(), file).unwrap();
    let told = bench.look();
    let stands = [
        "passed",
        "no_answer",
        "unsteady",
        "base_fails",
        "broken",
        "passed",
    ];
    let stands: Vec<_> = ('a'..='f').zip(stands.map(Value::from)).collect();
    assert_eq!(said(&told, "standing"), stands);
    let may_be: Vec<_> = ('a'..='f')
        .map(|digit| (digit, json!(digit == 'a')))
        .collect();
    assert_eq!(said(&told, "may_be_proposed"), may_be);
}

#[test]
fn a_command_of_the_terminal_checks_the_candidate_whose_record_names_it_and_none_when_it_does_something_else()
 {
    let bench = Bench::new();
    let passed = |digit, tree: Option<&str>, process: Option<u32>| {
        let verdict = json!({"kind": "passed"});
        let more = json!({"tree": tree, "checked_by": process, "verdict": verdict});
        bench.keep(record(digit, &more))
    };
    passed('a', None, None);
    passed('b', Some("/srv/bob/candidate-b"), Some(process::id()));
    // A check of this one was killed.
    let last = passed('c', Some("/srv/bob/candidate-c"), Some(1));
    let stands = |is_busy: bool, of_b: &str| {
        let told = bench.look();
        assert_eq!(told["is_busy_in_terminal"], is_busy);
        let all = [('a', "passed"), ('b', of_b), ('c', "passed")];
        let all = all.map(|(digit, stands)| (digit, json!(stands)));
        assert_eq!(said(&told, "standing"), all);
    };
    stands(false, "passed");
    let alone = Alone::in_dir(last.dir().parent().unwrap()).unwrap();
    assert!(alone.is_some());
    stands(true, "checking");
    passed('b', Some("/srv/bob/candidate-b"), Some(1));
    stands(true, "passed");
}

#[test]
fn a_check_from_the_start_is_told_without_the_trials_of_the_one_before() {
    let bench = Bench::new();
    let keep = |process: u32| {
        bench.keep(record(
            'a',
            &json!({
                "checked_by": process, "anew_since": "2026-03-02T10:00:00Z",
                "trials": [{
                    "number": 1, "purpose": "whole", "changes": ["totals", "taxes"], "tree": "clean",
                    "outcome": {"kind": "no_answer", "why": "the time was up"},
                }],
                "verdict": {"kind": "no_answer", "why": "the time was up"},
            }),
        ))
    };
    let told = || {
        let here = bench.look();
        let (row, report) = (&here["kept"][0], bench.report('a'));
        json!([
            row["standing"],
            row["trials"],
            row["began_at"],
            report["verdict"]["kind"],
            report["trials"].as_array().unwrap().len(),
            report["began_at"],
        ])
    };
    let journal = keep(process::id());
    let _alone = Alone::in_dir(journal.dir().parent().unwrap()).unwrap();
    let anew = "2026-03-02T10:00:00Z";
    assert_eq!(told(), json!(["checking", 0, anew, null, 0, anew]));
    // That one was killed: what is known is what was known before it.
    keep(1);
    let before = "2026-03-02T09:00:00Z";
    assert_eq!(
        told(),
        json!(["no_answer", 1, before, "no_answer", 1, before])
    );
}

#[test]
fn a_check_from_the_browser_is_told_by_what_it_begins_from_while_its_changes_are_put_together() {
    for (how, trials, verdict) in [("all_over", 0, None), ("go_on", 1, Some("no_answer"))] {
        let bench = Bench::new();
        let scenario = "[[candidates]]\nname = \"release\"\nbase = \"main\"\nrecipient = \"production\"\n\
                        [[candidates.checks]]\nname = \"tests\"\ncommand = \"make test\"\n";
        fs::write(bench.release_file(), scenario).unwrap();
        let more = json!({
            "trials": [{
                "number": 1, "purpose": "whole", "changes": ["totals", "taxes"], "tree": "clean",
                "outcome": {"kind": "no_answer", "why": "the time was up"},
            }],
            "verdict": {"kind": "no_answer", "why": "the time was up"},
        });
        let journal = bench.keep(record('a', &more));
        let want =
            json!({"do": "again", "key": "one-key", "candidate": "a".repeat(64), "how": how});
        assert_eq!(bench.answer(want), "began", "{how}");
        let _alone = Alone::in_dir(journal.dir().parent().unwrap()).unwrap();
        let (here, report) = (bench.look(), bench.report('a'));
        assert_eq!(here["kept"][0]["standing"], "checking", "{how}");
        assert_eq!(here["kept"][0]["trials"], trials, "{how}");
        assert_eq!(report["trials"].as_array().unwrap().len(), trials, "{how}");
        assert_eq!(report["verdict"]["kind"], json!(verdict), "{how}");
    }
}

#[test]
fn a_check_from_the_browser_is_of_the_candidate_that_it_names_whichever_was_written_last() {
    let bench = Bench::new();
    let scenario = "[[candidates]]\nname = \"release\"\nbase = \"main\"\nrecipient = \"production\"\n\
                    [[candidates.checks]]\nname = \"tests\"\ncommand = \"make test\"\n";
    fs::write(bench.release_file(), scenario).unwrap();
    written_at(&bench.keep(record('a', &json!({}))), 1);
    let last = bench.keep(record('b', &json!({"tree": "/srv/bob/candidate-b"})));
    written_at(&last, 2);
    let candidate = "a".repeat(64);
    let again = json!({"do": "again", "key": "one-key", "candidate": candidate, "how": "go_on"});
    assert_eq!(bench.answer(again), "began");
    let _alone = Alone::in_dir(last.dir().parent().unwrap()).unwrap();
    let told = bench.look();
    assert_eq!(told["processes"][0]["candidate"], candidate, "{told}");
    let stands = [('a', json!("checking")), ('b', json!("open"))];
    assert_eq!(said(&told, "standing"), stands);
    assert_eq!(told["is_busy_in_terminal"], false);
}

#[test]
fn only_a_check_from_the_browser_is_taken_for_the_one_that_has_the_records() {
    for (what, standing, is_busy) in [("tell", "checking", true), ("remove", "open", false)] {
        let bench = Bench::new();
        let journal = bench.keep(record('a', &json!({"checked_by": process::id()})));
        let want = json!({"do": what, "key": "one-key", "candidate": "a".repeat(64)});
        assert_eq!(bench.answer(want), "began");
        let _alone = Alone::in_dir(journal.dir().parent().unwrap()).unwrap();
        let told = bench.look();
        assert_eq!(told["processes"][0]["state"]["kind"], "runs", "{what}");
        assert_eq!(said(&told, "standing"), [('a', json!(standing))], "{what}");
        assert_eq!(told["is_busy_in_terminal"], is_busy, "{what}");
    }
}

#[test]
fn a_publication_from_the_browser_that_compares_is_not_taken_for_a_command_of_the_terminal() {
    let bench = Bench::new();
    let scenario = "[[candidates]]\nname = \"release\"\nbase = \"main\"\nrecipient = \"production\"\n\
                    [[candidates.checks]]\nname = \"tests\"\ncommand = \"make test\"\n";
    fs::write(bench.release_file(), scenario).unwrap();
    let journal = bench.keep(record('a', &json!({"checked_by": process::id()})));
    let candidate = "a".repeat(64);
    let want = json!({"do": "publish", "key": "one-key", "candidate": candidate, "proposal": 7});
    assert_eq!(bench.answer(want), "began");
    let _records = Alone::in_dir(journal.dir().parent().unwrap()).unwrap();
    let stands = |is_busy: bool, standing: &str| {
        let told = bench.look();
        assert_eq!(told["is_busy_in_terminal"], is_busy);
        assert_eq!(said(&told, "standing"), [('a', json!(standing))]);
    };
    // Whoever has the records is another process, for all that is known.
    stands(true, "checking");
    let key = SendingKey::parse("one-key").unwrap();
    let _same = Alone::in_dir(AskedDir::of(&bench.journals(), &key).path()).unwrap();
    stands(false, "open");
}

#[test]
fn a_worktree_shares_the_place_of_the_records_with_its_repository_and_a_clone_does_not() {
    let bench = Bench::new();
    bench.keep(record('a', &json!({})));
    let git_dir = bench.checkout().join(".git/worktrees/one");
    let tree = bench.home().join("one");
    let clone = bench.home().join("clone");
    let write = |path: &Path, text: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(&git_dir.join("commondir"), "../..\n");
    write(
        &tree.join(".git"),
        &format!("gitdir: {}\n", git_dir.display()),
    );
    fs::create_dir_all(clone.join(".git")).unwrap();
    let from = |top| here(answer(json!({"do": "look"}), &bench.listener(top, &[])));
    let told = bench.look();
    let (of_the_tree, of_the_clone) = (from(tree), from(clone));
    assert_eq!(of_the_tree["place"], told["place"]);
    assert_eq!(ids(&of_the_tree), ["a".repeat(64)]);
    assert_ne!(of_the_clone["place"], told["place"]);
    assert!(ids(&of_the_clone).is_empty());
}

#[test]
fn where_there_is_no_checkout_it_is_said_that_nothing_can_be_read() {
    let bench = Bench::new();
    let outside = bench.listener(bench.home().to_owned(), &[]);
    for want in [
        json!({"do": "look"}),
        json!({"do": "report", "candidate": "a".repeat(64)}),
    ] {
        let told = answer(want, &outside);
        let words = json!({"refused": {"unreadable": "No git checkout was found."}});
        assert_eq!(told, words);
    }
}

#[test]
fn no_check_is_at_work_under_a_key_that_nobody_used() {
    let stop = json!({"do": "stop", "key": "one-key"});
    assert_eq!(Bench::new().answer(stop), "over");
}
