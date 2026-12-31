//! What a person can want of the variables and the tool servers of a machine's agents, how it travels,
//! and which runs it stops.

use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;

use serde_json::json;

use super::*;
use crate::run::RunKey;
use crate::run::commands::{RunsInTheWay, StandingPart, WantedRow, WhyInTheWay};
use crate::run::setup::RunRole;
use crate::testing::on_the_wire;

#[test]
fn an_agent_is_given_no_variable_by_which_yw_git_the_shell_or_the_loader_is_steered() {
    use ToolsFault::{Character, Empty, Reserved};
    for (name, why) in [
        ("", Empty),
        ("1_LEVEL", Character),
        ("YW_RUN", Reserved),
        ("DIBS_RUN", Reserved),
        ("GIT_SSH_COMMAND", Reserved),
        ("SSH_ASKPASS", Reserved),
        ("LD_PRELOAD", Reserved),
        ("DYLD_INSERT_LIBRARIES", Reserved),
        ("BASH_ENV", Reserved),
        ("ENV", Reserved),
        ("HOME", Reserved),
        ("PATH", Reserved),
        ("USER", Reserved),
        ("LOGNAME", Reserved),
        ("SHELL", Reserved),
        ("TMPDIR", Reserved),
        ("TERM", Reserved),
        ("LANG", Reserved),
        ("LC_ALL", Reserved),
        ("LC_CTYPE", Reserved),
        ("XDG_CONFIG_HOME", Reserved),
        ("XDG_STATE_HOME", Reserved),
        ("XDG_CACHE_HOME", Reserved),
        ("XDG_DATA_HOME", Reserved),
        ("XDG_RUNTIME_DIR", Reserved),
        // In small letters: one that is named whole, and one that is named by how it begins.
        ("path", Reserved),
        ("Git_dir", Reserved),
    ] {
        assert_eq!(AgentVariable::parse(name), Err(why), "{name}");
    }
    // The last two begin like a reserved name, and like a reserved beginning without its end.
    for name in ["LOG_LEVEL", "ENVIRONMENT", "GITHOOKS"] {
        assert_eq!(AgentVariable::parse(name).unwrap().as_str(), name);
    }
}

fn agent(profile: Option<&str>, role: RunRole) -> AgentPlace {
    let profile = profile.map(|name| name.parse().unwrap());
    AgentPlace { profile, role }
}

fn program(command: &str, arguments: &[&str]) -> ServerIsDraft {
    ServerIsDraft::Program {
        command: command.to_owned(),
        arguments: arguments.iter().map(|text| (*text).to_owned()).collect(),
    }
}

fn address(url: &str, headers: &[(&str, &str)]) -> ServerIsDraft {
    let headers = headers.iter().map(|(name, variable)| HeaderDraft {
        name: (*name).to_owned(),
        variable: (*variable).to_owned(),
    });
    ServerIsDraft::Address {
        url: url.to_owned(),
        headers: headers.collect(),
    }
}

fn server(was: Option<usize>, name: &str, is: ServerIsDraft) -> ServerDraft {
    let name = name.to_owned();
    ServerDraft { was, name, is }
}

fn variable(was: Option<usize>, name: &str, value: &str) -> VariableDraft {
    VariableDraft {
        was,
        name: name.to_owned(),
        value: value.to_owned().into(),
    }
}

fn servers(servers: Vec<ServerDraft>) -> ToolsDraft {
    ToolsDraft {
        servers: Some(servers),
        agents: vec![],
    }
}

/// A server below one that holds together.
fn second(name: &str, is: ServerIsDraft) -> ToolsDraft {
    servers(vec![
        server(Some(0), "tracker", program("./bin/tracker-tools", &[])),
        server(None, name, is),
    ])
}

/// The second server is this program.
fn runs(command: &str, arguments: &[&str]) -> ToolsDraft {
    second("docs", program(command, arguments))
}

/// The second server is at this address.
fn at(url: &str, headers: &[(&str, &str)]) -> ToolsDraft {
    second("docs", address(url, headers))
}

/// An agent below one that stays as it is, on a machine with the server `tracker`.
fn with_agent(agent: AgentToolsDraft) -> ToolsDraft {
    let usual = AgentToolsDraft {
        agent: self::agent(None, RunRole::Implementer),
        environment: None,
        servers: None,
    };
    ToolsDraft {
        agents: vec![usual, agent],
        ..servers(vec![server(None, "tracker", program("tracker-tools", &[]))])
    }
}

fn gets(role: RunRole, servers: &[&str]) -> ToolsDraft {
    with_agent(AgentToolsDraft {
        agent: agent(Some("fast"), role),
        environment: None,
        servers: Some(servers.iter().map(|name| (*name).to_owned()).collect()),
    })
}

fn sees(variables: Vec<VariableDraft>) -> ToolsDraft {
    with_agent(AgentToolsDraft {
        agent: agent(Some("fast"), RunRole::Reviewer),
        environment: Some(variables),
        servers: None,
    })
}

fn parsed(draft: &ToolsDraft) -> Result<WantedTools, ToolsFieldRefused> {
    draft.parse(serde_json::to_vec(draft).unwrap().len())
}

/// `count` names, each another one.
fn names(count: usize) -> Vec<String> {
    (0..count).map(|at| format!("n{at}")).collect()
}

/// That each draft is refused for the rule beside it, and where in its second row that is said.
fn are_refused<const N: usize>(
    part: ToolsPart,
    cases: [(ToolsDraft, ToolsField, Option<usize>, ToolsFault); N],
) {
    for (draft, field, item, why) in cases {
        let place = ToolsPlace {
            part,
            row: Some(1),
            field: Some(field),
            item,
        };
        let refused = Err(ToolsFieldRefused { place, why });
        assert_eq!(parsed(&draft), refused, "{draft:?}");
    }
}

#[test]
fn a_server_that_could_not_be_started_as_it_is_typed_is_named_by_its_field() {
    use ToolsFault::{
        Character, Empty, Expands, HomeDirectory, Long, Many, NoAddress, SignIn, Twice,
        TwoUnderscores, Was,
    };
    use ToolsField::{Argument, Command, Header, HeaderVariable, Name, Url};
    let url = "https://tools.example.com/mcp";
    let called = |name: &str| second(name, program("true", &[]));
    let long = "é".repeat(501);
    let headers = names(11);
    let headers: Vec<_> = headers.iter().map(|name| (name.as_str(), "KEY")).collect();
    let mut taken = called("docs");
    taken.servers.as_mut().unwrap()[1].was = Some(0);
    are_refused(
        ToolsPart::Servers,
        [
            (called(""), Name, None, Empty),
            (called("the docs"), Name, None, Character),
            (called(&"a".repeat(41)), Name, None, Long),
            (called("my__docs"), Name, None, TwoUnderscores),
            (called("docs_"), Name, None, Character),
            (called("tracker"), Name, None, Twice),
            (taken, ToolsField::Was, None, Was),
            (runs(" ", &[]), Command, None, Empty),
            (runs(&long, &[]), Command, None, Long),
            (runs("docs\ntools", &[]), Command, None, Character),
            (runs("${HOME}/docs", &[]), Command, None, Expands),
            (runs("~/docs", &[]), Command, None, HomeDirectory),
            (runs("docs", &["", &long]), Argument, Some(1), Long),
            (runs("docs", &["", "a\nb"]), Argument, Some(1), Character),
            (runs("docs", &["", "${KEY}"]), Argument, Some(1), Expands),
            (runs("docs", &["-v"; 21]), Argument, None, Many),
            (at("", &[]), Url, None, Empty),
            (at("ftp://example.com", &[]), Url, None, NoAddress),
            (at("example.com/mcp", &[]), Url, None, NoAddress),
            (at("https:///mcp", &[]), Url, None, NoAddress),
            (at("https://:443/mcp", &[]), Url, None, NoAddress),
            (at("https://alice@example.com", &[]), Url, None, SignIn),
            (at("https://example.com/a b", &[]), Url, None, Character),
            // A program that reads a backslash as a slash finds a password behind this one.
            (at(r"https://\/a:b@example.com", &[]), Url, None, Character),
            (at("https://example.com/${KEY}", &[]), Url, None, Expands),
            (at(&format!("{url}?{long}"), &[]), Url, None, Long),
            (at(url, &[("", "KEY")]), Header, Some(0), Empty),
            (at(url, &[("X Key", "KEY")]), Header, Some(0), Character),
            (
                at(url, &[(&"x".repeat(1001), "KEY")]),
                Header,
                Some(0),
                Long,
            ),
            (
                at(url, &[("X-Key", "KEY"), ("x-key", "KEY")]),
                Header,
                Some(1),
                Twice,
            ),
            (
                at(url, &[("X-Key", "KEY"), ("X-Other", "Bearer x")]),
                HeaderVariable,
                Some(1),
                Character,
            ),
            (at(url, &headers), Header, None, Many),
        ],
    );
}

#[test]
fn what_an_agent_cannot_be_given_is_named_by_its_field() {
    use ToolsFault::{Character, Long, Many, NoServer, NotForReviewer, Reserved, Twice, Was};
    use ToolsField::{Server, Value, Variable};
    let level = || variable(None, "LOG_LEVEL", "debug");
    let too_many = names(31);
    let too_many = too_many.iter().map(|name| variable(None, name, ""));
    are_refused(
        ToolsPart::Agents,
        [
            (
                sees(vec![level(), variable(None, "PATH", "")]),
                Variable,
                Some(1),
                Reserved,
            ),
            (sees(vec![level(), level()]), Variable, Some(1), Twice),
            (sees(too_many.collect()), Variable, None, Many),
            (
                sees(vec![variable(None, "LOG_LEVEL", "a\nb")]),
                Value,
                Some(0),
                Character,
            ),
            (
                sees(vec![variable(None, "LOG_LEVEL", &"a".repeat(4001))]),
                Value,
                Some(0),
                Long,
            ),
            (
                sees(vec![
                    variable(Some(0), "LOG_LEVEL", ""),
                    variable(Some(0), "REGION", ""),
                ]),
                ToolsField::Was,
                Some(1),
                Was,
            ),
            (
                gets(RunRole::Implementer, &["tracker", "docs"]),
                Server,
                Some(1),
                NoServer,
            ),
            (
                gets(RunRole::Implementer, &["tracker", "tracker"]),
                Server,
                Some(1),
                Twice,
            ),
            (
                gets(RunRole::Reviewer, &["tracker"]),
                Server,
                None,
                NotForReviewer,
            ),
        ],
    );
}

#[test]
fn a_list_that_cannot_stand_as_a_whole_is_refused_as_one() {
    let refused = |draft: &ToolsDraft| parsed(draft).unwrap_err();
    let place = |part, row| ToolsPlace {
        part,
        row,
        field: None,
        item: None,
    };
    let many = names(11);
    let many = many
        .iter()
        .map(|name| server(None, name, program("true", &[])));
    let many = refused(&servers(many.collect()));
    assert_eq!(many.place, place(ToolsPart::Servers, None));
    assert_eq!(many.why, ToolsFault::Many);

    let mut twice = gets(RunRole::Implementer, &[]);
    twice.agents[1].agent = twice.agents[0].agent.clone();
    let twice = refused(&twice);
    assert_eq!(twice.place, place(ToolsPart::Agents, Some(1)));
    assert_eq!(twice.why, ToolsFault::Twice);

    let small = servers(vec![]);
    assert!(small.parse(64 * 1024).is_ok());
    let large = small.parse(64 * 1024 + 1).unwrap_err();
    assert_eq!(large.place, place(ToolsPart::Form, None));
    assert_eq!(large.why, ToolsFault::Large);
}

#[test]
fn what_reaches_the_bounds_and_no_further_is_wanted_as_it_was_typed() {
    let name = "a".repeat(40);
    let long = "a".repeat(1000);
    let value = "é".repeat(2000);
    let arguments = vec![long.as_str(); 20];
    let headers = names(10);
    let headers: Vec<_> = headers.iter().map(|name| (name.as_str(), "KEY")).collect();
    let mut draft = servers(vec![
        server(Some(1), &name, program(&long, &arguments)),
        server(None, "docs", address("HTTP://[::1]:8080", &headers)),
    ]);
    draft.agents = vec![AgentToolsDraft {
        agent: agent(Some("fast"), RunRole::Implementer),
        environment: Some(vec![
            variable(Some(2), "LOG_LEVEL", &value),
            variable(None, "REGION", ""),
        ]),
        servers: Some(vec!["docs".to_owned()]),
    }];
    let wanted = parsed(&draft).unwrap();

    let [first, second] = wanted.servers().unwrap() else {
        panic!("{wanted:?}");
    };
    assert_eq!((first.was, first.is.name.as_str()), (Some(1), &*name));
    let ServerIs::Program(program) = &first.is.is else {
        panic!("{first:?}");
    };
    assert_eq!(
        (program.command(), program.arguments()),
        (&*long, &*vec![long.clone(); 20])
    );
    let ServerIs::Address(address) = &second.is.is else {
        panic!("{second:?}");
    };
    assert_eq!((second.was, address.url()), (None, "HTTP://[::1]:8080"));
    let told = address.headers().iter();
    let told: Vec<_> = told
        .map(|header| (header.name(), header.variable().as_str()))
        .collect();
    assert_eq!(told, headers);

    let [agent] = wanted.agents() else {
        panic!("{wanted:?}");
    };
    assert_eq!(agent.agent, draft.agents[0].agent);
    let row = |was, name: &str, value: &str| WantedRow {
        was,
        is: WantedVariable {
            name: name.parse().unwrap(),
            value: VariableValue::parse(value).unwrap(),
        },
    };
    let variables = [row(Some(2), "LOG_LEVEL", &value), row(None, "REGION", "")];
    assert_eq!(agent.environment.as_deref(), Some(&variables[..]));
    assert_eq!(agent.servers, Some(vec!["docs".parse().unwrap()]));

    // Whether the server is there is not known where the list stays as the file has it.
    draft.servers = None;
    let wanted = parsed(&draft).unwrap();
    assert_eq!(wanted.servers(), None);
    assert_eq!(wanted.agents()[0].servers.as_ref().unwrap().len(), 1);
}

#[test]
fn what_a_file_says_beyond_the_bounds_of_the_form_is_no_fault_of_the_file() {
    let value = VariableValue::parse(&"a".repeat(4001)).unwrap();
    let shown = ShownVariables::parse(vec![("LOG_LEVEL".parse().unwrap(), value)]);
    assert_eq!(shown.unwrap_err().why, ToolsFault::Long);
    let program = ServerProgram::parse("tracker-tools".to_owned(), vec![String::new(); 21]);
    let server = ToolServer {
        name: "tracker".parse().unwrap(),
        is: ServerIs::Program(program.unwrap()),
    };
    let shown = ToolServers::parse(vec![server]);
    assert_eq!(shown.unwrap_err().why, ToolsFault::Many);
}

#[test]
fn a_value_is_in_nothing_that_is_logged() {
    let secret = "a-very-long-word";
    let draft = sees(vec![variable(None, "API_KEY", secret)]);
    let wanted = parsed(&draft).unwrap();
    let ask = ToolsWant::Change {
        key: "change-1".parse().unwrap(),
        seen: DIGEST.parse().unwrap(),
        wanted: Box::new(draft),
        despite: BTreeSet::new(),
    };
    for logged in [format!("{ask:?}"), format!("{wanted:?}")] {
        assert!(logged.contains("API_KEY"), "{logged}");
        assert!(!logged.contains(secret), "{logged}");
    }
}

const DIGEST: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[test]
fn an_ask_names_every_list_also_one_that_stays_as_it_is() {
    let mut draft = servers(vec![
        server(Some(0), "tracker", program("./bin/tracker-tools", &["-v"])),
        server(
            None,
            "docs",
            address(
                "https://tools.example.com/mcp",
                &[("Authorization", "DOCS_AUTHORIZATION")],
            ),
        ),
    ]);
    draft.agents = vec![
        AgentToolsDraft {
            agent: agent(None, RunRole::Implementer),
            environment: Some(vec![variable(Some(0), "LOG_LEVEL", "debug")]),
            servers: Some(vec!["tracker".to_owned()]),
        },
        AgentToolsDraft {
            agent: agent(Some("fast"), RunRole::Reviewer),
            environment: Some(vec![]),
            servers: None,
        },
    ];
    let change = ToolsWant::Change {
        key: "change-1".parse().unwrap(),
        seen: DIGEST.parse().unwrap(),
        wanted: Box::new(draft),
        despite: BTreeSet::from(["r-1".parse().unwrap()]),
    };
    let told = json!({
        "want": "change",
        "key": "change-1",
        "seen": DIGEST,
        "wanted": {
            "servers": [
                {
                    "was": 0,
                    "name": "tracker",
                    "is": { "program": {
                        "command": "./bin/tracker-tools", "arguments": ["-v"],
                    } },
                },
                {
                    "was": null,
                    "name": "docs",
                    "is": { "address": {
                        "url": "https://tools.example.com/mcp",
                        "headers": [
                            { "name": "Authorization", "variable": "DOCS_AUTHORIZATION" },
                        ],
                    } },
                },
            ],
            "agents": [
                {
                    "agent": { "role": "implementer" },
                    "environment": [{ "was": 0, "name": "LOG_LEVEL", "value": "debug" }],
                    "servers": ["tracker"],
                },
                {
                    "agent": { "profile": "fast", "role": "reviewer" },
                    "environment": [],
                    "servers": null,
                },
            ],
        },
        "despite": ["r-1"],
    });
    assert_eq!(on_the_wire(&change), told);

    // A page that knows fewer lists would take the others out of the file.
    for (place, list) in [
        ("/wanted", "servers"),
        ("/wanted", "agents"),
        ("/wanted/agents/0", "environment"),
        ("/wanted/agents/1", "servers"),
    ] {
        let mut less = told.clone();
        let fields = less.pointer_mut(place).unwrap().as_object_mut().unwrap();
        fields.remove(list).unwrap();
        let read = serde_json::from_value::<ToolsWant>(less);
        assert!(read.is_err(), "{place} without {list}");
    }
    for place in [
        "/wanted",
        "/wanted/servers/0",
        "/wanted/servers/0/is/program",
        "/wanted/servers/1/is/address",
        "/wanted/servers/1/is/address/headers/0",
        "/wanted/agents/0",
        "/wanted/agents/0/agent",
        "/wanted/agents/0/environment/0",
    ] {
        let mut more = told.clone();
        more.pointer_mut(place).unwrap()["views"] = json!([]);
        let read = serde_json::from_value::<ToolsWant>(more);
        assert!(read.is_err(), "{place}");
    }
}

fn standing() -> StandingTools {
    let program = ServerProgram::parse("./bin/tracker-tools".to_owned(), vec!["-v".to_owned()]);
    let header = ("Authorization".to_owned(), "DOCS_AUTHORIZATION".to_owned());
    let address = ServerAddress::parse("https://tools.example.com/mcp".to_owned(), vec![header]);
    let server = |name: &str, is| ToolServer {
        name: name.parse().unwrap(),
        is,
    };
    let servers = vec![
        server("tracker", ServerIs::Program(program.unwrap())),
        server("docs", ServerIs::Address(address.unwrap())),
    ];
    let level = VariableValue::parse("debug").unwrap();
    let variables = vec![("LOG_LEVEL".parse().unwrap(), level)];
    StandingTools {
        servers: StandingPart::Rows(ToolServers::parse(servers).unwrap()),
        agents: vec![
            StandingAgent {
                agent: agent(None, RunRole::Implementer),
                environment: StandingPart::Rows(ShownVariables::parse(variables).unwrap()),
                servers: Some(vec!["tracker".parse().unwrap()]),
                takes_no_variables: None,
                takes_no_servers: None,
            },
            StandingAgent {
                agent: agent(Some("fast"), RunRole::Implementer),
                environment: StandingPart::InFile,
                servers: Some(vec![]),
                takes_no_variables: Some("Agent One".parse().unwrap()),
                takes_no_servers: Some("Agent One".parse().unwrap()),
            },
            StandingAgent {
                agent: agent(None, RunRole::Reviewer),
                environment: StandingPart::Rows(ShownVariables::default()),
                servers: None,
                takes_no_variables: None,
                takes_no_servers: None,
            },
        ],
        digest: DIGEST.parse().unwrap(),
        made: vec!["change-1".parse().unwrap()],
    }
}

#[test]
fn an_answer_says_what_each_agent_is_given_and_which_program_does_not_take_it() {
    let told = json!({
        "servers": { "rows": [
            {
                "name": "tracker",
                "is": { "program": { "command": "./bin/tracker-tools", "arguments": ["-v"] } },
            },
            {
                "name": "docs",
                "is": { "address": {
                    "url": "https://tools.example.com/mcp",
                    "headers": [{ "name": "Authorization", "variable": "DOCS_AUTHORIZATION" }],
                } },
            },
        ] },
        "agents": [
            {
                "agent": { "role": "implementer" },
                "environment": { "rows": [{ "name": "LOG_LEVEL", "value": "debug" }] },
                "servers": ["tracker"],
            },
            {
                "agent": { "profile": "fast", "role": "implementer" },
                "environment": "in_file",
                "servers": [],
                "takes_no_variables": "Agent One",
                "takes_no_servers": "Agent One",
            },
            {
                "agent": { "role": "reviewer" },
                "environment": { "rows": [] },
                "servers": null,
            },
        ],
        "digest": DIGEST,
        "made": ["change-1"],
    });
    let stands = ToolsAnswer::Stands(Box::new(standing()));
    assert_eq!(on_the_wire(&stands), json!({ "stands": told }));
    let changed = ToolsRefusal::Changed(Box::new(standing()));
    assert_eq!(on_the_wire(&changed), json!({ "changed": told }));
}

#[test]
fn an_answer_that_shows_nothing_says_why() {
    use ToolsAnswer::{Closed, Refused};
    for (closed, told) in [
        (ToolsClosed::NoFile, "no_file"),
        (ToolsClosed::Unusable, "unusable"),
    ] {
        assert_eq!(on_the_wire(&Closed(closed)), json!({ "closed": told }));
    }
    let empty = runs("docs", &["${KEY}"]);
    let field = parsed(&empty).unwrap_err();
    let place = json!({ "part": "servers", "row": 1, "field": "argument", "item": 0 });
    let form = servers(vec![]).parse(usize::MAX).unwrap_err();
    for (refusal, told) in [
        (ToolsRefusal::Linked, json!("linked")),
        (ToolsRefusal::NotWritten, json!("not_written")),
        (
            ToolsRefusal::Field(field),
            json!({ "field": { "place": place, "why": "expands" } }),
        ),
        (
            ToolsRefusal::Field(form),
            json!({ "field": { "place": { "part": "form" }, "why": "large" } }),
        ),
        (
            ToolsRefusal::RunsAtWork(removed(&["r-1"], &[]).unwrap_err()),
            json!({ "runs_at_work": { "runs": [{ "run": "r-1", "why": "holds_variable" }] } }),
        ),
        (
            ToolsRefusal::RunsAtWork(moved().unwrap_err()),
            json!({ "runs_at_work": { "runs": [{ "run": "r-1", "why": "holds_server" }] } }),
        ),
    ] {
        assert_eq!(on_the_wire(&Refused(refusal)), json!({ "refused": told }));
    }
}

/// A page has words for each of them.
#[test]
fn every_rule_and_every_field_has_a_name_of_its_own() {
    for (why, name) in [
        (ToolsFault::Empty, "empty"),
        (ToolsFault::Long, "long"),
        (ToolsFault::Character, "character"),
        (ToolsFault::Twice, "twice"),
        (ToolsFault::Many, "many"),
        (ToolsFault::Large, "large"),
        (ToolsFault::Reserved, "reserved"),
        (ToolsFault::TwoUnderscores, "two_underscores"),
        (ToolsFault::Expands, "expands"),
        (ToolsFault::HomeDirectory, "home_directory"),
        (ToolsFault::NoAddress, "no_address"),
        (ToolsFault::SignIn, "sign_in"),
        (ToolsFault::NoServer, "no_server"),
        (ToolsFault::NotForReviewer, "not_for_reviewer"),
        (ToolsFault::NotTaken, "not_taken"),
        (ToolsFault::NoAgent, "no_agent"),
        (ToolsFault::Was, "was"),
        (ToolsFault::InFile, "in_file"),
    ] {
        assert_eq!(on_the_wire(&why), json!(name));
    }
    for (field, name) in [
        (ToolsField::Was, "was"),
        (ToolsField::Name, "name"),
        (ToolsField::Command, "command"),
        (ToolsField::Argument, "argument"),
        (ToolsField::Url, "url"),
        (ToolsField::Header, "header"),
        (ToolsField::HeaderVariable, "header_variable"),
        (ToolsField::Variable, "variable"),
        (ToolsField::Value, "value"),
        (ToolsField::Server, "server"),
    ] {
        assert_eq!(on_the_wire(&field), json!(name));
    }
}

/// The variables of the agent that does the work, in the runs of the profile `fast` or of none.
fn held(profile: Option<&str>, names: &[&str]) -> AgentVariables {
    let names = names.iter().map(|name| name.parse().unwrap()).collect();
    BTreeMap::from([(agent(profile, RunRole::Implementer), names)])
}

/// What a run holds whose agents began with these `variables` and this server, when there is one.
fn holds(variables: &AgentVariables, server: Option<&ToolServer>) -> HeldByRun {
    let agents = variables.iter().map(|(agent, variables)| {
        let held = HeldByAgent {
            variables: variables.clone(),
            servers: server.cloned().into_iter().collect(),
        };
        (agent.clone(), held)
    });
    agents.collect()
}

/// A file with these `variables`, none of them empty, and these `servers`.
fn has(variables: AgentVariables, servers: &[ToolServer]) -> FileGives {
    FileGives {
        filled: variables.clone(),
        variables,
        servers: servers.to_vec(),
    }
}

/// The server `name` at `url` that is sent a header with each of these variables.
fn docs(name: &str, url: &str, variables: &[&str]) -> ToolServer {
    let headers = variables.iter().map(|variable| {
        let header = format!("X-{variable}");
        (header, (*variable).to_owned())
    });
    let address = ServerAddress::parse(url.to_owned(), headers.collect());
    ToolServer {
        name: name.parse().unwrap(),
        is: ServerIs::Address(address.unwrap()),
    }
}

fn keys(runs: &[&str]) -> BTreeSet<RunKey> {
    runs.iter().map(|run| run.parse().unwrap()).collect()
}

/// Why the change from `before` to `after` stops a run that holds this, when it does.
fn why(holds: &HeldByRun, before: FileGives, after: FileGives) -> Option<WhyInTheWay> {
    let run: RunKey = "r-1".parse().unwrap();
    let runs = BTreeMap::from([(run.clone(), holds.clone())]);
    let made = GivenChange { before, after }.made_despite(&runs, &BTreeSet::new());
    let stopped = made.err()?;
    assert_eq!(stopped.all().keys().collect::<Vec<_>>(), [&run]);
    stopped.all().get(&run).copied()
}

/// What comes of taking `LOG_LEVEL` from the agent of `fast` beside these `runs`, which hold it, for a
/// person who named the runs `despite`.
fn removed(runs: &[&str], despite: &[&str]) -> Result<BTreeSet<RunKey>, RunsInTheWay> {
    let level = held(Some("fast"), &["LOG_LEVEL"]);
    let change = GivenChange {
        before: has(level.clone(), &[]),
        after: FileGives::default(),
    };
    let runs = keys(runs).into_iter();
    let runs = runs.map(|run| (run, holds(&level, None)));
    change.made_despite(&runs.collect(), &keys(despite))
}

/// What comes of moving the server that the run `r-1` sends a header to another address.
fn moved() -> Result<BTreeSet<RunKey>, RunsInTheWay> {
    let began = docs("docs", "https://tools.example.com/mcp", &["KEY"]);
    let now = docs("docs", "https://other.example.com/mcp", &["KEY"]);
    let key = held(None, &["KEY"]);
    let change = GivenChange {
        before: has(key.clone(), from_ref(&began)),
        after: has(key.clone(), &[now]),
    };
    let runs = BTreeMap::from([("r-1".parse().unwrap(), holds(&key, Some(&began)))]);
    change.made_despite(&runs, &BTreeSet::new())
}

#[test]
fn a_change_stands_in_the_way_of_a_run_whose_agent_loses_a_variable_that_it_began_with() {
    let fast = Some("fast");
    // What the run holds, what the file says before the change and after it, and whether that stops the run.
    for (began, before, after, is_in_the_way) in [
        (
            held(fast, &["A"]),
            held(fast, &["A", "B"]),
            held(fast, &["B"]),
            true,
        ),
        (
            held(fast, &["A"]),
            held(fast, &["A"]),
            BTreeMap::new(),
            true,
        ),
        (
            held(fast, &["A"]),
            held(fast, &["A"]),
            held(fast, &["A", "B"]),
            false,
        ),
        (
            held(fast, &["A"]),
            held(fast, &["A", "B"]),
            held(fast, &["A"]),
            false,
        ),
        // The agent of the same role in the runs of no profile is another one.
        (
            held(None, &["A"]),
            held(fast, &["A"]),
            BTreeMap::new(),
            false,
        ),
        // It was gone before.
        (
            held(fast, &["A"]),
            held(fast, &["B"]),
            held(fast, &[]),
            false,
        ),
    ] {
        let case = format!("{before:?} {after:?}");
        let stopped = why(&holds(&began, None), has(before, &[]), has(after, &[]));
        let expected = is_in_the_way.then_some(WhyInTheWay::HoldsVariable);
        assert_eq!(stopped, expected, "{case}");
    }
}

#[test]
fn a_change_that_empties_a_variable_stops_the_run_that_sends_it_in_a_header_and_no_other() {
    let names = || held(None, &["KEY", "LEVEL"]);
    let server = docs("docs", "https://tools.example.com/mcp", &["KEY"]);
    let file = |filled: &[&str]| FileGives {
        variables: names(),
        filled: held(None, filled),
        servers: vec![server.clone()],
    };
    let sends = holds(&names(), Some(&server));
    // What the run holds, which variables are not empty before the change and after it, and whether it stops
    // the run.
    for (began, before, after, is_in_the_way) in [
        (&sends, &["KEY", "LEVEL"][..], &["LEVEL"][..], true),
        (&sends, &["KEY", "LEVEL"], &["KEY"], false),
        (&sends, &["LEVEL"], &["LEVEL"], false),
        (&holds(&names(), None), &["KEY", "LEVEL"], &["LEVEL"], false),
    ] {
        let stopped = why(began, file(before), file(after));
        let expected = is_in_the_way.then_some(WhyInTheWay::HoldsVariable);
        assert_eq!(stopped, expected, "{before:?} {after:?}");
    }
}

#[test]
fn a_change_stops_a_run_when_the_file_no_longer_has_the_address_that_the_run_sends_a_header() {
    use WhyInTheWay::{HoldsServer, HoldsVariable};
    const URL: &str = "https://tools.example.com/mcp";
    const OTHER: &str = "https://other.example.com/mcp";
    let docs_at = |url, variables: &[&str]| docs("docs", url, variables);
    let began = docs_at(URL, &["KEY"]);
    let tracker = ServerProgram::parse("./bin/tracker-tools".to_owned(), vec![]).unwrap();
    let tracker = ToolServer {
        name: "tracker".parse().unwrap(),
        is: ServerIs::Program(tracker),
    };
    let key = held(None, &["KEY"]);
    // The server of the run, those of the file before the change and after it, and why it stops the run.
    for (server, before, after, expected) in [
        (
            &began,
            &began,
            vec![docs_at(OTHER, &["KEY"])],
            Some(HoldsServer),
        ),
        (
            &began,
            &began,
            vec![docs_at(URL, &["ID", "KEY"])],
            Some(HoldsServer),
        ),
        (&began, &began, vec![], Some(HoldsServer)),
        (&began, &began, vec![docs("manual", URL, &["KEY"])], None),
        // It was at another address before, and the change does not bring it back.
        (&began, &docs_at(OTHER, &["KEY"]), vec![], None),
        // Nothing is sent to it.
        (&docs_at(URL, &[]), &docs_at(URL, &[]), vec![], None),
        (&tracker, &tracker, vec![], None),
    ] {
        let run = holds(&key, Some(server));
        let before = has(key.clone(), from_ref(before));
        let stopped = why(&run, before, has(key.clone(), &after));
        assert_eq!(stopped, expected, "{server:?} {after:?}");
    }
    // Of two reasons the variable is told, as nothing goes on without it wherever the server is.
    let run = holds(&key, Some(&began));
    let both = why(&run, has(key, &[began]), FileGives::default());
    assert_eq!(both, Some(HoldsVariable));
}

#[test]
fn a_variable_is_taken_away_all_the_same_when_every_run_that_holds_it_was_named() {
    let runs = ["r-1", "r-2"];
    assert_eq!(removed(&runs, &["r-1"]).unwrap_err().all().len(), 2);
    assert_eq!(removed(&runs, &runs), Ok(keys(&runs)));
}

/// The runs that a change is in the way of, with why each is. The change takes `LOG_LEVEL` from the agent of
/// `fast` when it is `taking` it, and gives the file its first key of all this when it `begins`.
fn stopped(taking: bool, begins: bool, despite: &[&str]) -> Result<BTreeSet<RunKey>, RunsInTheWay> {
    let level = held(Some("fast"), &["LOG_LEVEL"]);
    let gives = has(level.clone(), &[]);
    let change = ToolsChange {
        given: GivenChange {
            before: gives.clone(),
            after: if taking { FileGives::default() } else { gives },
        },
        has_first_key: begins,
    };
    let holding = keys(&["r-1", "r-2"]).into_iter();
    let runs = UnfinishedAgents {
        holding: holding.map(|run| (run, holds(&level, None))).collect(),
        // Nothing written of the last one says what its agents were given.
        led_by_an_older_yw: keys(&["r-2", "r-3"]),
    };
    change.made_despite(&runs, &keys(despite))
}

#[test]
fn the_first_key_of_a_file_stands_in_the_way_of_a_run_whose_yw_reads_no_file_with_it() {
    use WhyInTheWay::{HoldsVariable, LedByAnOlderYw};
    let why = |taking, begins| match stopped(taking, begins, &[]) {
        Ok(_) => vec![],
        Err(runs) => {
            let runs = runs.all().iter();
            runs.map(|(run, why)| (run.to_string(), *why)).collect()
        }
    };
    let named = |runs: &[(&str, WhyInTheWay)]| {
        let runs = runs.iter().map(|(run, why)| ((*run).to_owned(), *why));
        runs.collect::<Vec<_>>()
    };
    for (taking, begins, runs) in [
        (
            false,
            true,
            &[("r-2", LedByAnOlderYw), ("r-3", LedByAnOlderYw)][..],
        ),
        (
            true,
            false,
            &[("r-1", HoldsVariable), ("r-2", HoldsVariable)],
        ),
        // It does not read the file at all, so that is what is said of it.
        (
            true,
            true,
            &[
                ("r-1", HoldsVariable),
                ("r-2", LedByAnOlderYw),
                ("r-3", LedByAnOlderYw),
            ],
        ),
        (false, false, &[]),
    ] {
        assert_eq!(why(taking, begins), named(runs), "{taking} {begins}");
    }
    let all = ["r-1", "r-2", "r-3"];
    assert_eq!(stopped(true, true, &all), Ok(keys(&all)));
}
