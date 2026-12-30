use serde_json::{Value, json as value};

use yw_secret::model::RunId;
use yw_secret::wire::{ErrorCode, OutputBytes, ReturnedOutput, ReturnedStream, RunOutput};

use super::*;
use crate::output::escaped_json;

const KEY: &str = "0202020202020202020202020202020202020202020202020202020202020202";
const RUN: &str = "0101010101010101";

/// Ends a colour, clears the screen, turns the direction round, starts a command of a terminal.
const HOSTILE: &str = "a\u{1b}[2J\u{202e}\u{9b}\u{7f}z";

fn is_plain(text: &str) -> bool {
    !text
        .chars()
        .any(|character| (character.is_control() && character != '\n') || character == '\u{202e}')
}

fn a_rule() -> Value {
    value!({
        "key": KEY,
        "program": "/opt/tools/deploy.sh",
        "arguments": ["--target", "staging.example.com"],
        "more_may_follow": true,
        "folder": "/work/widgets",
        "bound": ["/etc/tool.conf"],
        "mappings": [{"variable": "TOKEN", "secret": "deploy-token"}],
        "permissions": {"delivery": "environment", "output": "returned"},
        "saved_at": "2027-01-15T08:00:00Z",
        "for_task": null,
    })
}

#[test]
fn a_rule_is_shown_with_all_it_covers_and_permits() {
    let shown = |given: Value| rule(&serde_json::from_value(given).unwrap());
    let saved = shown(a_rule());
    for part in [
        KEY,
        "/opt/tools/deploy.sh",
        "--target",
        "staging.example.com",
        "others may follow",
        "/work/widgets",
        "/etc/tool.conf",
        "TOKEN",
        "deploy-token",
        "in the environment",
        "comes back",
        "2027-01-15T08:00:00Z",
        "until it is revoked",
    ] {
        assert!(saved.contains(part), "{part}: {saved}");
    }
    let mut strict = a_rule();
    strict["more_may_follow"] = value!(false);
    strict["permissions"] = value!({"delivery": "descriptor", "output": "private"});
    strict["for_task"] = value!(4242);
    let strict = shown(strict);
    for part in [
        "no others",
        "a descriptor",
        "stays private",
        "until process 4242 ends",
    ] {
        assert!(strict.contains(part), "{part}: {strict}");
        assert!(!saved.contains(part), "{part}: {saved}");
    }
}

/// Anything that took the socket's place can say anything, and what is shown here is read by a
/// terminal before it is read by a person.
#[test]
fn nothing_the_host_process_says_steers_the_terminal() {
    let mut hostile = a_rule();
    hostile["program"] = value!(format!("/{HOSTILE}"));
    hostile["arguments"] = value!([HOSTILE]);
    hostile["folder"] = value!(format!("/{HOSTILE}"));
    hostile["bound"] = value!([format!("/{HOSTILE}")]);
    let hostile: RuleLine = serde_json::from_value(hostile).unwrap();
    let words = Problem {
        code: ErrorCode::Internal,
        message: HOSTILE.to_owned(),
    };
    // A label has no control characters, and may have the others.
    let asked: JournalEntry = serde_json::from_value(value!({
        "at": "2027-01-15T08:00:00Z", "kind": "asked", "run": RUN, "key": KEY,
        "secrets": ["deploy-token"], "item": "a\u{202e}z",
    }))
    .unwrap();
    for (text, pieces) in [
        (rule(&hostile), 4),
        (problem(&words), 1),
        (entry(&asked), 1),
    ] {
        assert!(is_plain(&text), "{text:?}");
        assert_eq!(text.matches("⟨U+202E⟩").count(), pieces, "{text:?}");
    }
}

/// A program reads the very text out of it, and a terminal that shows it does nothing.
#[test]
fn json_holds_every_text_as_it_is_and_no_character_that_steers_the_terminal() {
    let given = value!({"text": format!("{HOSTILE}\u{1f511} \u{e9}\n")});
    let text = escaped_json(&format!("{given:#}"));
    assert!(text.is_ascii() && is_plain(&text), "{text:?}");
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap(), given);
}

#[test]
fn a_run_exits_with_the_status_of_its_program_and_never_with_success_for_another() {
    let rows = [
        (Ended::Status(0), 0),
        (Ended::Status(7), 7),
        (Ended::Status(255), 255),
        (Ended::Status(256), 255),
        (Ended::Status(-1), 255),
        (Ended::Signal(15), 143),
        (Ended::Signal(-128), 255),
        (Ended::Signal(i32::MAX), 255),
    ];
    for (ended, expected) in rows {
        assert_eq!(status(ended), expected, "{ended:?}");
    }
}

fn ran(ended: Ended, output: RunOutput) -> RunAnswer {
    RunAnswer {
        run: RunId::parse(RUN).unwrap(),
        ended,
        output,
    }
}

#[test]
fn the_outcome_of_a_run_says_how_it_ended_and_where_its_output_is() {
    let stream = |end| ReturnedStream {
        bytes: OutputBytes(b"words".to_vec()),
        end,
    };
    let returned = |stdout, stderr| {
        RunOutput::Returned(ReturnedOutput {
            stdout: stream(stdout),
            stderr: stream(stderr),
        })
    };
    let open = format!("yw secret log --open {RUN}");
    let whole = StreamEnd::Whole;
    let rows: [(RunAnswer, &[&str]); 8] = [
        (
            ran(Ended::Status(3), returned(whole, whole)),
            &["with status 3"],
        ),
        (
            ran(Ended::Signal(9), returned(whole, whole)),
            &["by signal 9"],
        ),
        (
            ran(Ended::Status(0), returned(StreamEnd::RoomRanOut, whole)),
            &["with status 0", "standard output is cut: it wrote more"],
        ),
        (
            ran(Ended::Status(0), returned(whole, StreamEnd::RoomRanOut)),
            &["with status 0", "standard error is cut: it wrote more"],
        ),
        (
            ran(Ended::Status(0), returned(StreamEnd::StillHeld, whole)),
            &["with status 0", "still had its standard output open"],
        ),
        (
            ran(Ended::Status(0), returned(StreamEnd::StillWritten, whole)),
            &[
                "with status 0",
                "standard output is cut: a process it left behind was still writing",
            ],
        ),
        (
            ran(Ended::Status(3), RunOutput::Private),
            &["with status 3", "private", &open],
        ),
        (
            ran(Ended::Status(3), RunOutput::PrivateLost),
            &["with status 3", "lost"],
        ),
    ];
    let told = [
        "is cut",
        "wrote more",
        "still had",
        "still writing",
        "private",
        &open,
        "lost",
    ];
    for (answer, parts) in rows {
        let text = outcome(&answer);
        for part in parts {
            assert!(text.contains(part), "{part}: {text}");
        }
        for other in told {
            let expected = parts.iter().any(|part| part.contains(other));
            assert_eq!(text.contains(other), expected, "{other}: {text}");
        }
    }
}

#[test]
fn an_entry_of_the_journal_is_one_line_with_what_happened_and_to_what() {
    let used = |kind: &str| {
        value!({"at": "2027-01-15T08:00:00Z", "kind": kind, "run": RUN, "key": KEY,
                "secrets": ["deploy-token", "api-token"]})
    };
    let with = |kind: &str, field: &str, what: Value| {
        let mut entry = used(kind);
        entry[field] = what;
        entry
    };
    let alone = |kind: &str, field: &str, what: &str| value!({"at": "2027-01-15T08:00:00Z", "kind": kind, field: what});
    let mut revoked = alone("rule_revoked", "key", KEY);
    revoked["secrets"] = value!(["deploy-token"]);
    let use_parts = [RUN, KEY, "api-token, deploy-token"];
    let rows: [(Value, &[&str]); 12] = [
        (used("asked"), &["asked"]),
        (
            with("asked", "item", value!("acme/widgets#42")),
            &["asked", "acme/widgets#42"],
        ),
        (
            with("approved", "scope", value!("always")),
            &["approved", "always"],
        ),
        (
            with("refused", "why", value!("timed_out")),
            &["refused", "timed out"],
        ),
        (used("starting"), &["starting"]),
        (
            with("ended", "how", value!({"program": {"status": 7}})),
            &["ended", "status 7"],
        ),
        (
            with("ended", "how", value!({"program": {"signal": 9}})),
            &["ended", "signal 9"],
        ),
        (
            with("ended", "how", value!({"not_started": "changed"})),
            &["ended", "not started", "changed"],
        ),
        (used("rule_saved"), &["rule saved"]),
        (revoked, &["rule revoked", KEY, "deploy-token"]),
        (
            alone("secret_set", "secret", "deploy-token"),
            &["secret set", "deploy-token"],
        ),
        (alone("output_opened", "run", RUN), &["output opened", RUN]),
    ];
    for (given, parts) in rows {
        let is_use = given.get("run").is_some() && given.get("key").is_some();
        let text = entry(&serde_json::from_value(given).unwrap());
        let all = parts
            .iter()
            .chain(is_use.then_some(&use_parts).into_iter().flatten());
        for part in all.chain(&["2027-01-15T08:00:00Z"]) {
            assert!(text.contains(part), "{part}: {text}");
        }
        assert_eq!(text.lines().count(), 1, "{text}");
    }
}

/// It is handed on as evidence, and whoever reads it there sees nothing else of the journal.
#[test]
fn a_summary_says_whether_the_journal_it_was_read_from_holds() {
    for (chain, said) in [
        (value!("holds"), "journal: holds"),
        (value!({"torn": {"line": 4}}), "journal: torn at line 4"),
        (value!({"broken": {"line": 5}}), "journal: broken at line 5"),
    ] {
        let answer = value!({
            "item": "acme/widgets#42",
            "summary": {"counts": {"asked": 2, "rule_saved": 1}, "keys": [KEY]},
            "chain": chain,
        });
        let text = summary(&serde_json::from_value(answer).unwrap());
        let key = format!("operation: {KEY}");
        for part in [said, "asked: 2", "rule saved: 1", &key] {
            assert!(text.contains(part), "{part}: {text}");
        }
    }
}

/// The host process knows why; what to type is known here.
#[test]
fn a_problem_the_person_can_do_something_about_says_what() {
    let rows = [
        (ErrorCode::Busy, "Answer or close the open window"),
        (ErrorCode::UnknownSecret, "yw secret set"),
        (ErrorCode::UnknownRule, "yw secret rules list"),
        (ErrorCode::VaultLost, "docs/secrets.md"),
        (ErrorCode::Internal, "docs/secrets.md"),
    ];
    for (code, advice) in rows {
        let text = problem(&Problem {
            code,
            message: "the words of the host process".to_owned(),
        });
        assert!(
            text.starts_with("The words of the host process. "),
            "{text}"
        );
        assert!(text.contains(advice), "{advice}: {text}");
    }
}
