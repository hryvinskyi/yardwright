use serde_json::{Value, json};

use super::*;
use crate::{Asked, Isolation};

const ID: &str = "7";

fn printed(result: &Value) -> Vec<u8> {
    let answer = json!({ "jsonrpc": "2.0", "id": ID, "result": result });
    answer.to_string().into_bytes()
}

fn provide<'a>() -> ProvideRequest<'a> {
    let needs = Needs {
        isolation: Some(Isolation::Container),
        ..Needs::default()
    };
    ProvideRequest {
        protocol: Protocol::SPOKEN[0],
        name: "r-1-php".into(),
        tree: "/work".into(),
        commit: "0c3b287".into(),
        needs: Cow::Owned(needs),
        settings: Cow::Owned(Settings::new()),
        seconds_left: 90,
        context: Cow::Owned(BTreeMap::from([("run".to_owned(), "r-1".to_owned())])),
    }
}

fn execute<'a>() -> ExecuteRequest<'a> {
    ExecuteRequest {
        protocol: Protocol::SPOKEN[0],
        name: "r-1-php".into(),
        handle: "c0ffee".into(),
        command: "composer test".into(),
        variables: Cow::Owned(BTreeMap::from([("CI".to_owned(), "1".to_owned())])),
        settings: Cow::Owned(Settings::new()),
        seconds_left: 60,
    }
}

fn release<'a>(handle: Option<&'a str>) -> ReleaseRequest<'a> {
    ReleaseRequest {
        protocol: Protocol::SPOKEN[0],
        name: "r-1-php".into(),
        handle: handle.map(Into::into),
        settings: Cow::Owned(Settings::new()),
        seconds_left: 30,
    }
}

fn params(line: &str, method: &str) -> Value {
    let mut line: Value = serde_json::from_str(line).unwrap();
    assert_eq!(line["method"], method);
    line["params"].take()
}

#[test]
fn a_place_is_asked_for_used_and_given_up_by_one_name() {
    assert_eq!(
        params(&provide().line(ID).unwrap(), "provide"),
        json!({
            "protocol": 1,
            "name": "r-1-php",
            "tree": "/work",
            "commit": "0c3b287",
            "needs": { "isolation": "container" },
            "settings": {},
            "seconds_left": 90,
            "context": { "run": "r-1" },
        })
    );
    assert_eq!(
        params(&execute().line(ID).unwrap(), "execute"),
        json!({
            "protocol": 1,
            "name": "r-1-php",
            "handle": "c0ffee",
            "command": "composer test",
            "variables": { "CI": "1" },
            "settings": {},
            "seconds_left": 60,
        })
    );
    let never_ready = json!({
        "protocol": 1,
        "name": "r-1-php",
        "settings": {},
        "seconds_left": 30,
    });
    assert_eq!(
        params(&release(None).line(ID).unwrap(), "release"),
        never_ready
    );
}

/// Checks that a program that answers `request` with each of these `answers` is understood.
fn is_understood<R>(request: &R, answers: impl IntoIterator<Item = R::Answer>)
where
    R: Answering + serde::de::DeserializeOwned,
    R::Answer: Clone + PartialEq + std::fmt::Debug,
{
    let line = request.line(ID).unwrap();
    let asked = Asked::<R>::read(line.as_bytes()).unwrap();
    for answer in answers {
        let line = asked.answer(answer.clone()).unwrap();
        assert_eq!(R::read(ID, line.as_bytes()), Ok(answer));
    }
}

#[test]
fn whoever_asked_reads_the_answer_that_was_given() {
    let why = || "The registry does not answer.".to_owned();
    let offers = Offers {
        isolation: Some(Isolation::Container),
        tools: BTreeMap::from([("php".to_owned(), "8.3.12".to_owned())]),
        ..Offers::default()
    };
    let ready = ProvideAnswer::Ready {
        handle: "c0ffee".to_owned(),
        offers,
        stands_seconds: Some(3600),
    };
    is_understood(
        &provide(),
        [
            ready,
            ProvideAnswer::Unfit(why()),
            ProvideAnswer::Broken(why()),
        ],
    );
    is_understood(
        &execute(),
        [ExecuteAnswer::Ended(143), ExecuteAnswer::Lost(why())],
    );
    is_understood(
        &release(Some("c0ffee")),
        [ReleaseAnswer::Released, ReleaseAnswer::Kept(why())],
    );
}

#[test]
fn an_answer_that_leaves_out_what_its_outcome_owes_is_none() {
    let provided = |result: Value| ProvideRequest::read(ID, &printed(&result)).unwrap_err();
    let executed = |result: Value| ExecuteRequest::read(ID, &printed(&result)).unwrap_err();
    let released = |result: Value| ReleaseRequest::read(ID, &printed(&result)).unwrap_err();
    for refused in [
        provided(json!({ "outcome": "ready", "offers": {} })),
        provided(json!({ "outcome": "unfit" })),
        provided(json!({ "outcome": "broken", "reason": " " })),
        executed(json!({ "outcome": "ended" })),
        executed(json!({ "outcome": "lost" })),
        released(json!({ "outcome": "kept" })),
    ] {
        assert!(matches!(refused, AnswerError::Rule(_)), "{refused}");
    }
    let no_status = executed(json!({ "outcome": "ended", "status": 256 }));
    assert!(
        matches!(no_status, AnswerError::OtherResult(..)),
        "{no_status}"
    );
}
