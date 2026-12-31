use std::fs::{self, File};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use time::OffsetDateTime;

use yw_domain::item::SendingKey;
use yw_domain::run::candidates::{ProcessState, Said, WhyCode};

use super::processes::state;
use super::testing::{Bench, answer_by, record};
use super::work::{AskedDir, End, Kept, Word, Work};
use crate::commands::kept::Alone;

/// A scenario `release` that is joined to `base`.
fn scenario(base: &str) -> String {
    format!(
        "[[candidates]]\nname = \"release\"\n{base}\nrecipient = \"production\"\n\
         [candidates.changes]\ncommand = \"./approved\"\n\
         [[candidates.checks]]\nname = \"tests\"\ncommand = \"make test\"\n"
    )
}

/// A checkout with that scenario.
fn bench(base: &str) -> Bench {
    let bench = Bench::new();
    fs::write(bench.release_file(), scenario(base)).unwrap();
    bench
}

/// An ask for a check under `key`.
fn check(key: &str, changes: &Value) -> Value {
    json!({"do": "check", "key": key, "scenario": "release", "changes": changes})
}

fn listed(key: &str) -> Value {
    check(key, &json!("listed"))
}

/// An ask for one more check of the candidate called by `digit`.
fn again(digit: char, how: &Value) -> Value {
    let candidate = digit.to_string().repeat(64);
    json!({"do": "again", "key": "one-key", "candidate": candidate, "how": how})
}

fn dir_of(bench: &Bench, key: &str) -> AskedDir {
    AskedDir::of(&bench.journals(), &SendingKey::parse(key).unwrap())
}

/// What `answered` says of `want` when the server was asked for it `ago`.
fn asked(bench: &Bench, want: Value, ago: u64) -> Value {
    let asked_at = SystemTime::now() - Duration::from_secs(ago);
    answer_by(
        "true",
        want,
        asked_at,
        &bench.listener(bench.checkout(), &[]),
    )
}

/// What yw is given to do for `want`, but for the directory of it.
fn given(bench: &Bench, want: Value) -> String {
    let ctx = bench.listener(bench.checkout(), &[]);
    let told = answer_by("echo", want, SystemTime::now(), &ctx);
    assert_eq!(told, "began");
    let dir = dir_of(bench, "one-key");
    let given = fs::read_to_string(dir.path().join("output")).unwrap();
    let place = format!(" --asked={}\n", dir.path().display());
    given.strip_suffix(&place).expect(&given).to_owned()
}

#[test]
fn a_process_stands_as_its_lock_and_its_word_say() {
    let said = Said {
        code: WhyCode::parse("stopped").unwrap(),
        words: "Stopped.".to_owned().try_into().unwrap(),
    };
    let unsure = |said| ProcessState::Unsure { said };
    for (is_at_work, end, seconds, stands) in [
        (true, None, 3600, ProcessState::Runs),
        (true, Some(End::Done), 3600, ProcessState::Runs),
        (false, Some(End::Done), 1, ProcessState::Done),
        (
            false,
            Some(End::Refused(said.clone())),
            1,
            ProcessState::Refused(said.clone()),
        ),
        (
            false,
            Some(End::Unsure(said.clone())),
            1,
            unsure(Some(said)),
        ),
        (false, None, 9, ProcessState::Runs),
        (false, None, 10, unsure(None)),
    ] {
        let told = state(is_at_work, end.clone(), time::Duration::seconds(seconds));
        assert_eq!(told, stands, "{is_at_work} {end:?} {seconds}");
    }
}

#[test]
fn what_is_asked_for_is_the_command_that_a_person_would_give() {
    let left_out = json!([{"name": "rates", "commits": 1, "still_in": 0, "brought_by": []}]);
    for (want, named, command) in [
        (listed("one-key"), json!([]), "release"),
        (
            check("one-key", &json!({"branches": ["alice/totals", "taxes"]})),
            json!([]),
            "release --change=origin/alice/totals --change=origin/taxes",
        ),
        (
            again('a', &json!("go_on")),
            json!([]),
            "release --without=rates --continue",
        ),
        (
            again('a', &json!("all_over")),
            json!(["totals", "taxes", "rates"]),
            "release --change=totals --change=taxes --change=rates --without=rates",
        ),
        (
            again('a', &json!({"without": [1]})),
            json!([]),
            "release --without=rates --without=taxes",
        ),
    ] {
        let bench = bench("base = \"main\"");
        bench.with_remotes(&["origin"]);
        let more = json!({"candidate": {"left_out": left_out}, "named": named});
        bench.keep(record('a', &more));
        let expected = format!("candidate check {command}");
        assert_eq!(given(&bench, want.clone()), expected, "{want}");
    }
}

#[test]
fn a_branch_is_that_of_the_remote_whose_branches_a_page_lists() {
    let branch = || check("one-key", &json!({"branches": ["totals"]}));
    let of_upstream = "candidate check release --change=upstream/totals";
    let of_origin = "candidate check release --change=origin/totals";
    let run_settings = "[run]\nbase = \"upstream/main\"\nimplementer = \"example\"\n\
                        [[run.checks]]\nname = \"tests\"\ncommand = \"make test\"\n";
    for (settings, base, remotes, command) in [
        (
            run_settings,
            "base = \"origin/main\"",
            &["origin", "upstream"][..],
            of_upstream,
        ),
        (
            "",
            "base = \"upstream/main\"",
            &["origin", "upstream"],
            of_upstream,
        ),
        ("", "base_tag = \"v*\"", &["origin", "upstream"], of_origin),
        ("", "base_tag = \"v*\"", &["upstream"], of_upstream),
    ] {
        let bench = bench(base);
        bench.with_remotes(remotes);
        if !settings.is_empty() {
            fs::write(bench.checkout().join(".git/yw/run.toml"), settings).unwrap();
        }
        assert_eq!(given(&bench, branch()), command, "{base} {remotes:?}");
    }

    let bench = bench("base_tag = \"v*\"");
    bench.with_remotes(&["mirror", "upstream"]);
    let told = asked(&bench, branch(), 0);
    assert!(told["refused"]["not_started"].is_string(), "{told}");

    bench.with_remotes(&["origin"]);
    let settings = bench.checkout().join(".git/yw/run.toml");
    fs::write(settings, "run = \"deploy --token\"").unwrap();
    let unusable = "The run settings of this checkout cannot be used. \
                    The terminal of yw run listen on that machine says why.";
    let refused = json!({"refused": {"not_started": unusable}});
    assert_eq!(asked(&bench, branch(), 0), refused);
}

#[test]
fn the_first_thing_in_the_way_is_told_and_nothing_is_written_down() {
    let bench = Bench::new();
    let journals = bench.journals();
    let _checks = Alone::in_dir(journals.asked().parent().unwrap()).unwrap();
    let refused = |want: &Value, ago: u64, why: Value| {
        assert_eq!(
            asked(&bench, want.clone(), ago),
            json!({"refused": why}),
            "{want}"
        );
    };
    let check = listed("one-key");
    refused(&check, 61, json!("too_late"));
    refused(&check, 0, json!("no_scenario"));
    fs::write(bench.release_file(), "run = \"deploy --token\"").unwrap();
    let unusable = bench.look()["scenarios"]["unusable"].take();
    refused(&check, 0, json!({"unreadable": unusable}));
    fs::write(
        bench.release_file(),
        scenario("base = \"main\"").replace("\"release\"", "\"test\""),
    )
    .unwrap();
    refused(&check, 0, json!("no_scenario"));

    refused(&again('a', &json!("go_on")), 0, json!("no_record"));
    bench.keep(record('a', &json!({})));
    refused(&again('a', &json!("go_on")), 0, json!("no_scenario"));
    fs::write(bench.release_file(), scenario("base = \"main\"")).unwrap();
    refused(
        &again('a', &json!({"without": [2]})),
        0,
        json!("not_among_them"),
    );
    let broken = bench.keep(record('b', &json!({})));
    fs::write(
        broken.dir().join("candidate.json"),
        r#"{"version": 1, "candidate": "deploy --token"}"#,
    )
    .unwrap();
    let lost = "What is kept of candidate bbbbbbbbbbbb cannot be read. yw candidate report bbbbbbbbbbbb says why.";
    refused(&again('b', &json!("go_on")), 0, json!({"unreadable": lost}));

    refused(&check, 0, json!("runs"));
    assert!(!journals.asked().exists());
}

#[test]
fn a_key_begins_one_process_and_the_next_check_waits_for_its_end() {
    let bench = bench("base = \"main\"");
    assert_eq!(asked(&bench, listed("one-key"), 0), "began");
    let dir = dir_of(&bench, "one-key");
    fs::remove_file(dir.path().join("output")).unwrap();
    fs::remove_file(bench.release_file()).unwrap();
    // Whatever became of the file, and however late it is.
    assert_eq!(asked(&bench, listed("one-key"), 3600), "began");
    assert!(!dir.path().join("output").exists());

    fs::write(bench.release_file(), scenario("base = \"main\"")).unwrap();
    let other = || asked(&bench, listed("other-key"), 0);
    let stop = || bench.answer(json!({"do": "stop", "key": "one-key"}));
    assert_eq!(other(), json!({"refused": "runs"}));
    // It has yet to say which process it is.
    assert_eq!(stop(), Value::Null);

    let word = Word {
        end: Some(End::Done),
        ..Word::default()
    };
    dir.say(&word).unwrap();
    assert_eq!(stop(), "over");
    assert_eq!(other(), "began");
    let told = bench.look()["processes"].take();
    let told: Vec<_> = told.as_array().unwrap().iter().collect();
    let told: Vec<_> = told
        .iter()
        .map(|one| (&one["key"], &one["kind"], &one["state"]["kind"]))
        .collect();
    assert_eq!(
        told,
        [
            (&json!("other-key"), &json!("check"), &json!("runs")),
            (&json!("one-key"), &json!("check"), &json!("done")),
        ]
    );
}

#[test]
fn a_process_that_could_not_be_started_is_told_as_refused_and_is_in_nobodys_way() {
    let bench = bench("base = \"main\"");
    let ctx = bench.listener(bench.checkout(), &[]);
    let gone = bench.home().join("gone/yw");
    let gone = gone.to_str().unwrap();
    let told = answer_by(gone, listed("one-key"), SystemTime::now(), &ctx);
    let why = &told["refused"]["not_started"];
    assert!(why.is_string(), "{told}");
    let look = bench.look();
    let state = &look["processes"][0]["state"];
    assert_eq!(
        *state,
        json!({"kind": "refused", "code": "not_started", "words": why})
    );
    assert_eq!(asked(&bench, listed("other-key"), 0), "began");
}

#[test]
fn the_last_fifty_are_told_until_a_week_is_over() {
    let bench = bench("base = \"main\"");
    let now = OffsetDateTime::now_utc();
    for hours in 1..=51 {
        let key = SendingKey::parse(&format!("key-{hours}")).unwrap();
        let work = Work::Check {
            scenario: "release".to_owned(),
            changes: Vec::new(),
        };
        let mut kept = Kept::now(key.clone(), work);
        kept.began_at = now - time::Duration::hours(hours);
        let dir = AskedDir::of(&bench.journals(), &key);
        dir.write(&kept).unwrap();
        dir.start().unwrap();
    }
    let told = bench.look()["processes"].take();
    let told = told.as_array().unwrap();
    let keys: Vec<_> = told.iter().map(|one| one["key"].clone()).collect();
    let last: Vec<_> = (1..=50)
        .map(|hours| json!(format!("key-{hours}")))
        .collect();
    assert_eq!(keys, last);

    let of = |hours: u64| dir_of(&bench, &format!("key-{hours}")).path().to_owned();
    let days_ago = |days: u64| SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60);
    for (hours, days) in [(50, 6), (51, 8)] {
        let dir = File::open(of(hours)).unwrap();
        dir.set_modified(days_ago(days)).unwrap();
    }
    assert_eq!(asked(&bench, listed("one-key"), 0), "began");
    assert_eq!((of(50).exists(), of(51).exists()), (true, false));
}
