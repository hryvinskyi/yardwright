//! What a pull request takes along into another base, and which commit a person means, with real git.

use std::fs;

use yw_domain::commit::CommitSha;
use yw_run_local::{Leaves, TreeError};

use crate::trees::{Bench, branch, git, key};

/// Two numbers whose texts git calls by names that begin alike.
const FIRST: u32 = 195;
const SECOND: u32 = 389;

/// Commits `name` on the branch that is checked out in the remote.
fn grows(bench: &Bench, name: &str) -> CommitSha {
    fs::write(bench.remote.join(name), name).unwrap();
    git(&bench.remote, &["add", "."]);
    git(&bench.remote, &["commit", "-q", "-m", name]);
    CommitSha::parse(&git(&bench.remote, &["rev-parse", "HEAD"])).unwrap()
}

/// The remote has `release` where `main` began, and `main` has seven commits more. A run worked on
/// top of those.
fn on_a_longer_base() -> (Bench, CommitSha) {
    let bench = Bench::new();
    git(&bench.remote, &["branch", "release"]);
    for number in 1..=7 {
        grows(&bench, &format!("main-{number}.rs"));
    }
    let place = bench.trees.make(&key("r-1"), &branch(), "origin/main");
    let tree = place.unwrap().tree;
    fs::write(tree.join("own.rs"), "own").unwrap();
    let own = bench.trees.commit(&tree, "Round").unwrap();
    git(&bench.checkout, &["fetch", "-q", "origin"]);
    (bench, own)
}

#[test]
fn the_commits_of_the_old_base_are_counted_that_the_new_one_lacks_and_the_work_is_none_of_them() {
    let (bench, own) = on_a_longer_base();
    let along = |to: &str| {
        let leaves = Leaves::Asked("origin/main");
        bench.trees.taken_along(&own, leaves, to).unwrap()
    };
    assert_eq!(along("origin/release"), 7);
    assert_eq!(along("origin/main"), 0);

    git(&bench.remote, &["switch", "-q", "release"]);
    git(&bench.remote, &["merge", "-q", "main~2"]);
    git(&bench.checkout, &["fetch", "-q", "origin"]);
    assert_eq!(along("origin/release"), 2, "it got the others meanwhile");
}

/// A base goes once its own pull request was merged, as one commit too, and the branch on it is moved on.
#[test]
fn a_base_that_is_gone_is_counted_from_what_the_branch_holds_of_it_and_never_guessed_otherwise() {
    let (bench, own) = on_a_longer_base();
    let last = bench.trees.base_in(&own, "origin/main").unwrap();
    git(&bench.remote, &["switch", "-q", "release"]);
    git(&bench.remote, &["branch", "-q", "-D", "main"]);
    let to = "origin/release";
    let gone = Leaves::Gone("origin/main", &last);
    assert_eq!(bench.trees.taken_along(&own, gone, to).unwrap(), 7);
    let asked = bench
        .trees
        .taken_along(&own, Leaves::Asked("origin/main"), to);
    assert!(matches!(asked, Err(TreeError::Refused { .. })), "{asked:?}");

    git(
        &bench.checkout,
        &["update-ref", "-d", "refs/remotes/origin/main"],
    );
    assert_eq!(bench.trees.taken_along(&own, gone, to).unwrap(), 7);
}

#[test]
fn the_beginning_of_a_name_means_a_commit_only_while_nothing_else_is_called_so() {
    let bench = Bench::new();
    let kept = |number: u32| {
        let file = bench.dir.path().join("kept");
        fs::write(&file, format!("{number}\n")).unwrap();
        let name = git(
            &bench.checkout,
            &["hash-object", "-w", file.to_str().unwrap()],
        );
        CommitSha::parse(&name).unwrap()
    };
    let [one, other] = [FIRST, SECOND].map(kept);
    let begins = |digits: usize| CommitSha::parse(one.as_str().get(..digits).unwrap()).unwrap();
    assert!(other.as_str().starts_with(begins(4).as_str()));
    let means = |name: &CommitSha| bench.trees.means(name, &one).unwrap();
    assert!(means(&one) && means(&begins(12)));
    assert!(!means(&begins(4)), "it can be either");
    assert!(!means(&other));

    let absent = CommitSha::parse(&"a".repeat(40)).unwrap();
    let short = CommitSha::parse("aaaaaaaa").unwrap();
    let is_meant = bench.trees.means(&short, &absent).unwrap();
    assert!(
        is_meant,
        "the commit of others may not be on this machine yet"
    );
}
