use std::ffi::OsString;

use yw_domain::run::agents::ProfileName;
use yw_domain::run::tools::AgentVariable;

use super::*;

/// The run file with `rows` in it.
fn file(rows: &str) -> RunFile {
    let check = "[[run.checks]]\nname = \"tests\"\ncommand = \"cargo test\"";
    RunFile::parse(&format!("[run]\n{rows}\n{check}\n")).unwrap()
}

/// How a run works that began by `file`, with the agents of `profile` when there is one.
fn began(file: &RunFile, profile: Option<&str>) -> RunSettings {
    profile.map_or_else(
        || file.settings.clone(),
        |name| file.with(&ProfileName::parse(name).unwrap()).unwrap(),
    )
}

fn holds<'a>(environment: &'a AgentEnvironment, variable: &str) -> Option<&'a str> {
    let value = environment.value(&AgentVariable::parse(variable).unwrap())?;
    Some(value.as_str())
}

/// What the terminal that yw is started in says of no variable.
fn silent(_: &str) -> Option<OsString> {
    None
}

const USUAL: &str = "[run.implementer_profile]\nenvironment = { LOG_LEVEL = \"debug\" }";
const NIGHT: &str =
    "[run.profiles.night.implementer_profile]\nenvironment = { LOG_LEVEL = \"trace\" }";
const REVIEWER: &str = "[run.reviewer_profile]\nenvironment = { LOG_LEVEL = \"debug\" }";

#[test]
fn a_run_gets_the_variables_it_began_with_and_what_the_file_says_now_that_they_hold() {
    let settings = began(&file(USUAL), None);
    let says = "[run.implementer_profile]\nenvironment = { LOG_LEVEL = \"warn\", REGION = \"eu\" }";
    let terminal = Environment::new(&silent, &[]);
    let given = AgentEnvironments::now(&file(says), &settings, true, &terminal).unwrap();
    assert_eq!(holds(&given.implementer, "LOG_LEVEL"), Some("warn"));
    assert_eq!(holds(&given.implementer, "REGION"), None);
}

#[test]
fn a_variable_that_the_file_has_no_more_is_told_by_the_table_it_was_in() {
    // What the file said when the run began and the profile of the run, what the file says now, whether
    // the run is reviewed, and the table that lacks the variable.
    let rows = [
        (USUAL, None, "", true, Some("run.implementer_profile")),
        (
            NIGHT,
            Some("night"),
            "[run.profiles.night.implementer_profile]\nmodel = \"example\"",
            true,
            Some("run.profiles.night.implementer_profile"),
        ),
        // Nobody gave the run what the usual agent has.
        (
            NIGHT,
            Some("night"),
            USUAL,
            true,
            Some("run.profiles.night"),
        ),
        (REVIEWER, None, "", true, Some("run.reviewer_profile")),
        (REVIEWER, None, "", false, None),
    ];
    for (said, profile, says, reviewed, table) in rows {
        let settings = began(&file(said), profile);
        let terminal = Environment::new(&silent, &[]);
        let given = AgentEnvironments::now(&file(says), &settings, reviewed, &terminal);
        let gone = table.map(|table| NotGiven::Gone {
            table: table.to_owned(),
            variable: AgentVariable::parse("LOG_LEVEL").unwrap(),
        });
        assert_eq!(given.err(), gone, "{said:?} {says:?} {reviewed}");
    }
}

#[test]
fn a_header_is_filled_by_what_the_person_gave_the_agent_or_had_passed_on_and_by_nothing_else() {
    // The environment of the agent, the variables passed on, what the terminal has, and whether there
    // is something to send.
    let rows = [
        ("DOCS_KEY = \"k\"", "", None, true),
        ("DOCS_KEY = \"\"", "'DOCS_KEY'", Some("k"), false),
        ("", "'DOCS_KEY'", Some("k"), true),
        ("", "'DOCS_KEY'", Some(""), false),
        ("", "'DOCS_KEY'", None, false),
        // The program may get it for itself, and an address would get the key of the program.
        ("", "", Some("k"), false),
    ];
    for (environment, passed_on, terminal, is_filled) in rows {
        let file = file(&format!(
            "variables = [{passed_on}]\n\
             [[run.tool_servers]]\nname = \"docs\"\nurl = \"https://tools.example.com/mcp\"\n\
             headers = {{ Authorization = \"DOCS_KEY\" }}\n\
             [run.implementer_profile]\ntool_servers = [\"docs\"]\n\
             environment = {{ {environment} }}"
        ));
        let own = |name: &str| terminal.filter(|_| name == "DOCS_KEY").map(OsString::from);
        let settings = &file.settings;
        let terminal = Environment::new(&own, &settings.variables);
        let given = AgentEnvironments::now(&file, settings, true, &terminal);
        let case = format!("{environment:?} {passed_on:?}");
        match given {
            Ok(_) => assert!(is_filled, "{case}"),
            Err(NotGiven::Header { variable, .. }) => {
                assert!(!is_filled, "{case}");
                assert_eq!(variable.as_str(), "DOCS_KEY");
            }
            Err(NotGiven::Gone { .. }) => panic!("{case}: the file has it"),
        }
    }
}
