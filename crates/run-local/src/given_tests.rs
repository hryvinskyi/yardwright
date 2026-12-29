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

/// A file that gives the agent at work these variables and the server `docs`, which is at `url` and is sent
/// what stands in the place of a variable, `sent`. The terminal's variables `passed_on` go to every command.
fn with_docs(url: &str, sent: &str, environment: &str, passed_on: &str) -> RunFile {
    file(&format!(
        "variables = [{passed_on}]\n\
         [[run.tool_servers]]\nname = \"docs\"\nurl = \"{url}\"\n\
         headers = {{ Authorization = \"{sent}\" }}\n\
         [run.implementer_profile]\ntool_servers = [\"docs\"]\n\
         environment = {{ {environment} }}"
    ))
}

const URL: &str = "https://tools.example.com/mcp";

#[test]
fn a_header_is_filled_by_what_the_person_gave_the_agent_or_had_passed_on_and_by_nothing_else() {
    const IN_TABLE: Option<&[&str]> = Some(&["DOCS_KEY", "environment of run.implementer_profile"]);
    const IN_TERMINAL: Option<&[&str]> = Some(&["DOCS_KEY", "export"]);
    // The environment of the agent, the variables passed on, what the terminal has, and what the person
    // is told when there is nothing to send: the way that helps where the variable is named.
    let rows = [
        ("DOCS_KEY = \"k\"", "", None, None),
        ("DOCS_KEY = \"\"", "'DOCS_KEY'", Some("k"), IN_TABLE),
        ("", "'DOCS_KEY'", Some("k"), None),
        ("", "'DOCS_KEY'", Some(""), IN_TERMINAL),
        ("", "'DOCS_KEY'", None, IN_TERMINAL),
        // The program may get it for itself, and an address would get the key of the program.
        (
            "",
            "",
            Some("k"),
            Some(
                &[
                    "environment of run.implementer_profile",
                    "variables of run.toml",
                ][..],
            ),
        ),
    ];
    for (environment, passed_on, terminal, told) in rows {
        let file = with_docs(URL, "DOCS_KEY", environment, passed_on);
        let own = |name: &str| terminal.filter(|_| name == "DOCS_KEY").map(OsString::from);
        let settings = &file.settings;
        let terminal = Environment::new(&own, &settings.variables);
        let given = AgentEnvironments::now(&file, settings, true, &terminal);
        let why = given.err().map(|why| why.to_string());
        let case = format!("{environment:?} {passed_on:?}: {why:?}");
        assert_eq!(why.is_some(), told.is_some(), "{case}");
        let parts = told
            .into_iter()
            .flat_map(|told| ["Authorization", "docs"].iter().chain(told));
        for part in parts {
            assert!(
                why.as_ref().is_some_and(|why| why.contains(part)),
                "{part}: {case}"
            );
        }
    }
}

#[test]
fn a_secret_that_was_typed_in_the_place_of_a_variable_is_not_repeated() {
    let file = with_docs(URL, "ghp_abc123", "", "");
    let terminal = Environment::new(&silent, &[]);
    let given = AgentEnvironments::now(&file, &file.settings, true, &terminal);
    let why = given.unwrap_err();
    let told = format!("{why} {why:?}");
    assert!(told.contains("Authorization"), "{told}");
    assert!(!told.contains("ghp_abc123"), "{told}");
}

#[test]
fn what_a_header_holds_now_is_not_sent_to_the_address_that_the_file_had_before() {
    let settings = began(&with_docs(URL, "DOCS_KEY", "DOCS_KEY = \"old\"", ""), None);
    let moved = with_docs(
        "https://other.example.com/mcp",
        "DOCS_KEY",
        "DOCS_KEY = \"new\"",
        "",
    );
    let terminal = Environment::new(&silent, &[]);
    let given = AgentEnvironments::now(&moved, &settings, true, &terminal);
    let why = given.unwrap_err().to_string();
    assert!(why.contains("the tool server docs"), "{why}");
}
