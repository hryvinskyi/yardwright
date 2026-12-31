use std::iter;

use serde_json::{Value, json};

use yw_domain::run::pipeline::MachinePipelines;
use yw_domain::run::setup::{OfferedProgram, ProgramId};
use yw_domain::run::tools::{ToolsDraft, bounds};
use yw_run::Takes;

use super::*;
use crate::setup::MachineProgram;
use crate::trees::Remotes;

type Refused = ChangeRefused<ToolsFieldRefused>;

const CHECK: &str = "[[run.checks]]\nname = \"tests\"\ncommand = \"./scripts/check\"\n";

/// A machine with one program that it chooses, and with `delta`, which has to be named and takes neither
/// variables nor tool servers.
fn machine() -> Catalogue {
    let program = |id: &str, name: &str, takes: bool| MachineProgram {
        offered: OfferedProgram {
            id: ProgramId::parse(id).unwrap(),
            name: name.parse().unwrap(),
            efforts: Vec::new(),
            models: Vec::new(),
            is_explicit: !takes,
        },
        takes: Takes {
            environment: takes,
            tool_servers: takes,
        },
        is_installed: true,
    };
    Catalogue {
        programs: vec![
            program("alpha", "Alpha", true),
            program("delta", "Delta", false),
        ],
        pipelines: MachinePipelines::default(),
        remotes: Remotes::new([]),
    }
}

fn read(text: &str) -> ToolsFile {
    ToolsFile::read(text.to_owned(), &machine()).unwrap()
}

/// What becomes of `file` when a person who sees it as it is asks for this.
fn ask(file: &ToolsFile, wanted: &Value) -> Result<ToolsFile, Refused> {
    let draft: ToolsDraft = serde_json::from_value(wanted.clone()).unwrap();
    let wanted = draft.parse(wanted.to_string().len())?;
    file.changed(file.digest(), &wanted, &machine())
}

/// What a page is told of the file.
fn told(file: &ToolsFile) -> Value {
    serde_json::to_value(file.standing(Vec::new())).unwrap()
}

fn program(was: Option<usize>, name: &str, command: &str, arguments: &[&str]) -> Value {
    let is = json!({"program": {"command": command, "arguments": arguments}});
    json!({"was": was, "name": name, "is": is})
}

fn address(was: Option<usize>, name: &str, headers: &[(&str, &str)]) -> Value {
    let headers = headers
        .iter()
        .map(|(name, variable)| json!({"name": name, "variable": variable}));
    let headers: Vec<_> = headers.collect();
    let url = "https://docs.example.com/mcp";
    json!({"was": was, "name": name, "is": {"address": {"url": url, "headers": headers}}})
}

fn variables(rows: &[(Option<usize>, &str, &str)]) -> Value {
    let rows = rows
        .iter()
        .map(|(was, name, value)| json!({"was": was, "name": name, "value": value}));
    rows.collect()
}

/// What the agent that does the work is to have, in the runs with `profile` or with none.
fn agent(profile: Option<&str>, environment: &Value, servers: &Value) -> Value {
    let place = match profile {
        Some(profile) => json!({"profile": profile, "role": "implementer"}),
        None => json!({"role": "implementer"}),
    };
    json!({"agent": place, "environment": environment, "servers": servers})
}

fn agents(agents: &[Value]) -> Value {
    json!({"servers": null, "agents": agents})
}

fn servers(servers: &[Value]) -> Value {
    json!({"servers": servers, "agents": []})
}

/// A file with a comment at everything the form could take it from.
const FILE: &str = "\
# How runs work here.
[run]
base = \"main\" # where work goes
implementer = \"alpha\"

# Where the team keeps its tasks.
[[run.tool_servers]]
name = \"tracker\" # the old one
command = \"./bin/tracker-tools\"
arguments = [
    \"--read-only\", # nothing is written
    \"--quiet\", # nor said
]

# The manuals.
[[run.tool_servers]]
name = \"docs\"
url = \"https://docs.example.com/mcp\"
# Both come from the terminal.
headers = { Accept = \"DOCS_KIND\", Authorization = \"DOCS_KEY\" }

# Its options.
[run.implementer_profile]
model = \"example-1\"
environment = { LOG_LEVEL = \"debug\", REGION = \"eu\" } # for the tools
tool_servers = [\"tracker\"]

# Quick and cheap.
[run.profiles.quick]
implementer = \"alpha\"

[[run.checks]]
name = \"tests\"
command = \"./scripts/check\"

# Nothing below.
";

/// [`FILE`] with each of these texts replaced, which it has once.
fn with(changes: &[(&str, &str)]) -> String {
    let mut text = FILE.to_owned();
    for (was, is) in changes {
        assert_eq!(text.matches(was).count(), 1, "{was}");
        text = text.replace(was, is);
    }
    text
}

#[test]
fn a_page_is_told_the_servers_and_what_every_agent_that_the_file_names_is_given() {
    let file = read(&format!(
        "[run]\nimplementer = \"alpha\"\n\
         [[run.tool_servers]]\nname = \"tracker\"\ncommand = \"./bin/tracker-tools\"\narguments = [\"--quiet\"]\n\
         [[run.tool_servers]]\nname = \"docs\"\nurl = \"https://docs.example.com/mcp\"\nheaders = {{ Authorization = \"DOCS_KEY\" }}\n\
         [run.implementer_profile]\nenvironment = {{ REGION = \"\", LOG_LEVEL = \"debug\" }}\ntool_servers = [\"docs\"]\n\
         [run.profiles.careful.reviewer_profile]\nenvironment = {{ LOG_LEVEL = \"trace\" }}\n\
         [run.profiles.quick]\nimplementer = \"delta\"\n\
         [run.profiles.strange]\nimplementer = \"/srv/alice/agent\"\n{CHECK}"
    ));
    let rows = |rows: Value| json!({"rows": rows});
    let expected = json!({
        "servers": rows(json!([
            {"name": "tracker", "is": {"program": {
                "command": "./bin/tracker-tools", "arguments": ["--quiet"],
            }}},
            {"name": "docs", "is": {"address": {
                "url": "https://docs.example.com/mcp",
                "headers": [{"name": "Authorization", "variable": "DOCS_KEY"}],
            }}},
        ])),
        "agents": [
            {
                "agent": {"role": "implementer"},
                "environment": rows(json!([
                    {"name": "LOG_LEVEL", "value": "debug"}, {"name": "REGION", "value": ""},
                ])),
                "servers": ["docs"],
            },
            {"agent": {"role": "reviewer"}, "environment": rows(json!([])), "servers": null},
            // The implementer of these runs is the usual one, which has its row already.
            {
                "agent": {"profile": "careful", "role": "reviewer"},
                "environment": rows(json!([{"name": "LOG_LEVEL", "value": "trace"}])),
                "servers": null,
            },
            {
                "agent": {"profile": "quick", "role": "implementer"},
                "environment": rows(json!([])), "servers": [],
                "takes_no_variables": "Delta", "takes_no_servers": "Delta",
            },
            // Nobody can say what a program takes that yw does not know.
            {
                "agent": {"profile": "strange", "role": "implementer"},
                "environment": rows(json!([])), "servers": [],
            },
        ],
        "digest": file.digest().to_string(),
        "made": [],
    });
    assert_eq!(told(&file), expected);
}

#[test]
fn the_digest_moves_with_everything_that_agents_are_given_and_with_nothing_else() {
    let digest = |changes: &[(&str, &str)]| read(&with(changes)).digest().clone();
    let is = digest(&[]);
    let as_ever = [("# The manuals.", "# Manuals."), ("example-1", "example-2")];
    assert_eq!(digest(&as_ever), is);
    let beyond = |end: &str| "x".repeat(bounds::MAX_VALUE_BYTES) + end;
    let (long, longer) = (beyond("1"), beyond("2"));
    let long = digest(&[("\"eu\"", &format!("\"{long}\""))]);
    assert_ne!(digest(&[("\"eu\"", &format!("\"{longer}\""))]), long);
    for change in [
        ("\"eu\"", "\"us\""),
        ("REGION", "ZONE"),
        ("\"--quiet\"", "\"--silent\""),
        ("tool_servers = [\"tracker\"]", ""),
    ] {
        assert_ne!(digest(&[change]), is, "{change:?}");
    }
}

/// Settings that give the usual agent these variables, and `more`.
fn holding(values: impl Iterator<Item = String>, more: &str) -> String {
    let values = values
        .enumerate()
        .map(|(at, value)| format!("V{at} = \"{value}\"\n"));
    let values: String = values.collect();
    format!("{more}[run.implementer_profile.environment]\n{values}{CHECK}")
}

#[test]
fn what_is_beyond_the_bounds_of_the_form_is_shown_and_changed_in_the_file_alone() {
    const TRACKER: &str = "[[run.tool_servers]]\nname = \"tracker\"\ncommand = \"./bin/t\"\n";
    let shown = |file: &ToolsFile| {
        let told = told(file);
        let environment = |at: usize| told["agents"][at]["environment"] == "in_file";
        (told["servers"] == "in_file", environment(0), environment(1))
    };
    let name = |at| TRACKER.replace("tracker", &format!("s{at}"));
    let many: String = (0..=bounds::MAX_SERVERS).map(name).collect();
    let many = read(&holding(["debug".to_owned()].into_iter(), &many));
    assert_eq!(shown(&many), (true, false, false));
    let short = iter::repeat_n(String::new(), bounds::MAX_VARIABLES + 1);
    let short = read(&holding(short, TRACKER));
    assert_eq!(shown(&short), (false, true, false));
    // Every value is short enough by itself, and all of them are too much for one answer.
    let full = || "x".repeat(bounds::MAX_VALUE_BYTES);
    let all = iter::repeat_n(full(), bounds::MAX_BYTES / bounds::MAX_VALUE_BYTES + 1);
    let no_servers = read(&holding(all.clone(), ""));
    assert_eq!(shown(&no_servers), (false, true, false));
    let all = read(&holding(all, TRACKER));
    assert_eq!(shown(&all), (true, true, false));

    let value = agents(&[agent(
        None,
        &variables(&[(Some(0), "V0", "")]),
        &Value::Null,
    )]);
    let tracker = program(None, "tracker", "./bin/t", &[]);
    for (file, wanted, place, why) in [
        (&many, servers(&[]), json!({"part": "servers"}), "in_file"),
        (
            &short,
            value,
            json!({"part": "agents", "row": 0, "field": "variable"}),
            "in_file",
        ),
        (&all, servers(&[]), json!({"part": "servers"}), "in_file"),
        // The list is shown as it is empty, and the first server in it would be shown no more.
        (
            &no_servers,
            servers(&[tracker]),
            json!({"part": "form"}),
            "large",
        ),
    ] {
        assert_eq!(refused(file, &wanted), (place, json!(why)));
    }
    // What is shown is changed beside it.
    let other = variables(&[(Some(0), "V0", "trace")]);
    let changed = ask(&many, &agents(&[agent(None, &other, &Value::Null)])).unwrap();
    assert_eq!(
        changed.text(),
        many.text().replace("\"debug\"", "\"trace\"")
    );
}

/// Where a change of `file` is refused, and why.
fn refused(file: &ToolsFile, wanted: &Value) -> (Value, Value) {
    match ask(file, wanted) {
        Err(ChangeRefused::Field(refused)) => {
            let refused = serde_json::to_value(refused).unwrap();
            (refused["place"].clone(), refused["why"].clone())
        }
        other => panic!("{wanted}: {other:?}"),
    }
}

#[test]
fn a_change_reaches_what_it_is_about_and_every_comment_stays_with_its_own() {
    let left = Value::Null;
    let tracker = || {
        program(
            Some(0),
            "tracker",
            "./bin/tracker-tools",
            &["--read-only", "--quiet"],
        )
    };
    let headers = [("Accept", "DOCS_KIND"), ("Authorization", "DOCS_KEY")];
    let docs = || address(Some(1), "docs", &headers);
    let search = program(None, "search", "./bin/search", &[]);
    let quick = variables(&[(None, "LOG_LEVEL", "trace")]);
    for (what, wanted, became) in [
        (
            "a server and a variable for a profile whose agent had no options",
            json!({
                "servers": [tracker(), docs(), search],
                "agents": [agent(Some("quick"), &quick, &json!(["search", "docs"]))],
            }),
            with(&[
                (
                    "# Its options.",
                    "[[run.tool_servers]]\nname = \"search\"\ncommand = \"./bin/search\"\n\n# Its options.",
                ),
                (
                    "[[run.checks]]",
                    "[run.profiles.quick.implementer_profile]\nenvironment = { LOG_LEVEL = \"trace\" }\ntool_servers = [\"search\", \"docs\"]\n\n[[run.checks]]",
                ),
            ]),
        ),
        (
            "one server has another name and one argument less, and its agent keeps it",
            json!({
                "servers": [program(Some(0), "board", "./bin/tracker-tools", &["--quiet"]), docs()],
                "agents": [agent(None, &left, &json!(["docs", "board"]))],
            }),
            with(&[
                ("\"tracker\" #", "\"board\" #"),
                ("    \"--read-only\", # nothing is written\n", ""),
                (
                    "tool_servers = [\"tracker\"]",
                    "tool_servers = [\"docs\", \"board\"]",
                ),
            ]),
        ),
        (
            "the servers change their places, and one gets a header and loses one",
            servers(&[
                address(
                    Some(1),
                    "docs",
                    &[("Authorization", "MANUALS_KEY"), ("X-Team", "TEAM")],
                ),
                tracker(),
            ]),
            {
                let (above, rest) = FILE.split_once("# Where").unwrap();
                let (tracker, rest) = rest.split_once("# The manuals").unwrap();
                let (docs, below) = rest.split_once("# Its options").unwrap();
                let docs = docs.replace(
                    "{ Accept = \"DOCS_KIND\", Authorization = \"DOCS_KEY\" }",
                    "{ Authorization = \"MANUALS_KEY\", X-Team = \"TEAM\" }",
                );
                format!("{above}# The manuals{docs}# Where{tracker}# Its options{below}")
            },
        ),
        (
            "a program becomes an address, and an address a program",
            servers(&[
                address(Some(0), "tracker", &[]),
                program(Some(1), "docs", "./bin/docs", &["serve"]),
            ]),
            {
                let (above, rest) = FILE.split_once("command = \"./bin/tracker").unwrap();
                let (_, rest) = rest.split_once("]\n").unwrap();
                let (between, rest) = rest.split_once("url").unwrap();
                let (_, below) = rest.split_once("}\n").unwrap();
                format!(
                    "{above}url = \"https://docs.example.com/mcp\"\n{between}command = \"./bin/docs\"\narguments = [\"serve\"]\n{below}"
                )
            },
        ),
        (
            "a variable has another name, one another value, and one is new",
            agents(&[agent(
                None,
                &variables(&[
                    (Some(1), "REGION", "us"),
                    (None, "LOG_FORMAT", "json"),
                    (Some(0), "VERBOSITY", "debug"),
                ]),
                &left,
            )]),
            with(&[(
                "{ LOG_LEVEL = \"debug\", REGION = \"eu\" }",
                "{ VERBOSITY = \"debug\", REGION = \"us\", LOG_FORMAT = \"json\" }",
            )]),
        ),
        (
            "a variable takes the name of one that goes",
            agents(&[agent(
                None,
                &variables(&[(Some(1), "LOG_LEVEL", "eu")]),
                &left,
            )]),
            with(&[(
                "{ LOG_LEVEL = \"debug\", REGION = \"eu\" }",
                "{ LOG_LEVEL = \"eu\" }",
            )]),
        ),
        (
            "the agent is given nothing any more, and keeps its other options",
            agents(&[agent(None, &json!([]), &json!([]))]),
            with(&[
                (
                    "environment = { LOG_LEVEL = \"debug\", REGION = \"eu\" } # for the tools\n",
                    "",
                ),
                ("tool_servers = [\"tracker\"]\n", ""),
            ]),
        ),
        (
            "nobody is given a server, and there is none",
            json!({"servers": [], "agents": [agent(None, &left, &json!([]))]}),
            {
                let (above, rest) = FILE.split_once("# Where").unwrap();
                let (_, below) = rest.split_once("# Its options").unwrap();
                format!("{above}# Its options{below}").replace("tool_servers = [\"tracker\"]\n", "")
            },
        ),
        (
            "what stands already",
            servers(&[tracker(), docs()]),
            FILE.to_owned(),
        ),
    ] {
        let changed = ask(&read(FILE), &wanted).unwrap_or_else(|why| panic!("{what}: {why:?}"));
        assert_eq!(changed.text(), became, "{what}");
    }
}

/// The same change in the other ways in which a person can write these tables.
#[test]
fn a_table_stays_written_as_the_person_wrote_it_and_an_agent_stays_that_only_its_options_name() {
    let headed = "\
[[run.tool_servers]]
name = \"docs\"
url = \"https://docs.example.com/mcp\"
# From the terminal.
[run.tool_servers.headers]
Authorization = \"DOCS_KEY\" # of the team

[[run.tool_servers]]
name = \"tracker\"
command = \"./bin/tracker-tools\"
";
    let sparse = "\
[[run.tool_servers]]
name = \"docs\"
url = \"https://docs.example.com/mcp\"
headers = {} # public, needs none

[[run.tool_servers]]
name = \"mail\"
command = \"./bin/mail-tools\"
arguments = [] # it needs none

[[run.tool_servers]]
name = \"search\"
command = \"./bin/search\"
arguments = [\"serve\" , \"--quiet\" ]

[[run.tool_servers]]
name = \"tracker\"
command = \"./bin/tracker-tools\"
arguments = [\"--quiet\" , \"--all\" ]

[[run.tool_servers]]
name = \"status\"
url = \"https://docs.example.com/mcp\"
headers = {} # open to all
";
    let docs = |was| address(was, "docs", &[("Authorization", "DOCS_KEY")]);
    let tracker = |was| program(was, "tracker", "./bin/tracker-tools", &[]);
    let (first, second) = headed.split_once("\n[[").unwrap();
    let quick = |rows: &[_]| agents(&[agent(Some("quick"), &variables(rows), &Value::Null)]);
    let mut wanted_quick = quick(&[]);
    wanted_quick["agents"][0]["servers"] = json!([]);
    for (says, wanted, became) in [
        // What stands under a header of its own goes where its server goes, and with it.
        (
            headed.to_owned(),
            servers(&[tracker(Some(1)), docs(Some(0))]),
            format!("[[{second}\n{first}"),
        ),
        (
            headed.to_owned(),
            servers(&[tracker(Some(1))]),
            format!("[[{second}"),
        ),
        (
            first.to_owned(),
            servers(&[docs(Some(0)), tracker(None)]),
            headed.to_owned(),
        ),
        (
            "[run.profiles.quick.implementer_profile.environment]\n# How much is said.\nLOG_LEVEL = \"debug\" # all of it\n# Where.\nREGION = \"eu\"\n".to_owned(),
            quick(&[(None, "LOG_FORMAT", "json"), (Some(0), "LOG_LEVEL", "trace")]),
            "[run.profiles.quick.implementer_profile.environment]\n# How much is said.\nLOG_LEVEL = \"trace\" # all of it\nLOG_FORMAT = \"json\"\n".to_owned(),
        ),
        (
            "[run.profiles.quick]\nimplementer_profile.environment.LOG_LEVEL = \"debug\"\n".to_owned(),
            quick(&[(Some(0), "LOG_LEVEL", "trace"), (None, "REGION", "eu")]),
            "[run.profiles.quick]\nimplementer_profile.environment.LOG_LEVEL = \"trace\"\nimplementer_profile.environment.REGION = \"eu\"\n".to_owned(),
        ),
        (
            "[run.profiles.quick.implementer_profile]\nenvironment = {\n    LOG_LEVEL = \"debug\", # all of it\n}\n".to_owned(),
            quick(&[(Some(0), "LOG_LEVEL", "debug"), (None, "REGION", "eu")]),
            "[run.profiles.quick.implementer_profile]\nenvironment = {\n    LOG_LEVEL = \"debug\", # all of it\n    REGION = \"eu\",\n}\n".to_owned(),
        ),
        (
            "tool_servers = [\n    { name = \"tracker\", command = \"./bin/tracker-tools\", arguments = [\"--quiet\"] }, # the old one\n]\n".to_owned(),
            servers(&[docs(None), tracker(Some(0))]),
            "tool_servers = [\n    { name = \"docs\", url = \"https://docs.example.com/mcp\", headers = { Authorization = \"DOCS_KEY\" } },\n    { name = \"tracker\", command = \"./bin/tracker-tools\" }, # the old one\n]\n".to_owned(),
        ),
        // Of two servers one word each is another, and what says nothing or is spaced oddly stays.
        (
            sparse.to_owned(),
            servers(&[
                address(Some(0), "docs", &[]),
                program(Some(1), "mail", "./bin/mail-tools", &[]),
                program(Some(2), "search", "./bin/search", &["serve", "--quiet"]),
                program(Some(3), "tracker", "./bin/other-tools", &["--quiet", "--all"]),
                address(Some(4), "health", &[]),
            ]),
            sparse
                .replace("./bin/tracker-tools", "./bin/other-tools")
                .replace("status", "health"),
        ),
        // The profile gives the role an agent of which nothing is named, and not the usual one.
        (
            "[run.profiles.quick.implementer_profile]\nenvironment = { LOG_LEVEL = \"debug\" }\n".to_owned(),
            wanted_quick.clone(),
            "[run.profiles.quick.implementer_profile]\n".to_owned(),
        ),
        (
            "[run.profiles.quick]\nimplementer_profile.environment.LOG_LEVEL = \"debug\"\n".to_owned(),
            wanted_quick.clone(),
            "[run.profiles.quick]\n\n[run.profiles.quick.implementer_profile]\n".to_owned(),
        ),
        (
            "[run.profiles.quick]\nimplementer = \"alpha\"\n\n# What it is given.\n[run.profiles.quick.implementer_profile]\nenvironment = { LOG_LEVEL = \"debug\" }\n".to_owned(),
            wanted_quick,
            "[run.profiles.quick]\nimplementer = \"alpha\"\n".to_owned(),
        ),
    ] {
        let whole = |says: &str| format!("[run]\nbase = \"main\"\n\n{says}\n{CHECK}");
        let changed = ask(&read(&whole(&says)), &wanted);
        let changed = changed.unwrap_or_else(|why| panic!("{says}: {why:?}"));
        assert_eq!(changed.text(), whole(&became));
    }
}

#[test]
fn lines_that_end_as_on_windows_do_so_after_a_change() {
    let as_there = |text: &str| text.replace('\n', "\r\n");
    let trace = agents(&[agent(
        None,
        &variables(&[(Some(0), "LOG_LEVEL", "trace"), (Some(1), "REGION", "eu")]),
        &Value::Null,
    )]);
    let changed = ask(&read(&as_there(FILE)), &trace).unwrap();
    assert_eq!(
        changed.text(),
        as_there(&with(&[("\"debug\"", "\"trace\"")]))
    );
}

#[test]
fn what_only_the_file_can_say_is_refused_beside_what_it_is_said_of() {
    use serde_json::Value::Null;
    let file = read(&format!(
        "[[run.tool_servers]]\nname = \"tracker\"\ncommand = \"./bin/tracker-tools\"\n\
         [run.implementer_profile]\nenvironment = {{ LOG_LEVEL = \"debug\" }}\ntool_servers = [\"tracker\"]\n\
         [run.profiles.plain]\nimplementer = \"delta\"\n\
         [run.profiles.quick]\nimplementer = \"delta\"\n\
         [run.profiles.quick.implementer_profile]\nenvironment = {{ LOG_LEVEL = \"debug\", REGION = \"eu\" }}\ntool_servers = [\"tracker\"]\n{CHECK}"
    ));
    let tracker = |was, name| program(was, name, "./bin/tracker-tools", &[]);
    let level = |was, value| variables(&[(was, "LOG_LEVEL", value)]);
    let long = "x".repeat(bounds::MAX_VALUE_BYTES);
    let names: Vec<_> = (0..16).map(|at| format!("V{at}")).collect();
    let much: Vec<_> = names.iter().map(|name| (None, &**name, &*long)).collect();
    let place = |field: &str, item: Option<usize>| {
        let mut place = json!({"part": "agents", "row": 0, "field": field});
        if let Some(item) = item {
            place["item"] = json!(item);
        }
        place
    };
    for (wanted, at, why) in [
        (
            servers(&[tracker(Some(0), "tracker"), tracker(Some(1), "docs")]),
            json!({"part": "servers", "row": 1, "field": "was"}),
            "was",
        ),
        (
            agents(&[agent(
                None,
                &variables(&[(None, "REGION", "eu"), (Some(1), "ZONE", "1")]),
                &Null,
            )]),
            place("was", Some(1)),
            "was",
        ),
        (
            agents(&[json!({
                "agent": {"profile": "quick", "role": "reviewer"},
                "environment": level(None, "debug"), "servers": null,
            })]),
            json!({"part": "agents", "row": 0}),
            "no_agent",
        ),
        (
            agents(&[agent(Some("plain"), &level(None, "debug"), &Null)]),
            place("variable", Some(0)),
            "not_taken",
        ),
        (
            agents(&[agent(Some("quick"), &level(Some(0), "trace"), &Null)]),
            place("variable", Some(0)),
            "not_taken",
        ),
        (
            agents(&[agent(Some("plain"), &Null, &json!(["tracker"]))]),
            place("server", Some(0)),
            "not_taken",
        ),
        // The list of servers stays, and there is none of this name.
        (
            agents(&[agent(None, &Null, &json!(["tracker", "docs"]))]),
            place("server", Some(1)),
            "no_server",
        ),
        // What the agent is given stays, and its server gets another name.
        (
            json!({
                "servers": [tracker(Some(0), "board")],
                "agents": [
                    agent(None, &Null, &Null),
                    agent(Some("quick"), &Null, &json!(["board"])),
                ],
            }),
            place("server", None),
            "no_server",
        ),
        // The agents that have it did not ask for another server of its name.
        (
            servers(&[program(None, "tracker", "./bin/other-tools", &[])]),
            json!({"part": "servers"}),
            "no_server",
        ),
        // Another agent has it, of which nothing is asked.
        (
            json!({"servers": [], "agents": [agent(None, &Null, &json!([]))]}),
            json!({"part": "servers"}),
            "no_server",
        ),
        // With what the other agents have, all of it would not be shown any more.
        (
            agents(&[agent(None, &variables(&much), &Null)]),
            json!({"part": "form"}),
            "large",
        ),
    ] {
        let file = if why == "large" {
            read(&file.text().replace("\"eu\"", &format!("\"{long}\"")))
        } else {
            file.clone()
        };
        assert_eq!(refused(&file, &wanted), (at, json!(why)), "{wanted}");
    }

    // What an agent has that its program does not take can go, one by one and altogether.
    for rest in [&[(Some(1), "REGION", "eu")][..], &[]] {
        let less = agents(&[agent(Some("quick"), &variables(rest), &json!([]))]);
        assert!(ask(&file, &less).is_ok(), "{rest:?}");
    }
    let wanted = servers(&[]);
    let draft: ToolsDraft = serde_json::from_value(wanted).unwrap();
    let seen = read(CHECK).digest().clone();
    let changed = file.changed(&seen, &draft.parse(0).unwrap(), &machine());
    assert_eq!(changed, Err(ChangeRefused::Changed));
}

/// A yw that reads no such file reads neither one with another key of the two.
#[test]
fn a_file_lacks_the_keys_of_another_while_it_has_none_of_either_kind() {
    let environment = "[run.profiles.quick.reviewer_profile]\nenvironment = {}\n";
    let given = "[run.implementer_profile]\ntool_servers = []\n";
    let described = "[[run.tool_servers]]\nname = \"tracker\"\ncommand = \"./bin/tracker-tools\"\n";
    let file = |says: &str| read(&format!("{says}{CHECK}"));
    for has in [environment, given, described] {
        assert!(file("").lacks_keys_of(&file(has)), "{has}");
        assert!(!file(has).lacks_keys_of(&file(described)), "{has}");
        assert!(!file(has).lacks_keys_of(&file("")), "{has}");
    }
}
