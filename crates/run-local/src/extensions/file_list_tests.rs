use std::fs;
use std::process::Command;
use std::time::Duration;

use tempfile::TempDir;
use yw_supervise::NEVER;

use super::*;

/// What git prints for `arguments` in `dir`.
fn git(dir: &Path, arguments: &[&str]) -> String {
    let who = [
        "-c",
        "user.name=Alice",
        "-c",
        "user.email=alice@example.com",
    ];
    let mut git = Command::new("git");
    let out = git.current_dir(dir).args(who).args(arguments).output();
    let out = out.unwrap();
    assert!(out.status.success(), "{arguments:?}: {out:?}");
    String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
}

#[test]
fn a_commit_that_another_stands_in_for_is_listed_as_it_is_and_one_that_is_not_there_is_not_empty() {
    let dir = TempDir::new().unwrap();
    git(dir.path(), &["init", "--quiet"]);
    let commit = |file: &str| {
        fs::write(dir.path().join(file), "").unwrap();
        git(dir.path(), &["add", "--all"]);
        let commit = ["commit", "--quiet", "--no-gpg-sign", "--message", file];
        git(dir.path(), &commit);
        git(dir.path(), &["rev-parse", "HEAD"])
    };
    let (first, second) = (commit("refund.rs"), commit("price.rs"));
    git(dir.path(), &["replace", &second, &first]);

    let records = TempDir::new().unwrap();
    let list = |commit: &str| {
        let commit = CommitSha::parse(commit).unwrap();
        let deadline = Instant::now() + Duration::from_secs(60);
        FileList::new(dir.path(), &commit, records.path(), deadline, &NEVER)
    };
    let listed = list(&second).unwrap();
    assert_eq!(fs::read(listed.path()).unwrap(), b"price.rs\0refund.rs\0");
    assert!(list(&"0".repeat(40)).is_err());
}
