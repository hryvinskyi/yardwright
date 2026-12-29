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
fn a_profile_configures_fixed_and_resumed_orders_with_supported_effort() {
    let profile = AgentProfile {
        model: Some("example-1".to_owned()),
        reasoning_effort: Some("high".to_owned()),
        ..AgentProfile::default()
    };
    assert!(ClaudeCode.validate_profile(&profile).is_ok());
    assert!(
        ClaudeCode
            .validate_profile(&AgentProfile {
                reasoning_effort: Some("minimal".to_owned()),
                ..profile.clone()
            })
            .is_err()
    );
    let session = AgentSession {
        id: "s-1".to_owned(),
        cost: None,
    };
    for resume in [None, Some(&session)] {
        let call = ClaudeCode.invocation(
            &Order {
                profile: &profile,
                ..order(Work::Implement {
                    session: resume,
                    commands: &[],
                })
            },
            &[],
        );
        assert_eq!(values(&call, "--model"), ["example-1"]);
        assert_eq!(values(&call, "--effort"), ["high"]);
        assert_eq!(
            values(&call, "--resume").first().copied(),
            resume.map(|s| s.id.as_str())
        );
    }
}

#[test]
fn resumed_usage_counts_each_input_category_and_output_once() {
    let session = AgentSession {
        id: "s-1".to_owned(),
        cost: Some(Money::from_micros(3298)),
    };
    let answer = read(
        Work::Implement {
            session: Some(&session),
            commands: &[],
        },
        true,
        include_str!("../../../unattended/resume.json"),
    );
    assert_eq!(answer.tokens, Some(44_732));
    assert_eq!(answer.cost, Some(Money::from_micros(595)));
    let failed = read(
        IMPLEMENT,
        false,
        include_str!("../../../unattended/budget.json"),
    );
    assert_eq!(failed.tokens, Some(20_418));
}

#[test]
fn an_agent_is_given_variables_and_no_tool_servers() {
    let answers = given().map(|profile| ClaudeCode.validate_profile(&profile));
    assert_eq!(answers, [Ok(()), Err(ProfileError::NoToolServers)]);
}
