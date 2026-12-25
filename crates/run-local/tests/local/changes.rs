//! What a run's branch changes, read with real git.

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use yw_domain::commit::CommitSha;
use yw_domain::run::changes::{ChangeKind, ChangedFile, FilePatch, RunChanges};
use yw_run_local::changes;

use crate::trees::{Bench, git};

/// Commits what is in the remote of `bench`, and says what changed since the commit before it.
fn committed(bench: &Bench) -> RunChanges {
    let dir = &bench.remote;
    let base = git(dir, &["rev-parse", "HEAD"]);
    git(dir, &["add", "--all"]);
    git(dir, &["commit", "-q", "-m", "Next"]);
    let head = git(dir, &["rev-parse", "HEAD"]);
    let sha = |name: &str| CommitSha::parse(name).unwrap();
    changes(dir, &sha(&base), &sha(&head)).unwrap()
}

fn write(dir: &Path, name: &str, text: impl AsRef<[u8]>) {
    fs::write(dir.join(name), text).unwrap();
}

fn file<'a>(changes: &'a RunChanges, path: &str) -> &'a ChangedFile {
    let named = |file: &&ChangedFile| file.path.as_str() == path;
    changes.files().iter().find(named).unwrap()
}

/// What is told of the file at `path`: what became of it, its lines new and gone, and the lines.
fn told<'a>(changes: &'a RunChanges, path: &str) -> (ChangeKind, u32, u32, &'a str) {
    let file = file(changes, path);
    let FilePatch::Text(lines) = &file.patch else {
        panic!("{path} has no lines: {file:?}");
    };
    (file.kind, file.added, file.removed, lines)
}

#[test]
fn every_file_is_told_with_what_became_of_it_and_its_lines() {
    let bench = Bench::new();
    let dir = &bench.remote;
    write(dir, "old \"name\".txt", "one\ntwo\nthree\nfour\n");
    write(dir, "gone.txt", "x\n");
    write(dir, "link", "a file\n");
    write(dir, "logo.png", b"\0\x01");
    committed(&bench);

    git(dir, &["mv", "old \"name\".txt", "нова назва\t.txt"]);
    write(dir, "нова назва\t.txt", "one\ntwo\n3\nfour\n");
    write(dir, "refund.rs", "diff --git a/x b/x\n@@ -1 +1 @@");
    write(dir, "logo.png", b"\0\x02");
    fs::remove_file(dir.join("gone.txt")).unwrap();
    fs::remove_file(dir.join("link")).unwrap();
    symlink("refund.rs", dir.join("link")).unwrap();
    let changes = committed(&bench);

    let moved = "нова назва\t.txt";
    let lines = "@@ -1,4 +1,4 @@\n one\n two\n-three\n+3\n four\n";
    assert_eq!(told(&changes, moved), (ChangeKind::Changed, 1, 1, lines));
    let from = file(&changes, moved).from.as_ref().unwrap();
    assert_eq!(from.as_str(), "old \"name\".txt");
    let lines = "@@ -1 +1,2 @@\n-fn refund() {}\n+diff --git a/x b/x\n+@@ -1 +1 @@\n\\ No newline at end of file\n";
    assert_eq!(
        told(&changes, "refund.rs"),
        (ChangeKind::Changed, 2, 1, lines)
    );
    let lines = "@@ -1 +0,0 @@\n-x\n";
    assert_eq!(
        told(&changes, "gone.txt"),
        (ChangeKind::Deleted, 0, 1, lines)
    );
    let (kind, added, removed, lines) = told(&changes, "link");
    assert_eq!((kind, added, removed), (ChangeKind::Changed, 1, 1));
    assert!(
        lines.contains("-a file\n") && lines.contains("+refund.rs\n"),
        "{lines}"
    );
    assert_eq!(file(&changes, "logo.png").patch, FilePatch::Binary);
    assert_eq!(changes.tally().files, 5);
}

#[test]
fn the_settings_of_a_person_change_nothing_in_what_is_told() {
    let bench = Bench::new();
    let dir = &bench.remote;
    for (name, value) in [
        ("diff.external", "false"),
        ("diff.noprefix", "true"),
        ("diff.context", "0"),
        ("diff.renames", "false"),
        ("diff.suppressBlankEmpty", "true"),
        ("diff.interHunkContext", "9"),
        ("diff.ignoreSubmodules", "all"),
        ("diff.orderFile", ".git/order"),
        ("core.attributesFile", ".git/attributes"),
        ("color.ui", "always"),
    ] {
        git(dir, &["config", name, value]);
    }
    write(dir, ".git/order", "refund.rs\n");
    write(dir, ".git/attributes", "*.rs -diff\n");
    let vendored = |commit: &str| {
        let entry = format!("160000,{},vendored", commit.repeat(40));
        git(dir, &["update-index", "--add", "--cacheinfo", &entry]);
    };
    fs::create_dir(dir.join("vendored")).unwrap();
    let body = "a\nb\nc\nd\ne\nf\ng\nh\n";
    write(dir, "refund.rs", format!("\nfn refund() {{}}\n{body}"));
    write(dir, "base.rs", "fn base() {}\n");
    vendored("a");
    committed(&bench);
    let text = format!("// Pays back.\n\nfn refund() {{}}\n{body}i\n");
    write(dir, "refund.rs", text);
    write(dir, "base.rs", "fn base() { 1 }\n");
    vendored("b");
    let changes = committed(&bench);
    let lines = "@@ -1,3 +1,4 @@\n+// Pays back.\n \n fn refund() {}\n a\n\
                 @@ -8,3 +9,4 @@ e\n f\n g\n h\n+i\n";
    assert_eq!(
        told(&changes, "refund.rs"),
        (ChangeKind::Changed, 2, 0, lines)
    );
    let paths = changes.files().iter().map(|file| file.path.as_str());
    assert_eq!(
        paths.collect::<Vec<_>>(),
        ["base.rs", "refund.rs", "vendored"]
    );
}

#[test]
fn a_file_with_more_lines_than_can_be_told_costs_no_other_file_its_own() {
    let bench = Bench::new();
    let dir = &bench.remote;
    // More of them than git's output is held at once, and one line that is as long.
    write(dir, "data.csv", "1,2,3,4,5\n".repeat(900_000));
    write(dir, "bundle.js", "x".repeat(9_000_000));
    write(dir, "refund.rs", "fn refund() { 1 }\n");
    let changes = committed(&bench);
    assert_eq!(file(&changes, "data.csv").patch, FilePatch::LeftOut);
    assert_eq!(file(&changes, "data.csv").added, 900_000);
    assert_eq!(file(&changes, "bundle.js").patch, FilePatch::LeftOut);
    let lines = "@@ -1 +1 @@\n-fn refund() {}\n+fn refund() { 1 }\n";
    assert_eq!(
        told(&changes, "refund.rs"),
        (ChangeKind::Changed, 1, 1, lines)
    );
}
