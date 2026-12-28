//! A tree that commands may change once all its work is in a commit, and that goes back to it.

use std::fs;

use crate::copied_files::paths;
use crate::trees::{Bench, branch, git, key};

const NO_HOOKS: [&str; 2] = ["-c", "core.hooksPath="];

#[test]
fn work_is_saved_when_a_commit_holds_all_that_was_not_copied_there() {
    let bench = Bench::new();
    let place = bench.trees.make(&key("r-1"), &branch(), "origin/main");
    let tree = place.unwrap().tree;
    let trees = bench.trees.clone().with_copied(paths(&["local.toml"]));
    let is_saved = || trees.saved_at(&tree).unwrap().is_some();
    fs::write(tree.join("local.toml"), "key = 1\n").unwrap();
    assert!(is_saved(), "beside a copied file");
    git(&tree, &["add", "local.toml"]);
    assert!(is_saved(), "beside one that was offered to git");
    fs::write(tree.join("second.toml"), "key = 1\n").unwrap();
    assert!(is_saved(), "beside a copy of one");
    git(&tree, &["add", "second.toml"]);
    assert!(is_saved(), "beside a copy that was offered to git");

    fs::write(tree.join("new.rs"), "fn new() {}\n").unwrap();
    assert!(!is_saved(), "a new file");
    fs::remove_file(tree.join("new.rs")).unwrap();
    fs::write(tree.join("refund.rs"), "fn refund() { zero() }\n").unwrap();
    assert!(!is_saved(), "a changed one");
}

#[test]
fn a_tree_and_its_branch_go_back_to_their_commit_and_take_no_other_branch_there() {
    let bench = Bench::new();
    let place = bench.trees.make(&key("r-1"), &branch(), "origin/main");
    let tree = place.unwrap().tree;
    let git = |arguments: &[&str]| git(&tree, &[&NO_HOOKS, arguments].concat());
    let commit = ["commit", "-q", "--allow-empty", "-m", "Cleaned"];
    let start = git(&["rev-parse", "HEAD"]);
    git(&["branch", "mine"]);

    let saved = bench.trees.saved_at(&tree).unwrap().unwrap();
    git(&commit);
    fs::write(tree.join("refund.rs"), "").unwrap();
    git(&["init", "-q", "within"]);
    bench.trees.take_back(&tree, &saved).unwrap();
    assert_eq!(git(&["rev-parse", "alice/42-refund"]), start);
    assert_eq!(git(&["status", "--porcelain"]), "");

    git(&commit);
    git(&["switch", "-q", "mine"]);
    git(&commit);
    let mine = git(&["rev-parse", "HEAD"]);
    bench.trees.take_back(&tree, &saved).unwrap();
    assert_eq!(git(&["rev-parse", "alice/42-refund"]), start);
    assert_eq!(git(&["rev-parse", "HEAD"]), start);
    assert_eq!(git(&["rev-parse", "mine"]), mine);
}
