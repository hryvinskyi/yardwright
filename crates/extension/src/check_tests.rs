use super::*;
use crate::{Finding, Setting, Verdict};

const ID: &str = "r-1:checks:1";

fn read(result: &str) -> Result<Verdict, AnswerError> {
    let printed = format!(r#"{{"jsonrpc":"2.0","id":"{ID}","result":{result}}}"#);
    CheckRequest::read(ID, printed.as_bytes()).map(|answer| answer.verdict)
}

fn found(file: &str, line: Option<u32>) -> Finding {
    Finding {
        file: file.to_owned(),
        line,
        rule: "licence".to_owned(),
        text: "GPL-3.0 is not allowed".to_owned(),
    }
}

#[test]
fn a_program_is_asked_on_one_line_with_all_it_needs_to_judge() {
    let allow = Setting::Texts(vec!["MIT".to_owned()]);
    let settings = Settings::from([("allow".to_owned(), allow)]);
    let context = BTreeMap::from([("run".to_owned(), "r-1".to_owned())]);
    let line = CheckRequest {
        protocol: Protocol::SPOKEN[0],
        check: "licences".into(),
        tree: "/work/a\nb".into(),
        commit: "0c3b287".into(),
        files: "/files/names".into(),
        settings: Cow::Owned(settings),
        seconds_left: 90,
        context: Cow::Owned(context),
    }
    .line(ID)
    .unwrap();

    assert_eq!(line.matches('\n').count(), 1);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&line).unwrap(),
        serde_json::json!({
            "jsonrpc": "2.0",
            "id": ID,
            "method": "check",
            "params": {
                "protocol": 1,
                "check": "licences",
                "tree": "/work/a\nb",
                "commit": "0c3b287",
                "files": "/files/names",
                "settings": { "allow": ["MIT"] },
                "seconds_left": 90,
                "context": { "run": "r-1" },
            },
        })
    );
}

#[test]
fn each_outcome_is_told_from_the_others() {
    let covered = || "214 packages".to_owned();
    let place =
        r#"{"file":"Cargo.toml","line":12,"rule":"licence","text":"GPL-3.0 is not allowed"}"#;
    let whole = r#"{"file":"src/a.rs","rule":"licence","text":"GPL-3.0 is not allowed"}"#;
    for (result, verdict) in [
        (
            r#"{"outcome":"passed","covered":"214 packages"}"#.to_owned(),
            Verdict::Passed { covered: covered() },
        ),
        (
            format!(
                r#"{{"outcome":"violated","covered":"214 packages","findings":[{place},{whole}]}}"#
            ),
            Verdict::Violated {
                covered: covered(),
                findings: vec![found("Cargo.toml", Some(12)), found("src/a.rs", None)],
            },
        ),
        (
            r#"{"outcome":"incomplete","reason":"No lock file."}"#.to_owned(),
            Verdict::Incomplete("No lock file.".to_owned()),
        ),
        (
            r#"{"outcome":"broken","reason":"The list of licences is damaged."}"#.to_owned(),
            Verdict::Broken("The list of licences is damaged.".to_owned()),
        ),
        (
            r#"{"outcome":"asks","question":"Is 0BSD allowed?"}"#.to_owned(),
            Verdict::Asks("Is 0BSD allowed?".to_owned()),
        ),
        // A later version of the calls may say more.
        (
            r#"{"outcome":"passed","covered":"214 packages","cost":3}"#.to_owned(),
            Verdict::Passed { covered: covered() },
        ),
    ] {
        assert_eq!(read(&result), Ok(verdict), "{result}");
    }
}

#[test]
fn an_answer_that_leaves_out_what_its_outcome_owes_is_none() {
    let place = |file: &str| format!(r#"{{"file":"{file}","rule":"licence","text":"No."}}"#);
    let violated = |findings: &str| {
        format!(r#"{{"outcome":"violated","covered":"all","findings":[{findings}]}}"#)
    };
    for result in [
        r#"{"outcome":"passed"}"#.to_owned(),
        r#"{"outcome":"passed","covered":" "}"#.to_owned(),
        format!(
            r#"{{"outcome":"passed","covered":"all","findings":[{}]}}"#,
            place("a")
        ),
        violated(""),
        violated(r#"{"file":"a","line":0,"rule":"licence","text":"No."}"#),
        violated(r#"{"file":"a","rule":"","text":"No."}"#),
        violated(r#"{"file":"a","rule":"licence","text":"\n"}"#),
        violated(&place("")),
        violated(&place("/etc/passwd")),
        violated(&place("../beside")),
        violated(&place("src/../../beside")),
        violated(&place("src//a")),
        r#"{"outcome":"incomplete"}"#.to_owned(),
        r#"{"outcome":"broken","reason":""}"#.to_owned(),
        r#"{"outcome":"asks","reason":"Is it?"}"#.to_owned(),
    ] {
        let refused = read(&result);
        assert!(
            matches!(refused, Err(AnswerError::Rule(_))),
            "{result}: {refused:?}"
        );
    }
}

#[test]
fn what_is_not_one_answer_to_this_request_is_none() {
    let passed = r#""result":{"outcome":"passed","covered":"all"}"#;
    let mine = format!(r#"{{"jsonrpc":"2.0","id":"{ID}",{passed}}}"#);
    let form = AnswerError::OtherForm(Operation::Check);
    assert!(CheckRequest::read(ID, format!("\n{mine}\n\n").as_bytes()).is_ok());
    for (printed, error) in [
        (String::new(), AnswerError::Unreadable),
        ("Checking…\n".to_owned(), AnswerError::Unreadable),
        (format!("Checking…\n{mine}"), AnswerError::Unreadable),
        (format!("{mine}\n{mine}"), AnswerError::MoreThanOne),
        (format!("{mine}\nDone."), AnswerError::MoreThanOne),
        (format!("[{mine}]"), form.clone()),
        (format!(r#"{{"id":"{ID}",{passed}}}"#), form.clone()),
        (
            format!(r#"{{"jsonrpc":"1.0","id":"{ID}",{passed}}}"#),
            form.clone(),
        ),
        (format!(r#"{{"jsonrpc":"2.0","id":"{ID}"}}"#), form.clone()),
        (
            format!(
                r#"{{"jsonrpc":"2.0","id":"{ID}",{passed},"error":{{"code":1,"message":"No"}}}}"#
            ),
            form.clone(),
        ),
        (
            format!(r#"{{"jsonrpc":"2.0","id":"{ID}","result":{{"outcome":"fine"}}}}"#),
            form,
        ),
        (
            format!(r#"{{"jsonrpc":"2.0","id":"r-2:checks:1",{passed}}}"#),
            AnswerError::OtherRequest,
        ),
        (
            r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"secret"}}"#.to_owned(),
            AnswerError::Refused(-32700),
        ),
        (
            format!(
                r#"{{"jsonrpc":"2.0","id":"{ID}","error":{{"code":-32601,"message":"secret"}}}}"#
            ),
            AnswerError::Refused(-32601),
        ),
    ] {
        assert_eq!(
            CheckRequest::read(ID, printed.as_bytes()),
            Err(error),
            "{printed}"
        );
    }
    assert_eq!(
        CheckRequest::read(ID, b"\xff"),
        Err(AnswerError::Unreadable)
    );
}
