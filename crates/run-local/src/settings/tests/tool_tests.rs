use super::*;

/// Why a file with these `lines` is refused.
fn refused(lines: &str) -> SettingsError {
    RunFile::parse(&format!("{lines}\n{CHECK}")).unwrap_err()
}

#[test]
fn a_file_that_gives_agents_what_they_cannot_have_is_refused_with_the_place_and_the_reason() {
    let server = |lines: &str| format!("[[run.tool_servers]]\nname = \"docs\"\n{lines}");
    let headers = |headers: &str| {
        server(&format!(
            "url = \"https://tools.example.com/mcp\"\nheaders = {headers}"
        ))
    };
    let tracker = "[[run.tool_servers]]\nname = \"tracker\"\ncommand = \"tracker-tools\"\n";
    let rows = [
        (
            "[run.implementer_profile]\ntool_servers = [\"docs\"]".to_owned(),
            "run.implementer_profile: tool_servers names 'docs': there is no tool server of this name",
        ),
        (
            format!(
                "{tracker}[run.implementer_profile]\ntool_servers = [\"tracker\", \"tracker\"]"
            ),
            "run.implementer_profile: tool_servers names 'tracker': one before it has the same name",
        ),
        (
            "[run.reviewer_profile]\ntool_servers = []".to_owned(),
            "run.reviewer_profile: tool_servers: an agent that reviews is given no tool servers",
        ),
        (
            format!("{tracker}[run.profiles.quick.reviewer_profile]\ntool_servers = [\"tracker\"]"),
            "run.profiles.quick.reviewer_profile: tool_servers: an agent that reviews",
        ),
        (
            "[run.reviewer_profile]\nenvironment = { HOME = \"/srv/alice\" }".to_owned(),
            "run.reviewer_profile: the variable 'HOME' of environment cannot be set: it is a variable that no agent is given",
        ),
        (
            server("command = \"${TOOLS}/docs\""),
            "run.tool_servers: the command of the server 'docs': it has '${'",
        ),
        (
            server("command = \"docs-tools\"\narguments = [\"--root\", \"${ROOT}\"]"),
            "run.tool_servers: argument 2 of the server 'docs': it has '${'",
        ),
        (
            server("url = \"https://${HOST}/mcp\""),
            "run.tool_servers: the url of the server 'docs': it has '${'",
        ),
        (
            headers("{ \"X Team\" = \"TEAM\" }"),
            "run.tool_servers: the header 'X Team' of the server 'docs': it has a character",
        ),
        (
            headers("{ Authorization = \"${KEY}\" }"),
            "run.tool_servers: the variable that the header 'Authorization' names of the server 'docs': it has a character",
        ),
        (
            server("command = \"docs-tools\"\nurl = \"https://tools.example.com/mcp\""),
            "run.tool_servers: the server 'docs' has either a command or a url",
        ),
        (
            server(""),
            "run.tool_servers: the server 'docs' has either a command or a url",
        ),
        (
            server("command = \"docs-tools\"\nheaders = {}"),
            "run.tool_servers: the server 'docs' has headers, which go with a url",
        ),
        (
            server("url = \"https://tools.example.com/mcp\"\narguments = []"),
            "run.tool_servers: the server 'docs' has arguments, which go with a command",
        ),
        (
            format!("{tracker}{tracker}"),
            "run.tool_servers: two servers are named 'tracker'",
        ),
        (
            tracker.replace("\"tracker\"", "\"tracker__docs\""),
            "run.tool_servers: 'tracker__docs' is no name: it has two underscores in a row",
        ),
    ];
    for (lines, says) in rows {
        let why = refused(&lines).to_string();
        assert!(why.starts_with(says), "{lines}\n{why}");
    }
}

#[test]
fn why_a_file_is_refused_never_repeats_what_a_variable_was_to_hold() {
    let given =
        |environment: &str| format!("[run.implementer_profile]\nenvironment = {environment}");
    let server = |line: &str| format!("[[run.tool_servers]]\nname = \"docs\"\n{line}");
    let rows = [
        (
            given("{ LOG_LEVEL = 5417 }"),
            "run.implementer_profile: the value of the variable 'LOG_LEVEL' of environment",
        ),
        (
            given("{ LOG_LEVEL = \"5417\\u0007\" }"),
            "run.implementer_profile: the value of the variable 'LOG_LEVEL' of environment",
        ),
        (
            given("\"5417\""),
            "run.implementer_profile: environment is a table",
        ),
        // The library itself refuses the text here.
        (given("{ LOG_LEVEL = x5417 }"), ""),
        // A person can write the value where the name of its variable belongs.
        (
            server(
                "url = \"https://tools.example.com/mcp\"\n\
                 headers = { Authorization = \"Bearer 5417\" }",
            ),
            "run.tool_servers: the variable that the header 'Authorization' names",
        ),
        (
            server("headers = \"Bearer 5417\""),
            "run.tool_servers: headers of the server 'docs' is to be a table",
        ),
        (
            server("headers = { Authorization = 5417 }"),
            "run.tool_servers: headers of the server 'docs' is to be a table",
        ),
        (
            server("arguments = \"--token=5417\""),
            "run.tool_servers: arguments of the server 'docs' is to be a list",
        ),
        (
            server("arguments = [\"--token\", 5417]"),
            "run.tool_servers: arguments of the server 'docs' is to be a list",
        ),
        (
            server("command = 5417"),
            "run.tool_servers: command of the server 'docs' is to be a text",
        ),
        (
            server("url = 5417"),
            "run.tool_servers: url of the server 'docs' is to be a text",
        ),
    ];
    for (lines, says) in rows {
        let why = refused(&lines);
        let text = why.to_string();
        assert!(text.starts_with(says), "{lines}\n{text}");
        assert!(!text.contains("5417"), "{text}");
        assert!(!format!("{why:?}").contains("5417"), "{why:?}");
    }
}
