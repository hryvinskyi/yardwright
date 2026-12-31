//! The command of a project that lists the changes, really run.

use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use tempfile::TempDir;
use yw_run_local::{ChangesCommand, Environment, ListedChange, SourceError};

/// What `command` lists that was given the variable `LIST_TOKEN`, in `checkout`.
fn listed(command: &str, checkout: &Path) -> Result<Vec<ListedChange>, SourceError> {
    let own = |name: &str| match name {
        "PATH" => std::env::var_os(name),
        _ => Some(OsString::from("known")),
    };
    let changes = ChangesCommand {
        command: command.to_owned(),
        variables: vec!["LIST_TOKEN".to_owned()],
    };
    let environment = Environment::new(&own, &changes.variables);
    let listing = changes.list(checkout, &environment, &AtomicBool::new(false))?;
    listing.whole()
}

#[test]
fn the_command_that_lists_the_changes_works_in_the_checkout_and_may_sign_in_to_a_remote() {
    let checkout = TempDir::new().unwrap();
    let revision = "0123456789abcdef0123456789abcdef01234567";
    let list = format!(r##"{{"changes": [{{"id": "#12", "revision": "{revision}"}}]}}"##);
    fs::write(checkout.path().join("list.json"), list).unwrap();
    let command =
        "test \"$LIST_TOKEN$SSH_AUTH_SOCK\" = knownknown && test -z \"$GIT_SSH_COMMAND\" &&
        test -z \"$OTHER_TOKEN\" && cat list.json";
    let changes = listed(command, checkout.path()).unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].revision.as_str(), revision);
}

#[test]
fn a_command_that_fails_or_prints_without_end_lists_nothing() {
    let checkout = TempDir::new().unwrap();
    let of = |command: &str| listed(command, checkout.path()).unwrap_err().to_string();
    let failed = of("echo '{\"changes\": []}'; echo 'the token has expired' >&2; exit 4");
    assert!(
        failed.contains("exit status: 4") && failed.contains("the token has expired"),
        "{failed}"
    );
    let endless = of("yes");
    assert!(endless.contains("more than is held"), "{endless}");
}
