//! Readers and writers at one time.

use yw_code_model::reader::{GraphReader, Resolution};
use yw_code_store::{Store, StoreError};

use crate::support::{Checkout, Kept, Reading, only, path, places, working};

fn synchronise(store: &Store, checkout: &Checkout) {
    store
        .synchronise(&working(), None, checkout, &Reading::default())
        .unwrap();
}

/// A checkout whose two files say the same number.
fn numbered(number: usize) -> Checkout {
    Checkout::of(&[
        ("src/a.rs", &format!("fn a{number}")),
        ("src/b.rs", &format!("fn b{number}\ncall a{number}")),
    ])
}

#[test]
fn a_reader_answers_from_the_view_it_was_opened_on() {
    let kept = Kept::new();
    synchronise(&kept.store, &numbered(1));
    let before = kept.store.reader(&working()).unwrap();

    synchronise(&kept.again(), &numbered(2));

    assert_eq!(places(&before, "a1"), ["src/a.rs#a1"]);
    assert_eq!(places(&before, "b1"), ["src/b.rs#b1"]);
    assert_eq!(places(&before, "a2"), [""; 0]);
    let facts = before.facts(only(&before, "a1").file).unwrap().unwrap();
    assert_eq!(facts.declarations[0].name, "a1");
    let after = kept.store.reader(&working()).unwrap();
    assert_eq!(places(&after, "a2"), ["src/a.rs#a2"]);
    assert_eq!(places(&after, "a1"), [""; 0]);
}

#[test]
fn writers_at_one_time_write_one_after_the_other() {
    let kept = Kept::new();
    std::thread::scope(|scope| {
        for number in 0..4 {
            let kept = &kept;
            // Each opens the store as a process of its own would.
            let file = kept.file();
            scope.spawn(move || {
                let store = Store::open(&file, yw_code_store::Purpose::Machine).unwrap();
                synchronise(&store, &numbered(number));
            });
        }
    });
    let reader = kept.store.reader(&working()).unwrap();
    let last = (0..4)
        .find(|number| !places(&reader, &format!("a{number}")).is_empty())
        .unwrap();
    let names = reader.declarations_starting("", 9).unwrap().rows;
    let names: Vec<_> = names
        .iter()
        .map(|row| row.declaration.name.clone())
        .collect();
    assert_eq!(names, [format!("a{last}"), format!("b{last}")]);
}

#[test]
fn a_new_store_is_opened_as_soon_as_somebody_else_who_opens_it_lets_go() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("graph.sqlite3");
    let other = rusqlite::Connection::open(&file).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    std::thread::scope(|scope| {
        let opening = scope.spawn(|| Store::open(&file, yw_code_store::Purpose::Machine));
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!opening.is_finished(), "{:?}", opening.join());
        other.execute_batch("COMMIT").unwrap();
        opening.join().unwrap().unwrap();
    });
}

#[test]
fn a_writer_that_ends_half_way_leaves_the_view_as_it_was() {
    let kept = Kept::new();
    synchronise(&kept.store, &numbered(1));
    let failing = Reading {
        failing: |file| file == "src/b.rs",
        ..Reading::default()
    };
    let ended = kept
        .store
        .synchronise(&working(), None, &numbered(2), &failing);
    assert!(
        matches!(&ended, Err(StoreError::Extract { path: failed, .. }) if *failed == path("src/b.rs")),
        "{ended:?}"
    );
    let reader = kept.store.reader(&working()).unwrap();
    assert_eq!(places(&reader, "a1"), ["src/a.rs#a1"]);
    assert_eq!(places(&reader, "a2"), [""; 0]);
}

/// What a resolution of the call in `src/b.rs` would say.
fn resolution(reader: &impl GraphReader, name: &str) -> Resolution {
    let call = reader.references_named(name, None, 1).unwrap().rows[0].id();
    Resolution {
        reference: call,
        targets: Vec::new(),
        outside: Vec::new(),
        gaps: Vec::new(),
        used: [].into(),
    }
}

#[test]
fn a_resolution_is_kept_only_when_the_view_is_still_the_one_it_was_made_on() {
    let kept = Kept::new();
    synchronise(&kept.store, &numbered(1));
    let resolved = |name: &str| {
        let reader = kept.store.reader(&working()).unwrap();
        let resolution = resolution(&reader, name);
        reader.resolved(resolution.reference).unwrap().is_some()
    };

    let reader = kept.store.reader(&working()).unwrap();
    reader.keep(&resolution(&reader, "a1")).unwrap();
    assert!(!resolved("a1"), "nothing is written while the reader lives");
    // The view moves on and back again: it has the same files and is another state all the same.
    synchronise(&kept.store, &numbered(2));
    synchronise(&kept.store, &numbered(1));
    assert_eq!(reader.finish().unwrap(), 0);
    assert!(!resolved("a1"));

    let reader = kept.store.reader(&working()).unwrap();
    reader.keep(&resolution(&reader, "a1")).unwrap();
    kept.store.prune(&[]).unwrap();
    synchronise(&kept.store, &numbered(1));
    assert_eq!(
        reader.finish().unwrap(),
        0,
        "a view made anew is another one"
    );
    assert!(!resolved("a1"));

    let reader = kept.store.reader(&working()).unwrap();
    let made = resolution(&reader, "a1");
    reader.keep(&made).unwrap();
    assert_eq!(reader.resolved(made.reference).unwrap(), Some(made));
    assert_eq!(reader.finish().unwrap(), 1);
    assert!(resolved("a1"));
}

#[test]
fn a_resolution_is_given_up_when_somebody_else_is_writing() {
    let kept = Kept::new();
    synchronise(&kept.store, &numbered(1));
    let reader = kept.store.reader(&working()).unwrap();
    reader.keep(&resolution(&reader, "a1")).unwrap();
    let other = kept.database();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    assert_eq!(reader.finish().unwrap(), 0);
    other.execute_batch("COMMIT").unwrap();
}
