//! The views of commits, of which only those stay that were asked about last.

use yw_code_store::{ViewKey, ViewName};

use crate::support::{Checkout, Kept, Reading, revision, view, working};

fn commit(digit: char) -> ViewKey {
    view("local", ViewName::Revision(revision(digit)))
}

#[test]
fn of_the_views_of_commits_those_stay_that_were_asked_about_last_and_those_that_are_named() {
    let kept = Kept::new();
    let synchronise = |key: &ViewKey, digit: char| {
        let checkout = Checkout {
            commit: Some(digit),
            ..Checkout::of(&[("src/a.rs", "fn send")])
        };
        kept.store
            .synchronise(key, None, &checkout, &Reading::default())
            .unwrap();
    };
    let others = [
        working(),
        view("local", ViewName::Staged),
        view("local", ViewName::Base(revision('c'))),
        view("other", ViewName::Revision(revision('c'))),
    ];
    for other in &others {
        synchronise(other, 'c');
    }
    for digit in ['a', 'b', 'c', 'd'] {
        synchronise(&commit(digit), digit);
    }
    // It is the oldest one, and nothing of it changed since.
    synchronise(&commit('a'), 'a');

    let forget = |newest: usize, besides: &[ViewKey]| {
        let shelf = working().shelf;
        kept.store.forget_revisions(&shelf, newest, besides)
    };
    let is_kept = |key: &ViewKey| kept.store.status(key).unwrap().is_some();
    let left = || {
        let mut digits = vec!['a', 'b', 'c', 'd'];
        digits.retain(|digit| is_kept(&commit(*digit)));
        digits
    };
    assert_eq!(forget(2, &[commit('b')]).unwrap(), 1);
    assert_eq!(left(), ['a', 'b', 'd']);
    // One that is named and among the last ones makes no room for another.
    assert_eq!(forget(2, &[commit('a')]).unwrap(), 1);
    assert_eq!(left(), ['a', 'd']);
    assert!(others.iter().all(is_kept));
}
