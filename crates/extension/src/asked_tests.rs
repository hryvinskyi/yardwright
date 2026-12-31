use std::borrow::Cow;
use std::collections::BTreeMap;

use super::*;
use crate::{
    Asking as _, CheckAnswer, CheckRequest, Finding, LONGEST_ANSWER, Protocol, Setting, Settings,
    Verdict,
};

/// A request as yw writes it by the version 1 of the calls, and with keys that this version does not know.
const ASKED: &str = r#"{"jsonrpc":"2.0","id":"7","method":"check","later":true,"params":{"protocol":1,
"check":"licences","tree":"/work","commit":"0c3b287","files":"/files/names","settings":{"allow":["MIT"]},
"seconds_left":90,"context":{"run":"r-1"},"later":{"cost":3}}}"#;

fn read(line: &str) -> Result<Asked<CheckRequest<'static>>, NotAsked> {
    Asked::read(line.as_bytes())
}

#[test]
fn a_program_reads_all_that_it_is_asked_and_passes_over_what_it_does_not_know() {
    let allow = Setting::Texts(vec!["MIT".to_owned()]);
    let request = CheckRequest {
        protocol: Protocol::SPOKEN[0],
        check: "licences".into(),
        tree: "/work".into(),
        commit: "0c3b287".into(),
        files: "/files/names".into(),
        settings: Cow::Owned(Settings::from([("allow".to_owned(), allow)])),
        seconds_left: 90,
        context: Cow::Owned(BTreeMap::from([("run".to_owned(), "r-1".to_owned())])),
    };
    assert_eq!(read(ASKED).map(|asked| asked.request), Ok(request));
}

#[test]
fn whoever_asked_reads_the_verdict_that_was_given() {
    let asked = read(ASKED).unwrap();
    let text = || "Two\nlines.".to_owned();
    let found = |line| Finding {
        file: "src/a.rs".to_owned(),
        line,
        rule: "licence".to_owned(),
        text: text(),
    };
    for verdict in [
        Verdict::Passed { covered: text() },
        Verdict::Violated {
            covered: text(),
            findings: vec![found(Some(12)), found(None)],
        },
        Verdict::Incomplete(text()),
        Verdict::Broken(text()),
        Verdict::Asks(text()),
    ] {
        let answer = CheckAnswer {
            verdict: verdict.clone(),
        };
        let line = asked.answer(answer).unwrap();
        assert_eq!(line.matches('\n').count(), 1, "{line}");
        let answer = CheckRequest::read("7", line.as_bytes());
        assert_eq!(answer.map(|answer| answer.verdict), Ok(verdict));
    }
}

#[test]
fn a_verdict_that_whoever_asked_would_not_take_is_not_given() {
    let asked = read(ASKED).unwrap();
    let passed = |covered: String| {
        let verdict = Verdict::Passed { covered };
        asked.answer(CheckAnswer { verdict })
    };
    assert!(matches!(passed(" ".to_owned()), Err(AnswerError::Rule(_))));
    let long = passed("a".repeat(LONGEST_ANSWER));
    assert_eq!(long, Err(AnswerError::TooLong));
}

#[test]
fn what_asks_for_something_else_is_refused_by_the_code_of_its_fault() {
    let but = |old: &str, new: &str| {
        assert_eq!(ASKED.matches(old).count(), 1, "{old}");
        ASKED.replace(old, new)
    };
    for (line, code) in [
        (String::new(), -32700),
        ("[]".to_owned(), -32600),
        (but(r#""jsonrpc":"2.0""#, r#""jsonrpc":"1.0""#), -32600),
        (but(r#""id":"7""#, r#""id":7"#), -32600),
        (but(r#""method":"check""#, r#""method":"publish""#), -32601),
        (but(r#""files":"/files/names","#, ""), -32602),
        (but(r#""protocol":1"#, r#""protocol":2"#), -32602),
    ] {
        let refused = read(&line).unwrap_err().answer();
        assert_eq!(
            CheckRequest::read("7", refused.as_bytes()),
            Err(AnswerError::Refused(code)),
            "{line}"
        );
    }
}
