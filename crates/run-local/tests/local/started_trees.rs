//! The trees of runs that begin from work that is there already, made with real git.

use std::fs;
use std::path::{Path, PathBuf};

use yw_domain::commit::CommitSha;
use yw_domain::radar::BranchName;
use yw_run::{StartCommit, Workplace};
use yw_run_local::{BranchPlace, StartBranch, TreeError, TreeStart, branch_at};

use crate::trees::{Bench, branch, git, key};

fn at(dir: &Path, name: &str) -> CommitSha {
    CommitSha::parse(&git(dir, &["rev-parse", name])).unwrap()
}

/// Has Bob add `file` in a commit that says `message` and push it to the branch `name`, from a checkout
/// of his own. Answers the commit.
pub(crate) fn bob_pushes(bench: &Bench, name: &str, file: &str, message: &str) -> CommitSha {
    let bob = bench.dir.path().join("bob");
    if !bob.exists() {
        let remote = bench.remote.to_str().unwrap();
        git(bench.dir.path(), &["clone", "-q", remote, "bob"]);
        git(&bob, &["config", "user.name", "Bob"]);
        git(&bob, &["config", "user.email", "bob@example.com"]);
        git(&bob, &["switch", "-q", "-c", name]);
    }
    fs::write(bob.join(file), "fn bobs() {}\n").unwrap();
    git(&bob, &["add", "."]);
    git(&bob, &["commit", "-q", "-m", message]);
    git(
        &bob,
        &["push", "-q", "origin", &format!("HEAD:refs/heads/{name}")],
    );
    at(&bob, "HEAD")
}

/// What the base gets beside the branches.
fn base_moves(bench: &Bench) {
    let more = ["commit", "-q", "--allow-empty", "-m", "Elsewhere"];
    git(&bench.remote, &more);
}

/// Two commits of Bob's on the branch of a pull request, which the checkout has got.
fn pull_request(bench: &Bench) -> (CommitSha, CommitSha) {
    let name = branch();
    let first = bob_pushes(bench, name.as_str(), "zero.rs", "Zero");
    let shown = bob_pushes(bench, name.as_str(), "one.rs", "One");
    bring(bench, &name, &shown);
    (first, shown)
}

pub(crate) fn bring(bench: &Bench, name: &BranchName, commit: &CommitSha) {
    let reference = format!("refs/heads/{name}");
    let brought = bench.trees.bring_commit("origin/main", &reference, commit);
    brought.unwrap();
}

/// The start of a run that goes on in the branch `name`, whose pull request shows `shown`.
pub(crate) fn going_on<'a>(name: &'a BranchName, shown: &'a CommitSha) -> TreeStart<'a> {
    TreeStart {
        base: "origin/main",
        branch: StartBranch::OfPull { name, shown },
        is_pushed: true,
    }
}

fn by_the_exact_name(name: &BranchName) -> TreeStart<'_> {
    TreeStart {
        base: "origin/main",
        branch: StartBranch::Exact { name, from: None },
        is_pushed: true,
    }
}

/// A worktree of the pool, on no branch.
fn prepared(bench: &Bench) -> PathBuf {
    let tree = bench.dir.path().join("prepared");
    let path = tree.to_str().unwrap();
    let add = ["worktree", "add", "-q", "--detach", path, "main"];
    git(&bench.checkout, &add);
    tree
}

fn refs(bench: &Bench) -> String {
    git(&bench.checkout, &["for-each-ref"])
}

#[test]
fn the_branch_of_a_pull_request_is_taken_as_the_pull_request_shows_it_unless_it_holds_more() {
    for state in ["absent", "there", "behind", "has its own"] {
        let bench = Bench::new();
        let forked = at(&bench.remote, "main");
        let (first, shown) = pull_request(&bench);
        base_moves(&bench);
        let of_the_first = format!("{first}^{{tree}}");
        let own = ["commit-tree", "-p", first.as_str(), "-m", "Alice's"];
        let own = git(&bench.checkout, &[&own[..], &[&of_the_first]].concat());
        let here = match state {
            "there" => Some(shown.as_str()),
            "behind" => Some(first.as_str()),
            "has its own" => Some(own.as_str()),
            _ => None,
        };
        let name = branch();
        if let Some(here) = here {
            git(&bench.checkout, &["branch", name.as_str(), here]);
        }

        let start = going_on(&name, &shown);
        let planned = bench.trees.reserve(&key("r-1"), &start);
        let still = branch_at(&bench.checkout, &name).unwrap();
        assert_eq!(still.as_ref().map(CommitSha::as_str), here, "{state}");
        if state == "has its own" {
            let Err(TreeError::HasOwnCommits { branch, commits }) = planned else {
                panic!("{planned:?}");
            };
            assert_eq!((branch, commits), (name, 1));
            continue;
        }
        let place = Workplace {
            tree: bench.dir.path().join("runs/r-1"),
            branch: name.clone(),
            base: forked,
            from: Some(StartCommit::Shown(shown.clone())),
        };
        assert_eq!(planned.unwrap(), place, "{state}");
        // A run that was cut off makes the tree that it planned once more.
        for _ in 0..2 {
            bench.trees.materialize(&place, &start).unwrap();
            assert_eq!(at(&place.tree, "HEAD"), shown, "{state}");
            assert_eq!(bench.trees.head(&place).unwrap(), shown, "{state}");
        }
    }
}

#[test]
fn a_prepared_worktree_goes_on_in_the_branch_of_a_pull_request() {
    let bench = Bench::new();
    let (first, shown) = pull_request(&bench);
    let name = branch();
    git(&bench.checkout, &["branch", name.as_str(), first.as_str()]);
    let tree = prepared(&bench);

    let start = going_on(&name, &shown);
    let place = bench.trees.use_prepared(&tree, &start).unwrap();
    assert_eq!((&place.tree, &place.branch), (&tree, &name));
    assert_eq!(place.from, Some(StartCommit::Shown(shown.clone())));
    assert_eq!(bench.trees.head(&place).unwrap(), shown);
}

#[test]
fn no_run_goes_on_in_a_branch_that_is_open_in_another_worktree() {
    let bench = Bench::new();
    let (first, shown) = pull_request(&bench);
    let name = branch();
    let alices = bench.dir.path().join("alices");
    let add = ["worktree", "add", "-q", "-b", name.as_str()];
    let path = alices.to_str().unwrap();
    git(
        &bench.checkout,
        &[&add[..], &[path, first.as_str()]].concat(),
    );
    let before = refs(&bench);

    let refused = bench.trees.reserve(&key("r-1"), &going_on(&name, &shown));
    let error = refused.unwrap_err();
    let told = error.diagnostic();
    assert!(!told.contains("alices"), "a path of this machine: {told}");
    let TreeError::OpenElsewhere { branch, tree } = error else {
        panic!("{error:?}");
    };
    assert_eq!(branch, name);
    assert_eq!(tree.canonicalize().unwrap(), alices.canonicalize().unwrap());
    assert_eq!((refs(&bench), at(&alices, "HEAD")), (before, first));
}

#[test]
fn a_name_that_a_person_chose_is_refused_where_it_is_taken_and_gets_no_number() {
    for (taken, place) in [
        ("alice/42-refund", BranchPlace::Here),
        (
            "alice/42-refund/zero",
            BranchPlace::Remote("origin".to_owned()),
        ),
    ] {
        let bench = Bench::new();
        if place == BranchPlace::Here {
            git(&bench.checkout, &["branch", taken]);
        } else {
            bob_pushes(&bench, taken, "zero.rs", "Zero");
        }
        let before = refs(&bench);
        let name = branch();
        let start = by_the_exact_name(&name);
        let tree = prepared(&bench);
        for refused in [
            bench.trees.reserve(&key("r-1"), &start),
            bench.trees.use_prepared(&tree, &start),
        ] {
            let Err(TreeError::NameTaken { wanted, by, at }) = refused else {
                panic!("{refused:?}");
            };
            assert_eq!((&wanted, by.as_str(), &at), (&name, taken, &place));
        }
        assert_eq!(refs(&bench), before, "{taken}");
    }
}

#[test]
fn only_a_branch_that_is_pushed_needs_a_remote_that_answers() {
    let bench = Bench::new();
    let gone = bench.dir.path().join("gone");
    let gone = ["remote", "set-url", "origin", gone.to_str().unwrap()];
    git(&bench.checkout, &gone);
    let name = branch();
    let free = StartBranch::Free {
        name: &name,
        from: None,
    };
    let exact = StartBranch::Exact {
        name: &name,
        from: None,
    };
    let had = |branch, is_pushed| {
        let base = "main";
        let start = TreeStart {
            base,
            branch,
            is_pushed,
        };
        let place = bench.trees.reserve(&key("r-1"), &start);
        place.map(|place| place.branch.to_string())
    };
    for branch in [free, exact] {
        assert_eq!(had(branch, false).unwrap(), name.as_str());
        assert!(had(branch, true).is_err(), "{branch:?}");
    }

    // What the checkout has stands in the way of either.
    git(&bench.checkout, &["branch", name.as_str()]);
    assert_eq!(had(free, false).unwrap(), format!("{name}-2"));
    let taken = had(exact, false);
    let is_here = |at: &BranchPlace| *at == BranchPlace::Here;
    assert!(
        matches!(&taken, Err(TreeError::NameTaken { at, .. }) if is_here(at)),
        "{taken:?}"
    );
}

/// Git makes the branch before its tree, and a run writes down where it works after both.
#[test]
fn a_start_that_was_cut_off_goes_on_with_the_branch_it_made() {
    let bench = Bench::new();
    let bobs = BranchName::parse("bob/7-zero").unwrap();
    let shown = bob_pushes(&bench, bobs.as_str(), "zero.rs", "Zero");
    bring(&bench, &bobs, &shown);
    let name = branch();
    let start = TreeStart {
        base: "origin/main",
        branch: StartBranch::Free {
            name: &name,
            from: Some(&StartCommit::Shown(shown.clone())),
        },
        is_pushed: true,
    };
    let place = bench.trees.reserve(&key("r-1"), &start).unwrap();
    git(&bench.checkout, &["branch", name.as_str(), shown.as_str()]);
    bench.trees.materialize(&place, &start).unwrap();
    assert_eq!(bench.trees.head(&place).unwrap(), shown);

    let other = BranchName::parse("alice/43-one").unwrap();
    let start = by_the_exact_name(&other);
    let tree = prepared(&bench);
    let place = bench.trees.use_prepared(&tree, &start).unwrap();
    assert_eq!(bench.trees.use_prepared(&tree, &start).unwrap(), place);
}

#[test]
fn a_commit_is_brought_from_the_remote_only_while_it_is_the_one_that_was_seen() {
    let bench = Bench::new();
    let asked = "refs/pull/12/head";
    let shown = bob_pushes(&bench, "bob/7-zero", "zero.rs", "Zero");
    git(&bench.remote, &["update-ref", asked, shown.as_str()]);
    let before = refs(&bench);
    let bring = |reference: &str, seen: &CommitSha| {
        let brought = bench.trees.bring_commit("origin/main", reference, seen);
        assert_eq!(refs(&bench), before);
        brought
    };

    let earlier = at(&bench.remote, "main");
    for (reference, now) in [(asked, Some(&shown)), ("refs/pull/13/head", None)] {
        let Err(TreeError::Moved { seen, is }) = bring(reference, &earlier) else {
            panic!("{reference} is not at that commit");
        };
        assert_eq!((&seen, is.as_ref()), (&earlier, now));
    }
    bring(asked, &shown).unwrap();
    assert_eq!(
        git(&bench.checkout, &["cat-file", "-t", shown.as_str()]),
        "commit"
    );
}
