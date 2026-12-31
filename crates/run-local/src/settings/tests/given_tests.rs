use yw_domain::run::setup::RunRole;
use yw_domain::run::tools::{
    AgentPlace, AgentVariable, AgentVariables, ServerAddress, ServerIs, ServerProgram, ToolServer,
    ToolServerName, bounds,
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

/// What a run holds is asked by its profile and the role, whichever table the agent is named in.
#[test]
fn every_role_of_a_run_has_its_variables_by_name_also_one_that_its_profile_leaves() {
    let file = RunFile::parse(&format!(
        "[run.implementer_profile]\nenvironment = {{ LOG_LEVEL = \"debug\" }}\n[run.profiles.night.implementer_profile]\nenvironment = {{ REGION = \"eu\" }}\n[run.profiles.second]\nreviewer = \"beta\"\n{CHECK}"
    ))
    .unwrap();
    let of = |profile: Option<&str>, role, names: &[&str]| {
        let profile = profile.map(|name| name.parse().unwrap());
        let names = names.iter().map(|name| name.parse().unwrap()).collect();
        (AgentPlace { profile, role }, names)
    };
    let expected = AgentVariables::from([
        of(None, RunRole::Implementer, &["LOG_LEVEL"]),
        of(None, RunRole::Reviewer, &[]),
        of(Some("night"), RunRole::Implementer, &["REGION"]),
        of(Some("night"), RunRole::Reviewer, &[]),
        of(Some("second"), RunRole::Implementer, &["LOG_LEVEL"]),
        of(Some("second"), RunRole::Reviewer, &[]),
    ]);
    assert_eq!(file.variables(), expected);
}

#[test]
fn a_run_holds_the_variables_of_the_agents_that_work_in_it() {
    let file = RunFile::parse(&format!(
        "[run.reviewer_profile]\nenvironment = {{ LOG_LEVEL = \"debug\" }}\n[run.profiles.night.implementer_profile]\nenvironment = {{ REGION = \"eu\" }}\n{CHECK}"
    ))
    .unwrap();
    let night: ProfileName = "night".parse().unwrap();
    let settings = file.with(&night).unwrap();
    let held = |is_reviewed: bool| {
        let held = settings.variables(is_reviewed).into_iter();
        held.filter(|(_, names)| !names.is_empty())
            .map(|(agent, names)| (agent.profile, agent.role, names.len()))
            .collect::<Vec<_>>()
    };
    let does = (Some(night.clone()), RunRole::Implementer, 1);
    let reviews = (Some(night), RunRole::Reviewer, 1);
    assert_eq!(held(true), [does.clone(), reviews]);
    assert_eq!(held(false), [does]);
}

#[test]
fn a_file_can_have_more_tool_servers_than_a_page_shows() {
    let servers: String = (0..=bounds::MAX_SERVERS)
        .map(|number| format!("[[run.tool_servers]]\nname = \"s{number}\"\ncommand = \"tools\"\n"))
        .collect();
    assert!(RunFile::parse(&format!("{servers}{CHECK}")).is_ok());
}
