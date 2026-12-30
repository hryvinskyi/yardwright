//! What Git says of a working tree in which it may not open everything.
#![cfg(unix)]

use std::fs::{Permissions, create_dir_all, set_permissions, write};
use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use crate::git::Repo;

/// A program outside would see the files in it, and the commit has none of them.
#[test]
fn a_tree_with_a_new_directory_that_may_not_be_opened_is_not_what_the_commit_has() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let git = |args: &[&str]| {
        let own = [
            "-c",
            "user.name=Tester",
            "-c",
            "user.email=tests@example.com",
        ];
        let mut command = Command::new("git");
        let command = command.current_dir(root).args(own);
        let done = command.args(["-c", "commit.gpgsign=false"]).args(args);
        assert!(done.output().unwrap().status.success(), "{args:?}");
    };
    git(&["init", "-q"]);
    write(root.join("own.py"), "").unwrap();
    git(&["add", "."]);
    git(&["commit", "-qm", "own"]);
    let repo = Repo::discover(root).unwrap();
    assert!(repo.is_clean().unwrap());

    let closed = root.join("fresh/new");
    create_dir_all(&closed).unwrap();
    set_permissions(&closed, Permissions::from_mode(0o000)).unwrap();
    let is_clean = repo.is_clean();
    // A directory that nobody may open could not be deleted after the test.
    set_permissions(&closed, Permissions::from_mode(0o755)).unwrap();
    assert!(!is_clean.unwrap());
}
