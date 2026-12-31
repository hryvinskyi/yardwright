//! How commits stand to each other, asked in real clones.

use std::path::Path;
use std::process::Command;

use tempfile::TempDir;
use yw_code_model::snapshot::Revision;

use super::{Distance, History, Order};
use crate::git::Repo;

fn git(directory: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(directory)
        .args([
            "-c",
            "user.name=Tester",
            "-c",
            "user.email=tests@example.com",
        ])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(args)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{args:?}: {said}");
    String::from_utf8(out.stdout).unwrap().trim().into()
}

/// A repository whose `main` has three commits, and `side` one of its own behind the first.
struct Forked {
    temp: TempDir,
    first: Revision,
    second: Revision,
    main: Revision,
    side: Revision,
}

impl Forked {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("repo");
        std::fs::create_dir(&root).unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        let commit = |name: &str| {
            std::fs::write(root.join(name), name).unwrap();
            git(&root, &["add", "."]);
            git(&root, &["commit", "-q", "-m", name]);
            Revision::parse(&git(&root, &["rev-parse", "HEAD"])).unwrap()
        };
        let (first, second, main) = (commit("a"), commit("b"), commit("c"));
        git(&root, &["checkout", "-q", "-b", "side", first.as_str()]);
        let side = commit("d");
        Self {
            temp,
            first,
            second,
            main,
            side,
        }
    }

    fn repo(&self) -> Repo {
        Repo::discover(&self.temp.path().join("repo")).unwrap()
    }
}

#[test]
fn a_commit_comes_after_before_or_apart_from_a_known_one() {
    let forked = Forked::new();
    let repo = forked.repo();
    let history = History::of(&repo);
    let absent = Revision::parse(&"1".repeat(40)).unwrap();
    let cases = [
        (&forked.main, &forked.main, Order::Same),
        (&forked.first, &forked.main, Order::After),
        (&forked.main, &forked.first, Order::Before),
        (&forked.main, &forked.side, Order::Apart),
        (&absent, &forked.main, Order::Unknown),
    ];
    for (known, one, order) in cases {
        assert_eq!(history.order(known, one).unwrap(), order);
    }
    let apart = Distance {
        ahead: 1,
        behind: 2,
    };
    assert_eq!(history.distance(&forked.side, &forked.main).unwrap(), apart);
}

#[test]
fn a_clone_whose_history_was_cut_off_does_not_say_that_two_commits_went_apart() {
    let forked = Forked::new();
    let shallow = forked.temp.path().join("shallow");
    let origin = forked.temp.path().join("repo");
    git(
        forked.temp.path(),
        &[
            "clone",
            "-q",
            // Git copies a directory whole unless it is told to fetch it as from elsewhere.
            "--no-local",
            "--depth=1",
            "--no-single-branch",
            origin.to_str().unwrap(),
            shallow.to_str().unwrap(),
        ],
    );
    let repo = Repo::discover(&shallow).unwrap();
    let history = History::of(&repo);
    assert!(history.holds(&forked.side).unwrap());
    let order = history.order(&forked.main, &forked.side).unwrap();
    assert_eq!(order, Order::Unknown);
}

#[test]
fn a_branch_left_the_line_at_the_last_commit_that_any_of_its_states_shares() {
    let forked = Forked::new();
    let repo = forked.repo();
    let history = History::of(&repo);
    // One state of the line is behind the place, as a branch that was not fetched for long.
    git(&repo.root, &["checkout", "-q", "-b", "late", "main~1"]);
    std::fs::write(repo.root.join("e"), "e").unwrap();
    git(&repo.root, &["add", "."]);
    git(&repo.root, &["commit", "-q", "-m", "e"]);
    let late = history.revision("late").unwrap();
    let line = [forked.first.clone(), forked.main.clone()];
    let left = history.left_at(&late, &line).unwrap();
    assert_eq!(left, Some(forked.second.clone()));
}

#[test]
fn a_branch_stands_at_what_was_fetched_of_it_and_at_what_follows_that_here() {
    let forked = Forked::new();
    let repo = forked.repo();
    let history = History::of(&repo);
    let fetched = |one: &Revision| {
        let name = "refs/remotes/origin/main";
        git(&repo.root, &["update-ref", name, one.as_str()]);
        history.is_tip("main", &forked.main).unwrap()
    };
    assert!(history.is_tip("main", &forked.main).unwrap());
    assert!(!history.is_tip("main", &forked.second).unwrap());
    assert!(fetched(&forked.second));
    // Somebody else gave the branch another history, and this clone still has the old one.
    assert!(!fetched(&forked.side));
    assert!(history.is_tip("main", &forked.side).unwrap());
}
