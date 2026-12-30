//! The branch that a run left on its machine, deleted with real git.

use std::fs;
use std::path::Path;

use yw_domain::commit::CommitSha;
use yw_domain::run::deletion::LostCommit;
use yw_domain::run::foreign_line::ForeignLine;
use yw_run_local::{Closed, LetGo, OnlyHere, TreeError, branch_at};

use crate::trees::{Bench, branch, git, key};

/// Has the branch of a run that is over get a commit for each of `titles`. Answers them, the latest first.
fn commits(bench: &Bench, titles: &[&str]) -> Vec<LostCommit> {
    let checkout = &bench.checkout;
    let name = format!("refs/heads/{}", branch());
    let mut made = Vec::new();
    for title in titles {
        let on = branch_at(checkout, &branch()).unwrap();
        let on = on.map_or_else(|| git(checkout, &["rev-parse", "main"]), String::from);
        let commit = ["commit-tree", "main^{tree}", "-p", &on, "-m", title];
        let commit = CommitSha::parse(&git(checkout, &commit)).unwrap();
        git(checkout, &["update-ref", &name, commit.as_str()]);
        let title = ForeignLine::of(title);
        made.insert(0, LostCommit { commit, title });
    }
    made
}

fn refs(dir: &Path) -> String {
    git(dir, &["for-each-ref"])
}

#[test]
fn a_branch_goes_with_commits_that_are_nowhere_else_only_for_whoever_names_the_last_of_them() {
    let bench = Bench::new();
    let without = refs(&bench.checkout);
    let let_go = |agreed| bench.trees.let_go(&branch(), agreed).unwrap();
    let mut only = commits(&bench, &["Refund: skip zero", "Name the rule"]);
    let seen = only[0].commit.clone();
    let stays = |commits: &[LostCommit]| OnlyHere {
        tip: commits[0].commit.clone(),
        commits: commits.to_vec(),
        more: 0,
    };
    let there = refs(&bench.checkout);
    assert_eq!(bench.trees.only_in(&branch()).unwrap(), Some(stays(&only)));
    assert_eq!(let_go(None), LetGo::Stays(stays(&only)));
    assert_eq!(refs(&bench.checkout), there);

    only.splice(..0, commits(&bench, &["Round halves"]));
    let there = refs(&bench.checkout);
    assert_eq!(let_go(Some(&seen)), LetGo::Stays(stays(&only)));
    assert_eq!(refs(&bench.checkout), there);

    for _ in 0..2 {
        assert_eq!(let_go(Some(&only[0].commit)), LetGo::Gone);
        assert_eq!(refs(&bench.checkout), without);
    }
}

#[test]
fn a_commit_that_a_tag_a_remote_or_another_branch_has_too_is_not_lost_with_the_branch() {
    for holder in [
        "refs/tags/v1",
        "refs/remotes/origin/bob/7-zero",
        "refs/heads/bob/7-zero",
    ] {
        let bench = Bench::new();
        let tip = commits(&bench, &["Zero"]).remove(0).commit;
        git(&bench.checkout, &["update-ref", holder, tip.as_str()]);
        let trees = &bench.trees;
        assert_eq!(trees.only_in(&branch()).unwrap(), None, "{holder}");
        let gone = trees.let_go(&branch(), None).unwrap();
        assert_eq!(gone, LetGo::Gone, "{holder}");
        assert_eq!(branch_at(&bench.checkout, &branch()).unwrap(), None);
        assert_eq!(git(&bench.checkout, &["rev-parse", holder]), tip.as_str());
    }
}

#[test]
fn of_many_commits_the_latest_are_named_and_the_rest_counted() {
    let bench = Bench::new();
    let titles: Vec<String> = (0..LostCommit::MAX_NAMED + 2)
        .map(|number| format!("Round {number}"))
        .collect();
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let mut made = commits(&bench, &titles);
    made.truncate(LostCommit::MAX_NAMED);
    let only = bench.trees.only_in(&branch()).unwrap().unwrap();
    assert_eq!((only.commits, only.more), (made, 2));
}

#[test]
fn what_a_run_left_goes_only_once_nothing_in_its_tree_is_unsaved() {
    let bench = Bench::new();
    let trees = &bench.trees;
    let place = trees.make(&key("r-1"), &branch(), "origin/main").unwrap();
    fs::write(place.tree.join("round.rs"), "fn round() {}\n").unwrap();
    let tip = trees.commit(&place.tree, "Round").unwrap();
    let unsaved = place.tree.join("tried.rs");
    fs::write(&unsaved, "fn tried() {}\n").unwrap();

    let before = refs(&bench.checkout);
    assert_eq!(trees.close(&place.tree, &tip).unwrap(), Closed::Stays);
    let refused = trees.let_go(&branch(), Some(&tip));
    let Err(TreeError::OpenElsewhere { branch: open, tree }) = refused else {
        panic!("{refused:?}");
    };
    assert_eq!(open, branch());
    let own = place.tree.canonicalize().unwrap();
    assert_eq!(tree.canonicalize().unwrap(), own);
    assert!(unsaved.exists());
    assert_eq!(refs(&bench.checkout), before);

    fs::remove_file(unsaved).unwrap();
    let closed = trees.close(&place.tree, &tip).unwrap();
    assert_eq!(closed, Closed::Gone(Vec::new()));
    assert_eq!(trees.let_go(&branch(), Some(&tip)).unwrap(), LetGo::Gone);
    assert!(!place.tree.exists());
}

#[test]
fn a_branch_is_found_open_in_a_tree_that_does_not_go_with_it() {
    let bench = Bench::new();
    let trees = &bench.trees;
    let own = trees.make(&key("r-1"), &branch(), "origin/main").unwrap();
    let own = own.tree;
    let elsewhere = || trees.open_elsewhere(&branch(), &[own.as_path()]).unwrap();
    assert_eq!(elsewhere(), None);

    let other = bench.dir.path().join("by-hand");
    let add = ["worktree", "add", "-q", "--force"];
    let place = [other.to_str().unwrap(), branch().as_str()].map(str::to_owned);
    let place = place.each_ref().map(String::as_str);
    git(&bench.checkout, &[&add[..], &place].concat());
    let found = elsewhere().unwrap();
    assert_eq!(found.canonicalize().unwrap(), other.canonicalize().unwrap());
}
