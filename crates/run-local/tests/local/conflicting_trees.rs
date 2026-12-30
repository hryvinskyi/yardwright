//! Whether a run's work conflicts with its base, reckoned with real git and without a tree.

use std::fs;
use std::path::Path;

use yw_domain::commit::CommitSha;
use yw_domain::paths::RelPath;
use yw_domain::run::tree_files::TreeFiles;
use yw_run_local::{Conflicts, TreeError};

use crate::trees::{Bench, branch, git, key};

fn write(dir: &Path, files: &[(&str, &str)]) {
    for (file, text) in files {
        let file = dir.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
}

/// Has the base get these `files` at its remote. The checkout does not hear of it.
fn base_gets(bench: &Bench, files: &[(&str, &str)]) {
    write(&bench.remote, files);
    git(&bench.remote, &["add", "."]);
    git(&bench.remote, &["commit", "-q", "-m", "Meanwhile"]);
}

/// A run's work that writes these `files`, in its tree still.
fn work(bench: &Bench, files: &[(&str, &str)]) -> CommitSha {
    let trees = &bench.trees;
    let place = trees.make(&key("r-1"), &branch(), "origin/main").unwrap();
    write(&place.tree, files);
    trees.commit(&place.tree, "Round").unwrap()
}

fn conflicts(bench: &Bench, own: &CommitSha) -> Conflicts {
    bench.trees.conflicts(own, "origin/main").unwrap()
}

fn files(names: &[&str], whole: bool) -> Conflicts {
    let names = names.iter().map(|name| RelPath::parse(name).unwrap());
    Conflicts::In(TreeFiles::new(names.collect(), whole).unwrap())
}

/// The branches of the checkout, and how its own files and those of the run's tree stand.
fn standing(bench: &Bench) -> [String; 4] {
    let tree = bench.dir.path().join("runs/r-1");
    let status = ["status", "--porcelain", "--branch"];
    [
        git(&bench.checkout, &["for-each-ref", "refs/heads"]),
        git(&bench.checkout, &["rev-parse", "HEAD"]),
        git(&bench.checkout, &["status", "--porcelain"]),
        git(&tree, &status),
    ]
}

#[test]
fn the_files_that_conflict_with_the_base_as_it_is_now_are_named_and_nothing_changes() {
    let bench = Bench::new();
    let own = work(
        &bench,
        &[
            ("refund.rs", "fn refund() { skip_zero() }\n"),
            ("облік сум.rs", "fn sums() {}\n"),
            ("alone.rs", "fn alone() {}\n"),
        ],
    );
    let before = standing(&bench);
    base_gets(&bench, &[("other.rs", "fn other() {}\n")]);
    assert_eq!(conflicts(&bench, &own), Conflicts::None);

    base_gets(
        &bench,
        &[
            ("refund.rs", "fn refund() { log() }\n"),
            ("облік сум.rs", "fn sums() { log() }\n"),
        ],
    );
    let both = files(&["refund.rs", "облік сум.rs"], true);
    assert_eq!(conflicts(&bench, &own), both);
    assert_eq!(standing(&bench), before);
}

#[test]
fn a_conflict_in_a_file_that_cannot_be_named_shows_in_the_list_not_being_whole() {
    let bench = Bench::new();
    let odd = r"odd\name.rs";
    let own = work(&bench, &[("refund.rs", "one\n"), (odd, "one\n")]);
    base_gets(&bench, &[("refund.rs", "two\n"), (odd, "two\n")]);
    assert_eq!(conflicts(&bench, &own), files(&["refund.rs"], false));
}

#[test]
fn a_conflict_over_where_a_folder_went_is_one_though_git_names_no_file() {
    let bench = Bench::new();
    let numbered = |of: &str| {
        (1..20)
            .map(|line| format!("{of} {line}\n"))
            .collect::<String>()
    };
    let (fees, taxes) = (numbered("fee"), numbered("tax"));
    base_gets(
        &bench,
        &[("sums/fees.rs", &fees), ("sums/taxes.rs", &taxes)],
    );
    let own = work(&bench, &[("sums/new.rs", "new\n")]);
    git(&bench.remote, &["rm", "-q", "-r", "sums"]);
    base_gets(&bench, &[("one/fees.rs", &fees), ("two/taxes.rs", &taxes)]);
    assert_eq!(conflicts(&bench, &own), Conflicts::Unnamed);
}

/// The merge that brings the base into the run's tree goes by them too.
#[test]
fn the_attributes_of_the_work_say_how_its_files_are_merged() {
    let bench = Bench::new();
    let own = work(
        &bench,
        &[
            (".gitattributes", "refund.rs merge=union\n"),
            ("refund.rs", "one\n"),
        ],
    );
    base_gets(&bench, &[("refund.rs", "two\n")]);
    assert_eq!(conflicts(&bench, &own), Conflicts::None);
}

#[test]
fn work_that_is_not_on_the_machine_is_no_conflict() {
    let bench = Bench::new();
    let absent = CommitSha::parse(&"a".repeat(40)).unwrap();
    let told = bench.trees.conflicts(&absent, "origin/main");
    assert!(matches!(told, Err(TreeError::Refused { .. })), "{told:?}");
}
