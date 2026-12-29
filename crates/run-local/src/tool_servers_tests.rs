use yw_domain::run::tools::{ServerAddress, ServerIs, ServerProgram};

use super::*;

fn server(name: &str, is: ServerIs) -> ToolServer {
    let name = ToolServerName::parse(name).unwrap();
    ToolServer { name, is }
}

fn program(command: &str) -> ToolServer {
    let program = ServerProgram::parse(command.to_owned(), vec!["--read-only".to_owned()]);
    server("tracker", ServerIs::Program(program.unwrap()))
}

#[test]
fn a_program_named_by_a_path_is_that_of_the_checkout_and_other_servers_stay_as_they_are() {
    let headers = vec![("Authorization".to_owned(), "DOCS_KEY".to_owned())];
    let docs = ServerAddress::parse("https://tools.example.com/mcp".to_owned(), headers);
    let docs = server("docs", ServerIs::Address(docs.unwrap()));
    for (said, started) in [
        (
            "./bin/tracker-tools",
            "/home/alice/widgets/bin/tracker-tools",
        ),
        ("tracker-tools", "tracker-tools"),
        ("/srv/tools/tracker", "/srv/tools/tracker"),
    ] {
        let servers = [program(said), docs.clone()];
        let found = from_checkout(&servers, Path::new("/home/alice/widgets"));
        assert_eq!(found.unwrap(), [program(started), docs.clone()], "{said}");
    }
}

#[test]
fn a_checkout_whose_path_an_agents_program_would_change_starts_no_server() {
    let found = from_checkout(&[program("bin/tools")], Path::new("/home/alice/${HOME}"));
    assert_eq!(found.unwrap_err().why, ToolsFault::Expands);
}
