use serde_json::{Value, json};

use super::*;

const ID: &str = "7";
const COMMIT: &str = "0c3b287d1f0a4e5b6c7d8e9f0a1b2c3d4e5f6a7b";

fn printed(result: &str) -> Vec<u8> {
    format!(r#"{{"jsonrpc":"2.0","id":"{ID}","result":{result}}}"#).into_bytes()
}

fn publish(result: &str) -> Result<PublishAnswer, AnswerError> {
    PublishRequest::read(ID, &printed(result))
}

fn published(result: &str) -> Result<PublishedAnswer, AnswerError> {
    PublishedRequest::read(ID, &printed(result))
}

fn settings() -> Settings {
    Settings::from([("service".to_owned(), crate::Setting::Text("shop".into()))])
}

#[test]
fn a_program_is_asked_to_publish_with_the_changes_in_their_order_and_what_they_stand_on() {
    let change = |name, revision, title| ChangeSent {
        name,
        revision,
        title,
    };
    let line = PublishRequest {
        protocol: Protocol::SPOKEN[0],
        key: "4f1c09ab77de-12",
        recipient: "production",
        candidate: "4f1c09ab77de",
        commit: COMMIT,
        base: "9e8d7c6b",
        changes: &[
            change("search", "b2", "Search by name"),
            change("billing", "a1", "Bills in euro"),
        ],
        repository: "/work/shop/.git",
        settings: &settings(),
        seconds_left: 300,
    }
    .line(ID)
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&line).unwrap(),
        json!({
            "jsonrpc": "2.0",
            "id": ID,
            "method": "publish",
            "params": {
                "protocol": 1,
                "key": "4f1c09ab77de-12",
                "recipient": "production",
                "candidate": "4f1c09ab77de",
                "commit": COMMIT,
                "base": "9e8d7c6b",
                "changes": [
                    { "name": "search", "revision": "b2", "title": "Search by name" },
                    { "name": "billing", "revision": "a1", "title": "Bills in euro" },
                ],
                "repository": "/work/shop/.git",
                "settings": { "service": "shop" },
                "seconds_left": 300,
            },
        })
    );
}

#[test]
fn a_program_is_asked_what_became_of_a_publication_by_the_same_key() {
    let line = PublishedRequest {
        protocol: Protocol::SPOKEN[0],
        key: "4f1c09ab77de-12",
        recipient: "production",
        candidate: "4f1c09ab77de",
        commit: COMMIT,
        repository: "/work/shop/.git",
        settings: &settings(),
        seconds_left: 60,
    }
    .line(ID)
    .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&line).unwrap(),
        json!({
            "jsonrpc": "2.0",
            "id": ID,
            "method": "published",
            "params": {
                "protocol": 1,
                "key": "4f1c09ab77de-12",
                "recipient": "production",
                "candidate": "4f1c09ab77de",
                "commit": COMMIT,
                "repository": "/work/shop/.git",
                "settings": { "service": "shop" },
                "seconds_left": 60,
            },
        })
    );
}

#[test]
fn each_answer_to_a_request_to_publish_is_told_from_the_others() {
    let reason = || "The branch is locked.".to_owned();
    for (result, answer) in [
        (
            r#"{"outcome":"taken","reference":"deploys/41"}"#,
            PublishAnswer::Taken {
                reference: "deploys/41".to_owned(),
            },
        ),
        (
            r#"{"outcome":"refused","reason":"The branch is locked."}"#,
            PublishAnswer::Refused { reason: reason() },
        ),
        (
            r#"{"outcome":"broken","reason":"The branch is locked."}"#,
            PublishAnswer::Broken { reason: reason() },
        ),
    ] {
        assert_eq!(publish(result), Ok(answer), "{result}");
    }
}

#[test]
fn each_answer_to_what_became_of_a_publication_is_told_from_the_others() {
    let reason = || "The copy stopped halfway.".to_owned();
    let long = "a1".repeat(32);
    let live = |commit: Option<&str>| PublishedAnswer::Live {
        version: "2.4.0".to_owned(),
        commit: commit.map(str::to_owned),
    };
    let taken = PublishedAnswer::Taken {
        reference: "deploys/41".to_owned(),
    };
    for (result, answer) in [
        (
            r#"{"outcome":"absent"}"#.to_owned(),
            PublishedAnswer::Absent,
        ),
        (
            r#"{"outcome":"begun","reason":"The copy stopped halfway."}"#.to_owned(),
            PublishedAnswer::Begun { reason: reason() },
        ),
        // A commit is a key of another outcome, so what it says here is passed over.
        (
            r#"{"outcome":"taken","reference":"deploys/41","commit":"0c3b287"}"#.to_owned(),
            taken,
        ),
        (
            r#"{"outcome":"live","version":"2.4.0"}"#.to_owned(),
            live(None),
        ),
        (
            format!(r#"{{"outcome":"live","version":"2.4.0","commit":"{COMMIT}"}}"#),
            live(Some(COMMIT)),
        ),
        (
            format!(r#"{{"outcome":"live","version":"2.4.0","commit":"{long}"}}"#),
            live(Some(&long)),
        ),
        (
            r#"{"outcome":"failed","reason":"The copy stopped halfway."}"#.to_owned(),
            PublishedAnswer::Failed { reason: reason() },
        ),
        (
            r#"{"outcome":"broken","reason":"The copy stopped halfway."}"#.to_owned(),
            PublishedAnswer::Broken { reason: reason() },
        ),
    ] {
        assert_eq!(published(&result), Ok(answer), "{result}");
    }
}

#[test]
fn an_answer_with_a_blank_text_where_its_outcome_owes_one_is_none() {
    for result in [
        r#"{"outcome":"taken","reference":" "}"#,
        r#"{"outcome":"refused","reason":""}"#,
        r#"{"outcome":"broken","reason":""}"#,
    ] {
        let refused = publish(result);
        assert!(
            matches!(refused, Err(AnswerError::Rule(_))),
            "{result}: {refused:?}"
        );
    }
    for result in [
        r#"{"outcome":"begun","reason":""}"#,
        r#"{"outcome":"taken","reference":""}"#,
        r#"{"outcome":"live","version":""}"#,
        r#"{"outcome":"failed","reason":""}"#,
        r#"{"outcome":"broken","reason":""}"#,
    ] {
        let refused = published(result);
        assert!(
            matches!(refused, Err(AnswerError::Rule(_))),
            "{result}: {refused:?}"
        );
    }
}

#[test]
fn a_live_version_names_its_commit_in_full_or_not_at_all() {
    for commit in ["0c3b287", &format!("{COMMIT}0"), &COMMIT.to_uppercase()] {
        let refused = published(&format!(
            r#"{{"outcome":"live","version":"2.4.0","commit":"{commit}"}}"#
        ));
        assert!(
            matches!(refused, Err(AnswerError::Rule(_))),
            "{commit}: {refused:?}"
        );
    }
}

#[test]
fn an_outcome_that_the_operation_does_not_have_is_no_answer_to_it() {
    for result in [r#"{"outcome":"absent"}"#, r#"{"outcome":"fine"}"#] {
        let refused = publish(result);
        assert!(
            matches!(
                refused,
                Err(AnswerError::OtherResult(Operation::Publish, _))
            ),
            "{result}: {refused:?}"
        );
    }
    let refused = published(r#"{"outcome":"refused","reason":"The branch is locked."}"#);
    assert!(
        matches!(
            refused,
            Err(AnswerError::OtherResult(Operation::Published, _))
        ),
        "{refused:?}"
    );
}
