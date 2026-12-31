//! The working tree, the staging area and a commit are views of their own, and so are two checkouts.

use std::fs;

use yw_code_graph::{Error, Graph, View};
use yw_code_languages::Languages;
use yw_code_model::snapshot::Layer;

use crate::support::{Checkout, links, roots, uses};

const CARGO: (&str, &str) = (
    "Cargo.toml",
    "[package]\nname = \"post\"\nversion = \"0.1.0\"\n",
);

#[test]
fn each_view_has_its_own_files_and_says_which_code_it_is_of() {
    let checkout = Checkout::of(&[CARGO, ("src/lib.rs", "pub fn committed() {}\n")]);
    // A repository without a commit has a working tree already.
    assert_eq!(
        roots(&checkout.explore("committed()")),
        ["src/lib.rs#committed"]
    );
    let base = checkout.commit();
    checkout.write("src/lib.rs", "pub fn staged() {}\n");
    checkout.git(&["add", "src/lib.rs"]);
    checkout.write("src/lib.rs", "pub fn on_disk() {}\n");

    let revision = View::Revision("HEAD".into());
    for (view, layer, name) in [
        (&View::Working, Layer::Working, "on_disk"),
        (&View::Staged, Layer::Staged, "staged"),
        (&revision, Layer::Revision, "committed"),
    ] {
        for asked in ["on_disk", "staged", "committed"] {
            let answer = checkout.explore_in(view, &format!("{asked}()"));
            assert_eq!(answer.result.roots.len(), usize::from(asked == name));
            assert_eq!(answer.actual.layer, layer);
            assert_eq!(answer.actual.revision.as_str(), base);
        }
        assert!(checkout.graph.status(view).unwrap().current);
    }

    checkout.write("src/lib.rs", "pub fn again() {}\n");
    assert!(!checkout.graph.status(&View::Working).unwrap().current);
    assert!(checkout.graph.status(&View::Staged).unwrap().current);
    let nowhere = View::Revision("no-such-revision".into());
    assert!(matches!(
        checkout.graph.synchronise(&nowhere),
        Err(Error::Revision)
    ));
}

#[test]
fn a_file_with_two_sides_of_a_merge_is_refused_in_the_staging_area() {
    let checkout = Checkout::of(&[CARGO, ("src/lib.rs", "pub fn first() {}\n")]);
    checkout.commit();
    checkout.git(&["checkout", "-q", "-b", "side"]);
    checkout.write("src/lib.rs", "pub fn second() {}\n");
    checkout.commit();
    checkout.git(&["checkout", "-q", "-"]);
    checkout.write("src/lib.rs", "pub fn third() {}\n");
    checkout.commit();
    checkout.git(&["read-tree", "-m", "HEAD~1", "HEAD", "side"]);
    assert!(matches!(
        checkout.graph.synchronise(&View::Staged),
        Err(Error::Unmerged)
    ));
    assert_eq!(roots(&checkout.explore("third()")), ["src/lib.rs#third"]);
}

#[test]
fn a_checkout_has_one_key_wherever_it_is_asked_and_no_other_has_it() {
    let one = Checkout::of(&[("code.php", "<?php\nfunction private_one() {}\n")]);
    let other = Checkout::of(&[("code.php", "<?php\nfunction private_other() {}\n")]);
    let key = |checkout: &Checkout| yw_code_graph::worktree_key(&checkout.root).unwrap();
    assert_ne!(key(&one), key(&other));
    let below = one.root.join("below");
    fs::create_dir(&below).unwrap();
    assert_eq!(yw_code_graph::worktree_key(&below).unwrap(), key(&one));

    // A work tree beside the first one has the same Git directory above it and other files.
    one.commit();
    let beside = one.temp.path().join("beside");
    one.git(&["worktree", "add", "-q", beside.to_str().unwrap()]);
    assert_ne!(yw_code_graph::worktree_key(&beside).unwrap(), key(&one));
}

#[test]
fn without_a_directory_nothing_is_written_and_everything_is_answered() {
    let checkout = Checkout::of(&[(
        "code.php",
        "<?php\nfunction send() {}\nfunction run() { send(); }\n",
    )]);
    let base = checkout.commit();
    let before = names_in(&checkout);
    let graph = Graph::open(&checkout.root, None, Languages::standard()).unwrap();
    let asking = yw_code_graph::Asking::default();
    let answer = graph.explore(&View::Working, "send()", &asking).unwrap();
    assert_eq!(uses(&answer), ["code.php#run calls code.php#send"]);
    checkout.write(
        "code.php",
        "<?php\nfunction send($to) {}\nfunction run() { send(); }\n",
    );
    let impact = graph.impact(&base, &View::Working, &asking).unwrap();
    assert_eq!(impact.result.consumers.len(), 1);
    assert_eq!(names_in(&checkout), before);
}

/// What stands beside and in the checkout, without what is Git's own.
fn names_in(checkout: &Checkout) -> Vec<String> {
    let mut names: Vec<_> = [checkout.temp.path(), &checkout.root]
        .into_iter()
        .flat_map(|directory| fs::read_dir(directory).unwrap())
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn questions_at_one_time_parse_a_change_once_and_answer_from_one_whole_view() {
    let checkout = Checkout::of(&[("lib.ts", "export function load() {}\n")]);
    checkout.graph.synchronise(&View::Working).unwrap();
    checkout.write(
        "user.ts",
        "import { load } from './lib';\nexport function start() { load(); }\n",
    );
    let answers = std::thread::scope(|scope| {
        let ask = || {
            let graph = checkout.graph.clone();
            let asking = yw_code_graph::Asking::default();
            graph
                .explore(&View::Working, "lib.ts#load", &asking)
                .unwrap()
        };
        [scope.spawn(ask), scope.spawn(ask)].map(|one| one.join().unwrap())
    });
    assert_eq!(answers[0].actual.snapshot, answers[1].actual.snapshot);
    for answer in &answers {
        assert!(
            links(answer).contains(&"user.ts#start calls lib.ts#load".to_owned()),
            "{:?}",
            links(answer)
        );
    }
    let kept = checkout.graph.status(&View::Working).unwrap().kept.unwrap();
    assert_eq!((kept.last.parsed, kept.last.reused), (1, 1));
}
