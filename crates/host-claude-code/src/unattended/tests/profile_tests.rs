use serde_json::json;
use yw_run::AgentProfile;

use super::*;

/// The profile of an agent that is given a program and an address as tool servers.
fn with_servers() -> AgentProfile {
    let headers = json!([{"name": "Authorization", "variable": "DOCS_AUTHORIZATION"}]);
    let tracker =
        json!({"command": "/home/alice/widgets/bin/tracker-tools", "arguments": ["--read-only"]});
    let docs = json!({"url": "https://tools.example.com/mcp", "headers": headers});
    let servers = json!([
        {"name": "tracker", "is": {"program": tracker}},
        {"name": "docs", "is": {"address": docs}},
    ]);
    serde_json::from_value(json!({"tool_servers": servers})).unwrap()
}

/// The arguments that follow `--mcp-config`, up to the next option; `None` without it. No order lets
/// the program look for servers elsewhere.
fn servers_told(order: &Order<'_>) -> Option<Vec<Argument>> {
    let mut arguments = ClaudeCode.invocation(order, &[]).arguments.into_iter();
    assert!(
        arguments
            .clone()
            .any(|one| one == Argument::from("--strict-mcp-config"))
    );
    arguments.find(|one| *one == Argument::from("--mcp-config"))?;
    let is_option = |one: &Argument| matches!(one, Argument::Text(text) if text.starts_with("--"));
    Some(arguments.take_while(|one| !is_option(one)).collect())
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
                    tool_servers: &[],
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
            tool_servers: &[],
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
fn an_agent_at_work_is_given_its_tool_servers_with_every_tool_of_theirs_and_no_other_agent_is() {
    let profile = with_servers();
    assert_eq!(ClaudeCode.validate_profile(&profile), Ok(()));
    let commands = ["cargo test".to_owned()];
    let of = |work| Order {
        profile: &profile,
        ..order(work)
    };
    let at_work = of(Work::Implement {
        session: None,
        commands: &commands,
        tool_servers: &profile.tool_servers,
    });
    let told = servers_told(&at_work).unwrap_or_default();
    let [Argument::File { content, .. }] = told.as_slice() else {
        panic!("not one file: {told:?}");
    };
    assert_eq!(
        serde_json::from_str::<Value>(content).unwrap(),
        json!({"mcpServers": {
            "tracker": {
                "command": "/home/alice/widgets/bin/tracker-tools",
                "args": ["--read-only"],
            },
            "docs": {
                "type": "http",
                "url": "https://tools.example.com/mcp",
                "headers": {"Authorization": "${DOCS_AUTHORIZATION}"},
            },
        }})
    );
    let allowed = ClaudeCode.invocation(&at_work, &[]);
    assert_eq!(
        values(&allowed, "--allowedTools"),
        [
            "Bash(cargo test)",
            "Bash(cargo test *)",
            "mcp__tracker",
            "mcp__docs"
        ]
    );
    for work in [Work::Answer { session: None }, Work::Review] {
        assert_eq!(servers_told(&of(work)), None, "{work:?}");
    }
}
