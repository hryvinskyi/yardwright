//! Commits joined without a tree, with real git: what they make on any machine, and where in the history
//! they stand.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use yw_domain::commit::CommitSha;
use yw_run_local::{Assembled, Parts, Trees};

use crate::trees::{Bench, git};

/// A file whose lines two changes can touch without meeting.
const LINES: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\nnine\n";

/// A remote whose `main` holds [`LINES`] in `lines.txt`, and a checkout of it.
pub(crate) fn bench() -> Bench {
    let bench = Bench::new();
    fs::write(bench.remote.join("lines.txt"), LINES).unwrap();
    git(&bench.remote, &["add", "."]);
    git(&bench.remote, &["commit", "-q", "-m", "Lines"]);
    git(&bench.checkout, &["pull", "-q"]);
    bench
}

pub(crate) fn commit(dir: &Path, name: &str) -> CommitSha {
    CommitSha::parse(&git(dir, &["rev-parse", &format!("{name}^{{commit}}")])).unwrap()
}

/// A branch of the remote, made at `from`, with one commit in which `file` holds `text`.
pub(crate) fn change(bench: &Bench, branch: &str, from: &str, file: &str, text: &str) -> CommitSha {
    let dir = &bench.remote;
    git(dir, &["checkout", "-q", "-B", branch, from]);
    fs::write(dir.join(file), text).unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", &format!("Change {branch}")]);
    git(dir, &["checkout", "-q", "main"]);
    git(&bench.checkout, &["fetch", "-q"]);
    commit(dir, branch)
}

/// Two changes of `lines.txt` that do not meet, and one that meets the first.
fn three(bench: &Bench) -> [CommitSha; 3] {
    [
        ("first", "one", "ONE"),
        ("last", "nine", "NINE"),
        ("other", "one", "uno"),
    ]
    .map(|(branch, from, to)| {
        let text = LINES.replacen(from, to, 1);
        change(bench, branch, "main", "lines.txt", &text)
    })
}

fn join(trees: &Trees, onto: &CommitSha, brought: &CommitSha) -> Assembled {
    trees.assembly().unwrap().join(onto, brought).unwrap()
}

fn joined(trees: &Trees, onto: &CommitSha, brought: &CommitSha) -> CommitSha {
    match join(trees, onto, brought) {
        Assembled::At(commit) => commit,
        Assembled::Conflict(files) => panic!("they disagree on {files:?}"),
    }
}

#[test]
fn the_same_commits_make_the_same_one_whatever_ways_a_machine_has_to_merge_and_commit() {
    let bench = bench();
    let [first, last, other] = three(&bench);
    let dir = &bench.checkout;
    let made = joined(&bench.trees, &first, &last);
    let both = LINES.replace("one", "ONE").replace("nine", "NINE");
    assert_eq!(
        git(dir, &["show", &format!("{made}:lines.txt")]),
        both.trim_end()
    );
    let parents = git(dir, &["show", "-s", "--format=%P", made.as_str()]);
    assert_eq!(parents, format!("{first} {last}"));

    let ran = bench.dir.path().join("ran");
    let own_way = format!("touch '{}'; cat %B > %A", ran.display());
    let program = bench.dir.path().join("signs");
    fs::write(
        &program,
        format!("#!/bin/sh\ntouch '{}'\nexit 1\n", ran.display()),
    )
    .unwrap();
    Command::new("chmod")
        .arg("+x")
        .arg(&program)
        .status()
        .unwrap();
    for (setting, value) in [
        ("user.name", "Bob"),
        ("commit.gpgSign", "true"),
        ("gpg.program", program.to_str().unwrap()),
        ("i18n.commitEncoding", "ISO-8859-1"),
        ("merge.own.driver", own_way.as_str()),
        ("merge.default", "own"),
        ("merge.renames", "false"),
    ] {
        git(dir, &["config", setting, value]);
    }
    fs::create_dir_all(dir.join(".git/info")).unwrap();
    fs::write(dir.join(".git/info/attributes"), "* merge=own\n").unwrap();
    git(dir, &["replace", last.as_str(), other.as_str()]);

    assert_eq!(joined(&bench.trees, &first, &last), made);
    let conflict = Assembled::Conflict(vec!["lines.txt".to_owned()]);
    assert_eq!(join(&bench.trees, &first, &other), conflict);
    assert!(!ran.exists());
}

#[test]
fn files_on_which_commits_disagree_are_named_as_they_are_called() {
    let bench = bench();
    let name = "звіт \"new\"\tline.txt";
    let one = change(&bench, "one", "main", name, "one\n");
    let two = change(&bench, "two", "main", name, "two\n");
    let status = git(&bench.checkout, &["status", "--porcelain", "--branch"]);
    let conflict = Assembled::Conflict(vec![name.to_owned()]);
    assert_eq!(join(&bench.trees, &one, &two), conflict);
    assert_eq!(
        git(&bench.checkout, &["status", "--porcelain", "--branch"]),
        status
    );
}

#[test]
fn a_commit_that_holds_the_other_already_is_what_the_two_make() {
    let bench = bench();
    let base = commit(&bench.remote, "main");
    let ahead = change(&bench, "ahead", "main", "more.txt", "more\n");
    assert_eq!(joined(&bench.trees, &base, &ahead), ahead);
    assert_eq!(joined(&bench.trees, &ahead, &base), ahead);
}

/// The one has no history before some commit, the other gets a file only once git needs it.
#[test]
fn commits_join_in_a_clone_that_does_not_have_everything() {
    let bench = bench();
    let [first, last, _] = three(&bench);
    let made = joined(&bench.trees, &first, &last);
    git(&bench.remote, &["config", "uploadpack.allowFilter", "true"]);
    let url = format!("file://{}", bench.remote.display());
    for (name, lacks) in [("shallow", "--depth=2"), ("partial", "--filter=blob:none")] {
        let clone = [
            "clone",
            "-q",
            "--no-checkout",
            "--no-single-branch",
            lacks,
            &url,
            name,
        ];
        git(bench.dir.path(), &clone);
        let clone = bench.dir.path().join(name);
        git(&clone, &["config", "merge.own.driver", "cat %B > %A"]);
        git(&clone, &["config", "merge.default", "own"]);
        let trees = Trees::new(&clone, &bench.dir.path().join("runs"));
        assert_eq!(joined(&trees, &first, &last), made, "{name}");
    }
}

#[test]
fn a_commit_is_found_by_whatever_git_calls_it_and_a_branch_of_the_remote_as_it_is_there_now() {
    let bench = bench();
    let trees = &bench.trees;
    let named = |name: &str| trees.commit_named(name).unwrap();
    git(&bench.checkout, &["tag", "-a", "v1", "-m", "First"]);
    assert_eq!(named("v1"), Some(commit(&bench.checkout, "main")));
    assert_eq!(named("nothing"), None);
    assert_eq!(named("--all"), None);
    fs::write(
        bench.remote.join("refund.rs"),
        "fn refund() { charge(0) }\n",
    )
    .unwrap();
    git(&bench.remote, &["commit", "-q", "-am", "Meanwhile"]);
    assert_eq!(
        named("origin/main~1"),
        Some(commit(&bench.remote, "main~1"))
    );
    assert_eq!(named("origin/main"), Some(commit(&bench.remote, "main")));
    assert_eq!(named("origin/main^"), Some(commit(&bench.remote, "main^")));
}

#[test]
fn a_commit_that_only_the_remote_has_is_brought_and_no_ref_changes() {
    let bench = bench();
    git(&bench.remote, &["checkout", "-q", "-b", "later"]);
    git(
        &bench.remote,
        &["commit", "-q", "--allow-empty", "-m", "Later"],
    );
    let later = commit(&bench.remote, "later");
    let refs = git(&bench.checkout, &["for-each-ref"]);
    assert!(bench.trees.obtain(&later, "origin/main").unwrap());
    assert!(bench.trees.knows(&later).unwrap());
    assert_eq!(git(&bench.checkout, &["for-each-ref"]), refs);
    let nowhere = CommitSha::parse(&"1".repeat(40)).unwrap();
    assert!(!bench.trees.obtain(&nowhere, "origin/main").unwrap());
}

#[test]
fn the_tag_to_start_from_is_the_nearest_that_all_come_after() {
    let bench = bench();
    let dir = &bench.checkout;
    let of = |commits: &[&CommitSha], pattern: &str| {
        let commits: Vec<CommitSha> = commits.iter().copied().cloned().collect();
        bench.trees.tag_before(&commits, pattern).unwrap()
    };
    let old = commit(dir, "main~1");
    let new = commit(dir, "main");
    let one = change(&bench, "one", "main", "one.txt", "one\n");
    let two = change(&bench, "two", "main", "two.txt", "two\n");
    let early = change(&bench, "early", "main~1", "early.txt", "early\n");
    for (tag, at) in [("v1", &old), ("v2", &new), ("v3", &one), ("nightly", &new)] {
        git(
            dir,
            &["update-ref", &format!("refs/tags/{tag}"), at.as_str()],
        );
    }
    assert_eq!(of(&[&one, &two], "v*"), Some(("v2".to_owned(), new)));
    assert_eq!(of(&[&two, &early], "v*"), Some(("v1".to_owned(), old)));
    assert_eq!(of(&[&two], "w*"), None);
}

#[test]
fn what_a_commit_brings_beyond_the_base_is_known() {
    let bench = bench();
    let base = commit(&bench.checkout, "main");
    let low = change(&bench, "low", "main", "low.txt", "low\n");
    let top = change(&bench, "top", "low", "top.txt", "top\n");
    let early = commit(&bench.checkout, "main~1");
    let beyond = |commit| bench.trees.beyond(&base, commit).unwrap();
    assert_eq!(beyond(&early), BTreeSet::new());
    assert_eq!(beyond(&top), BTreeSet::from([low, top.clone()]));
    let orphan = ["commit-tree", "main^{tree}", "-m", "Alone"];
    let orphan = CommitSha::parse(&git(&bench.checkout, &orphan)).unwrap();
    assert!(!bench.trees.are_related(&base, &orphan).unwrap());
}

/// What a check leaves behind is no part of what it checked. What git tracks is.
#[test]
fn a_tree_holds_its_commit_until_a_file_of_it_or_the_commit_changes() {
    let bench = bench();
    let at = commit(&bench.checkout, "main");
    let tree = bench.dir.path().join("runs/candidate");
    bench.trees.open(&tree, &at).unwrap();
    let holds = || bench.trees.still_holds(&tree, &at, Parts::All).unwrap();
    fs::write(tree.join("coverage.xml"), "<coverage/>\n").unwrap();
    assert!(holds());
    fs::write(tree.join("lines.txt"), "one\n").unwrap();
    assert!(!holds());
    git(&tree, &["checkout", "-q", "--", "lines.txt"]);
    assert!(holds());
    git(&tree, &["checkout", "-q", "--detach", "HEAD~1"]);
    assert!(!holds());
}

#[test]
fn a_commit_is_held_by_a_name_of_its_own_until_all_names_of_its_folder_go() {
    let bench = bench();
    let [first, last, _] = three(&bench);
    let made = joined(&bench.trees, &first, &last);
    let refs = || git(&bench.checkout, &["for-each-ref", "--format=%(refname)"]);
    let before = refs();
    bench
        .trees
        .hold("refs/yw/candidates/ab/whole", &made)
        .unwrap();
    bench
        .trees
        .hold("refs/yw/candidates/abc/whole", &made)
        .unwrap();
    bench.trees.let_go_under("refs/yw/candidates/ab/").unwrap();
    let left = format!("{before}\nrefs/yw/candidates/abc/whole");
    assert_eq!(
        refs().lines().collect::<BTreeSet<_>>(),
        left.lines().collect()
    );
}
