//! What is kept between two questions, and what is given up.

use std::fs;

use yw_code_graph::View;
use yw_code_model::answer::Found;

use crate::support::{Checkout, roots, uses};

#[test]
fn only_what_changed_is_parsed_and_callers_follow_it() {
    let checkout = Checkout::of(&[("caller.php", "<?php\nfunction run() { send(); }\n")]);
    let synchronise = || {
        let did = checkout.graph.synchronise(&View::Working).unwrap().did;
        (did.parsed, did.reused, did.removed)
    };
    let calls = |path: &str| format!("caller.php#run calls {path}#send");
    assert_eq!(synchronise(), (1, 0, 0));
    assert_eq!(roots(&checkout.explore("send()")), [""; 0]);

    checkout.write("a.php", "<?php\nfunction send() {}\n");
    assert_eq!(synchronise(), (1, 1, 0));
    assert_eq!(uses(&checkout.explore("send()")), [calls("a.php")]);

    // With a second one the call may lead to either, and is proven for none.
    checkout.write("b.php", "<?php\nfunction send() {}\n");
    assert_eq!(checkout.explore("send()").found(), Found::Ambiguous);
    let may = "caller.php#run may call a.php#send";
    assert_eq!(uses(&checkout.explore("a.php#send")), [may]);

    checkout.remove("a.php");
    assert_eq!(synchronise(), (0, 2, 1));
    let warm = checkout.explore("send()");
    assert_eq!(uses(&warm), [calls("b.php")]);
    assert_eq!(
        checkout.graph.rebuild(&View::Working).unwrap().did.parsed,
        2
    );
    let anew = checkout.explore("send()");
    assert_eq!(anew.result, warm.result);
    assert_eq!(anew.actual.snapshot, warm.actual.snapshot);
}

#[test]
fn pruning_keeps_one_view_and_removes_the_cache_of_earlier_versions() {
    let checkout = Checkout::of(&[("code.php", "<?php\nfunction send() {}\n")]);
    let revision = View::Revision(checkout.commit());
    // An earlier version left its files here. They are neither read nor touched by a question.
    fs::create_dir(checkout.cache()).unwrap();
    let old = [
        "graph-v3.sqlite3",
        "graph-v3.sqlite3-wal",
        "graph-v3.sqlite3-shm",
    ]
    .map(|name| checkout.cache().join(name));
    for file in &old {
        fs::write(file, "an earlier layout").unwrap();
    }
    for view in [&View::Working, &View::Staged, &revision] {
        checkout.graph.synchronise(view).unwrap();
    }
    assert!(old.iter().all(|file| file.exists()));

    let left = checkout.graph.prune(&revision).unwrap().kept;
    assert_eq!(left.files, 1);
    let kept = |view: &View| checkout.graph.status(view).unwrap().kept.is_some();
    assert_eq!(
        [&revision, &View::Working, &View::Staged].map(kept),
        [true, false, false]
    );
    assert!(!old.iter().any(|file| file.exists()));
    assert_eq!(roots(&checkout.explore("send()")), ["code.php#send"]);
}

#[test]
fn a_status_of_nothing_kept_makes_nothing() {
    let checkout = Checkout::of(&[("code.php", "<?php\nfunction send() {}\n")]);
    let status = checkout.graph.status(&View::Working).unwrap();
    assert!(status.kept.is_none() && !status.current);
    assert!(!checkout.cache().exists());
}
