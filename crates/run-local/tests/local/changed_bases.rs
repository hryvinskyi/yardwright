//! What a pull request takes along into another base, and what came into it from one, with real git.

use std::fs;

use yw_domain::commit::CommitSha;
use yw_run_local::{Known, Leaves, TreeError};

use crate::publish::target_at;
use crate::trees::{Bench, branch, git, key};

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

/// Each branch begins at the work of a run or at what came into its base. No branch has those commits of the base
/// any more, as after somebody wrote it anew.
#[test]
fn a_branch_got_more_when_what_is_new_in_it_was_not_put_on_the_work_one_after_the_other() {
    let bench = Bench::new();
    let on = |branch: &str, at: &CommitSha| {
        git(&bench.remote, &["switch", "-q", "-C", branch, at.as_str()]);
    };
    let merges = |commit: &CommitSha| {
        let merge = ["merge", "-q", "--no-ff", "--no-edit", commit.as_str()];
        git(&bench.remote, &merge);
        CommitSha::parse(&git(&bench.remote, &["rev-parse", "HEAD"])).unwrap()
    };
    let began = grows(&bench, "began.rs");
    let in_main = grows(&bench, "main.rs");
    on("base", &began);
    let since = grows(&bench, "since.rs");
    on("shown", &began);
    let work = grows(&bench, "work.rs");

    let first_by_hand = grows(&bench, "by-hand.rs");
    let by_hand = grows(&bench, "once-more.rs");
    on("topic", &work);
    let topic = grows(&bench, "topic.rs");
    on("shown", &by_hand);
    let with_a_topic = merges(&topic);
    on("release", &first_by_hand);
    on("with-base", &work);
    let with_base = merges(&since);
    let above_it = grows(&bench, "above.rs");
    on("other-way", &since);
    let into_the_base = merges(&work);
    on("put-anew", &since);
    let put_anew = grows(&bench, "work.rs");
    on("with-main", &work);
    let with_main = merges(&in_main);
    git(&bench.remote, &["branch", "-q", "-D", "base"]);
    git(&bench.checkout, &["fetch", "-q", "origin"]);

    let target = target_at(work.as_str());
    let nothing_known = Known {
        work: &work,
        base: &began,
        goes_to: None,
        with_fork_code: &[],
    };
    let has_got_more = |shown: &CommitSha, known: Known<'_>| {
        let got = bench
            .trees
            .has_got_more("origin/main", &target, shown, known);
        got.unwrap()
    };
    for (what, shown, got) in [
        ("the work", &work, false),
        ("what the work is on", &began, false),
        ("two commits on top", &by_hand, false),
        ("a branch from the work", &topic, false),
        ("a branch from the work, merged", &with_a_topic, true),
        ("the base, merged", &with_base, true),
        ("a commit above that merge", &above_it, true),
        ("the work, merged into the base", &into_the_base, true),
        ("the work, put anew on the base", &put_anew, true),
        ("another branch, merged", &with_main, true),
    ] {
        assert_eq!(has_got_more(shown, nothing_known), got, "{what}");
    }
    let from_the_newer = Known {
        base: &since,
        ..nothing_known
    };
    assert!(!has_got_more(&above_it, from_the_newer), "it is known");
    assert!(!has_got_more(&into_the_base, from_the_newer));
    let into_main = Known {
        goes_to: Some("origin/main"),
        ..nothing_known
    };
    assert!(!has_got_more(&with_main, into_main));
    let into_release = Known {
        goes_to: Some("origin/release"),
        ..nothing_known
    };
    assert!(!has_got_more(&by_hand, into_release), "it has the first");
    let of_a_fork = Known {
        with_fork_code: std::slice::from_ref(&topic),
        ..nothing_known
    };
    assert!(has_got_more(&topic, of_a_fork));
}
