use yw_domain::run::setup::RunRole;
use yw_domain::run::tools::{
    AgentVariable, ServerAddress, ServerIs, ServerProgram, ToolServer, ToolServerName, bounds,
};

use super::*;

/// What the variable `LOG_LEVEL` of the agent of `role` holds in a run with `profile`; `None` when the
/// file names no such profile.
fn log_level<'a>(
    file: &'a RunFile,
    profile: Option<&str>,
    role: RunRole,
) -> Option<Option<&'a str>> {
    let profile = profile.map(|name| ProfileName::parse(name).unwrap());
    let environment = file.environment(profile.as_ref(), role)?;
    let value = environment.value(&AgentVariable::parse("LOG_LEVEL").unwrap());
    Some(value.map(|value| value.as_str()))
}

#[test]
fn an_agent_has_the_variables_and_the_servers_of_the_table_that_names_it_alone() {
    let file = RunFile::parse(&format!(
        r#"
[[run.tool_servers]]
name = "tracker"
command = "./bin/tracker-tools"
arguments = ["--read-only"]
[[run.tool_servers]]
name = "docs"
url = "https://tools.example.com/mcp"
headers = {{ Authorization = "DOCS_AUTHORIZATION" }}
[run.implementer_profile]
environment = {{ LOG_LEVEL = "debug-5417" }}
tool_servers = ["docs", "tracker"]
[run.reviewer_profile]
environment = {{ LOG_LEVEL = "trace" }}
[run.profiles.quick.implementer_profile]
model = "example-1"
[run.profiles.night.implementer_profile]
environment = {{ LOG_LEVEL = "" }}
tool_servers = ["tracker"]
[run.profiles.second]
reviewer = "beta"
{CHECK}"#
    ))
    .unwrap();
    let tracker = ToolServer {
        name: ToolServerName::parse("tracker").unwrap(),
        is: ServerIs::Program(
            ServerProgram::parse(
                "./bin/tracker-tools".to_owned(),
                vec!["--read-only".to_owned()],
            )
            .unwrap(),
        ),
    };
    let header = ("Authorization".to_owned(), "DOCS_AUTHORIZATION".to_owned());
    let docs = ToolServer {
        name: ToolServerName::parse("docs").unwrap(),
        is: ServerIs::Address(
            ServerAddress::parse("https://tools.example.com/mcp".to_owned(), vec![header]).unwrap(),
        ),
    };
    let both = [docs, tracker.clone()];
    let none = [];
    let rows = [
        (None, Some("debug-5417"), &both[..], Some("trace")),
        (Some("quick"), None, &none[..], Some("trace")),
        (Some("night"), Some(""), &[tracker][..], Some("trace")),
        (Some("second"), Some("debug-5417"), &both[..], None),
    ];
    for (profile, implementer, servers, reviewer) in rows {
        let settings = profile.map_or_else(
            || file.settings.clone(),
            |name| file.with(&ProfileName::parse(name).unwrap()).unwrap(),
        );
        for (role, options, value) in [
            (
                RunRole::Implementer,
                &settings.implementer_profile,
                implementer,
            ),
            (RunRole::Reviewer, &settings.reviewer_profile, reviewer),
        ] {
            let has = log_level(&file, profile, role);
            assert_eq!(has, Some(value), "{profile:?} {role:?}");
            let names: Vec<_> = options
                .environment
                .iter()
                .map(AgentVariable::as_str)
                .collect();
            let named = value.map(|_| "LOG_LEVEL");
            assert_eq!(names, Vec::from_iter(named), "{profile:?} {role:?}");
        }
        let given = &settings.implementer_profile.tool_servers;
        assert_eq!(given, servers, "{profile:?}");
    }
    assert_eq!(log_level(&file, Some("other"), RunRole::Implementer), None);
    assert!(!format!("{file:?}").contains("5417"), "{file:?}");
}

#[test]
fn a_file_can_have_more_tool_servers_than_a_page_shows() {
    let servers: String = (0..=bounds::MAX_SERVERS)
        .map(|number| format!("[[run.tool_servers]]\nname = \"s{number}\"\ncommand = \"tools\"\n"))
        .collect();
    assert!(RunFile::parse(&format!("{servers}{CHECK}")).is_ok());
}
