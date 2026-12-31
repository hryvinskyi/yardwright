//! The files of a candidate that an older version does not take back, with real git.

use std::fs;

use yw_candidate::{ChangeName, Revision};
use yw_domain::commit::CommitSha;
use yw_domain::paths::PathGlob;
use yw_domain::proposal::{ByHand, ProposalWords};
use yw_run_local::{DoneByHand, done_by_hand};

use crate::assembled_commits::{bench, change, commit};
use crate::trees::{Bench, git};

fn left(glob: &str, what: &str) -> DoneByHand {
    DoneByHand {
        files: vec![PathGlob::parse(glob).unwrap()],
        what: ProposalWords::parse(what).unwrap(),
    }
}

/// What is told of the work that is `left`, when these changes are joined onto `main`.
fn told(bench: &Bench, left: &[DoneByHand], joined: &[(&str, &CommitSha)]) -> Vec<ByHand> {
    let revision = |commit: &CommitSha| Revision::parse(commit.as_str()).unwrap();
    let joined: Vec<_> = joined
        .iter()
        .map(|&(name, commit)| (ChangeName::parse(name).unwrap(), revision(commit)))
        .collect();
    let joined: Vec<_> = joined.iter().map(|(name, at)| (name, at)).collect();
    let base = revision(&commit(&bench.remote, "main"));
    done_by_hand(&bench.trees, left, &base, &joined).unwrap()
}

/// The words of the work, its files with the change of each, and how many more there are.
type InShort<'a> = (&'a str, Vec<(&'a str, &'a str)>, u32);

fn in_short(told: &[ByHand]) -> Vec<InShort<'_>> {
    told.iter()
        .map(|one| {
            let files = one.files.iter();
            let files = files.map(|file| (file.path.as_str(), file.change.as_str()));
            (one.what.as_str(), files.collect(), one.more)
        })
        .collect()
}

#[test]
fn a_file_is_told_with_each_change_that_brings_it_and_not_when_nothing_of_it_is_left() {
    let bench = bench();
    let lines = fs::read_to_string(bench.remote.join("lines.txt")).unwrap();
    let rates = change(&bench, "rates", "main", "rates.sql", "one\n");
    let more = change(&bench, "more", "rates", "rates.sql", "one\ntwo\n");
    let set = change(&bench, "set", "main", "lines.txt", "none\n");
    let back = change(&bench, "back", "set", "lines.txt", &lines);
    let work = [
        left("*.sql", "Restore the database."),
        left("lines.txt", "Print the lines again."),
        left("*.php", "Never."),
    ];
    let joined = [("#1", &rates), ("#3", &set), ("#2", &more), ("#4", &back)];
    assert_eq!(
        in_short(&told(&bench, &work, &joined)),
        [(
            "Restore the database.",
            vec![("rates.sql", "#1"), ("rates.sql", "#2")],
            0
        )]
    );
    assert_eq!(told(&bench, &[], &joined), []);
}

#[test]
fn what_has_no_room_or_no_name_among_the_files_is_counted() {
    let bench = bench();
    let dir = &bench.remote;
    git(dir, &["checkout", "-q", "-B", "many", "main"]);
    for (folder, count) in [("data", 60), ("tables", 41)] {
        fs::create_dir(dir.join(folder)).unwrap();
        for number in 0..count {
            fs::write(dir.join(format!("{folder}/{number:02}")), "").unwrap();
        }
    }
    fs::write(dir.join("back\\slash"), "").unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-q", "-m", "Many"]);
    git(dir, &["checkout", "-q", "main"]);
    git(&bench.checkout, &["fetch", "-q"]);
    let work = [left("data/**", "Data."), left("tables/**", "Tables.")];
    let told = told(&bench, &work, &[("#1", &commit(dir, "many"))]);
    let counts: Vec<_> = told.iter().map(|one| (one.files.len(), one.more)).collect();
    assert_eq!(counts, [(60, 1), (40, 2)]);
}
