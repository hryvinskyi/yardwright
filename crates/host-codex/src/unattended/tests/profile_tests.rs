use serde_json::json;
use yw_run::{AgentProfile, ProfileError};

use super::*;

/// An agent that is given a variable, and one that is given a tool server.
fn given() -> [AgentProfile; 2] {
    let server =
        json!({"name": "tracker", "is": {"program": {"command": "tools", "arguments": []}}});
    [
        json!({"environment": ["LOG_LEVEL"]}),
        json!({"tool_servers": [server]}),
    ]
    .map(|given| serde_json::from_value(given).unwrap())
}

#[test]
fn independent_review_uses_its_model_and_supported_effort() {
    let profile = AgentProfile {
        model: Some("example-review".to_owned()),
        reasoning_effort: Some("minimal".to_owned()),
        ..AgentProfile::default()
    };
    assert!(Codex.validate_profile(&profile).is_ok());
    assert!(
        Codex
            .validate_profile(&AgentProfile {
                reasoning_effort: Some("max".to_owned()),
                ..profile.clone()
            })
            .is_err()
    );
    let call = Codex.invocation(
        &Order {
            profile: &profile,
            ..order(Work::Review)
        },
        &[],
    );
    let args = texts(&call);
    assert!(
        args.windows(2)
            .any(|pair| pair == ["--model", "example-review"])
    );
    assert!(args.contains(&"model_reasoning_effort=\"minimal\""));
    assert!(!args.contains(&"resume"));
}

#[test]
fn cached_input_is_already_in_input_and_reasoning_is_already_in_output() {
    let answer = read(
        IMPLEMENT,
        true,
        include_str!("../../../unattended/resume.jsonl"),
    );
    assert_eq!(answer.tokens, Some(82_553));
    assert_eq!(answer.cost, None);
    let overflow = read(
        IMPLEMENT,
        true,
        r#"{"type":"turn.completed","usage":{"input_tokens":18446744073709551615,"output_tokens":1}}"#,
    );
    assert_eq!(overflow.tokens, None);
}

#[test]
fn the_implementation_schema_distinguishes_questions_from_finished_work() {
    let question = r#"{"type":"item.completed","item":{"type":"agent_message","text":"{\"summary\":\"\",\"assumptions\":[],\"questions\":[\"Which fee?\"]}"}}
{"type":"turn.completed"}"#;
    assert!(
        matches!(read(IMPLEMENT, true, question).said, Said::Asked(q) if q.all()[0].text() == "Which fee?")
    );
    let session = AgentSession {
        id: "resume-test".into(),
        cost: None,
    };
    for work in [
        IMPLEMENT,
        Work::Implement {
            session: Some(&session),
            commands: &[],
            tool_servers: &[],
        },
    ] {
        assert!(
            Codex
                .invocation(&order(work), &[])
                .arguments
                .contains(&Argument::File {
                    name: "implement-schema.json",
                    content: yw_run::IMPLEMENT_SCHEMA.to_owned()
                })
        );
    }
}

#[test]
fn an_agent_kept_apart_is_given_neither_variables_nor_tool_servers() {
    let answers = given().map(|profile| Codex.validate_profile(&profile));
    assert_eq!(
        answers,
        [
            Err(ProfileError::NoEnvironment),
            Err(ProfileError::NoToolServers)
        ]
    );
}
