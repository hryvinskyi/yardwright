use std::ffi::OsString;
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt as _;

use tempfile::TempDir;

use yw_domain::run::tools::{ServerAddress, ServerIs, ServerProgram};

use super::*;

fn server(name: &str, is: ServerIs) -> ToolServer {
    let name = ToolServerName::parse(name).unwrap();
    ToolServer { name, is }
}

fn program(command: &str, arguments: &[&str]) -> ToolServer {
    let arguments = arguments.iter().map(|argument| (*argument).to_owned());
    let program = ServerProgram::parse(command.to_owned(), arguments.collect());
    server("tracker", ServerIs::Program(program.unwrap()))
}

/// A folder with these files in it, each of which can be started.
fn holding(files: &[&str]) -> TempDir {
    let folder = tempfile::tempdir().unwrap();
    for file in files {
        let path = folder.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "#!/bin/sh\n").unwrap();
        fs::set_permissions(path, Permissions::from_mode(0o755)).unwrap();
    }
    folder
}

fn within(folder: &TempDir, file: &str) -> String {
    let path = folder.path().join(file);
    path.to_str().unwrap().to_owned()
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
        ("/srv/tools/tracker", "/srv/tools/tracker"),
    ] {
        let servers = [program(said, &["--read-only"]), docs.clone()];
        let found = from_checkout(&servers, Path::new("/home/alice/widgets"), None);
        let expected = [program(started, &["--read-only"]), docs.clone()];
        assert_eq!(found.unwrap(), expected, "{said}");
    }
}

#[test]
fn a_program_named_without_a_path_is_never_looked_for_in_the_tree_of_the_run() {
    let (tools, other) = (holding(&["tracker-tools"]), holding(&[]));
    let whole = within(&tools, "tracker-tools");
    let [tools, other] = [&tools, &other].map(|folder| folder.path().to_str().unwrap());
    // The path of the environment, and what is started; nothing when that cannot be told.
    for (path, started) in [
        (Some(format!("./bin:{other}:{tools}")), Some(whole.as_str())),
        (Some(other.to_owned()), Some("tracker-tools")),
        (None, Some("tracker-tools")),
        (Some(format!("{other}:./bin")), None),
        // An empty part is the directory in which the program is started.
        (Some(format!("{other}:")), None),
    ] {
        let given = path.as_ref().map(OsString::from);
        let servers = [program("tracker-tools", &[])];
        let found = from_checkout(&servers, Path::new("/home/alice/widgets"), given.as_deref());
        match (found, started) {
            (Ok(found), Some(started)) => assert_eq!(found, [program(started, &[])], "{path:?}"),
            (Err(why), None) => {
                let why = why.to_string();
                assert!(why.contains("tracker") && why.contains("PATH"), "{why}");
            }
            (found, _) => panic!("{path:?}: {found:?}"),
        }
    }
}

#[test]
fn an_argument_that_names_a_file_of_the_checkout_is_that_file_and_any_other_stays_as_it_is() {
    let checkout = holding(&["tools/server.sh", "server.sh", "serve"]);
    let whole = |file: &str| within(&checkout, file);
    for (said, given) in [
        ("tools/server.sh", whole("tools/server.sh")),
        ("server.sh", whole("server.sh")),
        ("serve", "serve".to_owned()),
        (".", ".".to_owned()),
        (
            "--config=tools/server.sh",
            "--config=tools/server.sh".to_owned(),
        ),
        ("tools/missing.sh", "tools/missing.sh".to_owned()),
    ] {
        let found = from_checkout(&[program("/bin/sh", &[said])], checkout.path(), None);
        assert_eq!(found.unwrap(), [program("/bin/sh", &[&given])], "{said}");
    }
}

#[test]
fn a_checkout_whose_path_an_agents_program_would_change_starts_no_server() {
    let checkout = Path::new("/home/alice/${HOME}");
    let found = from_checkout(&[program("bin/tools", &[])], checkout, None);
    let why = found.unwrap_err().to_string();
    assert!(why.contains(&ToolsFault::Expands.to_string()), "{why}");
}
