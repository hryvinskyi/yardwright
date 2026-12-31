//! A return that an earlier stretch of a run left undone, once the run's branch is in a tree again.

use yw_run::{BackRequest, GoingBack, PutBack};
use yw_run_local::going_on_back;

use super::round_returns::{back_after, factory};
use super::*;

#[test]
fn a_return_begins_from_what_was_saved_after_it_was_cut_off_unless_it_was_done() {
    let factory = factory();
    let progress = factory.work();
    let place = progress.run.workplace().unwrap();
    let trees = &factory.bench.trees;
    let head = || trees.head(place).unwrap();
    let to = place.base.clone();
    let going = |from: &CommitSha| GoingBack {
        request: BackRequest::try_from(back_after(1, true)).unwrap(),
        from: from.clone(),
        put_back: Some(PutBack {
            to: to.clone(),
            message: "Bring the files back".to_owned(),
        }),
    };
    let first = head();
    let now = |going: &GoingBack| going_on_back(trees, place, going).unwrap().from;
    assert_eq!(now(&going(&first)), first, "nothing was done");

    // The process fell between two files, and the end of the run saved what was there.
    fs::write(place.tree.join("half.rs"), "half").unwrap();
    let saved = trees.rescue(place, "Work left").unwrap();
    assert_eq!(now(&going(&first)), saved);

    let going = going(&saved);
    let PutBack { to, message } = going.put_back.as_ref().unwrap();
    trees.go_back_to(place, &saved, to, message).unwrap();
    assert_ne!(head(), saved);
    assert_eq!(now(&going), saved, "it is done, and not to be done twice");
}
