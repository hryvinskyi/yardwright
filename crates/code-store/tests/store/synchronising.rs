//! What a synchronisation reads, parses and replaces.

use std::sync::Mutex;

use yw_code_model::reader::{GapScope, GraphReader, Resolution};
use yw_code_model::snapshot::Layer;
use yw_code_store::{Reader, Reanalysis, Reason, StoreError, SyncReport, ViewName};

use crate::support::{Checkout, Kept, Reading, path, places, revision, view, working};

fn three() -> Checkout {
    Checkout::of(&[
        ("src/a.rs", "fn send"),
        ("src/b.rs", "fn carry"),
        ("src/c.py", "fn draw"),
    ])
}

#[test]
fn only_what_changed_is_read_and_only_what_is_not_known_is_parsed() {
    let kept = Kept::new();
    let mut checkout = three();
    let synchronise = |checkout: &Checkout| {
        let report = kept
            .store
            .synchronise(&working(), None, checkout, &Reading::default())
            .unwrap();
        (report.parsed, report.reused, checkout.take_read())
    };
    assert_eq!(
        synchronise(&checkout),
        (
            3,
            0,
            vec!["src/a.rs".into(), "src/b.rs".into(), "src/c.py".into()]
        )
    );
    assert_eq!(synchronise(&checkout), (0, 3, vec![]));

    checkout.write("src/b.rs", "fn carry_out");
    assert_eq!(synchronise(&checkout), (1, 2, vec!["src/b.rs".into()]));
    let reader = kept.store.reader(&working()).unwrap();
    assert_eq!(places(&reader, "carry"), [""; 0]);
    assert_eq!(places(&reader, "carry_out"), ["src/b.rs#carry_out"]);
    assert_eq!(places(&reader, "send"), ["src/a.rs#send"]);

    checkout.touched.insert("src/a.rs".into(), 1);
    assert_eq!(synchronise(&checkout), (0, 3, vec!["src/a.rs".into()]));
    assert_eq!(synchronise(&checkout), (0, 3, vec![]));
}

#[test]
fn a_file_goes_moves_and_comes_back_with_what_it_declares() {
    let kept = Kept::new();
    let mut checkout = three();
    let synchronise = |checkout: &Checkout| {
        kept.store
            .synchronise(&working(), None, checkout, &Reading::default())
            .unwrap()
    };
    synchronise(&checkout);

    let text = checkout.remove("src/a.rs");
    let report = synchronise(&checkout);
    assert_eq!((report.removed, report.parsed), (1, 0));
    let reader = kept.store.reader(&working()).unwrap();
    assert_eq!(places(&reader, "send"), [""; 0]);
    assert_eq!(reader.file(&path("src/a.rs")).unwrap(), None);
    assert_eq!(places(&reader, "carry"), ["src/b.rs#carry"]);
    drop(reader);

    checkout.write("src/a.rs", &text);
    let report = synchronise(&checkout);
    assert_eq!(
        (report.removed, report.parsed),
        (0, 0),
        "it was parsed before"
    );
    let reader = kept.store.reader(&working()).unwrap();
    assert_eq!(places(&reader, "send"), ["src/a.rs#send"]);
    drop(reader);

    let text = checkout.remove("src/a.rs");
    checkout.write("src/z.rs", &text);
    let report = synchronise(&checkout);
    assert_eq!((report.removed, report.parsed), (1, 1));
    let reader = kept.store.reader(&working()).unwrap();
    assert_eq!(places(&reader, "send"), ["src/z.rs#send"]);
}

#[test]
fn files_that_change_while_they_are_read_leave_the_view_as_it_was() {
    let kept = Kept::new();
    let mut checkout = three();
    let reading = Reading::default();
    kept.store
        .synchronise(&working(), None, &checkout, &reading)
        .unwrap();
    checkout.write("src/a.rs", "fn deliver");
    checkout.write("src/b.rs", "fn fetch");

    checkout.moving = Some("src/b.rs".into());
    let first = kept
        .store
        .synchronise(&working(), None, &checkout, &reading);
    checkout.moving = None;
    checkout.take_read();
    checkout.moves_after = Some(1);
    let second = kept
        .store
        .synchronise(&working(), None, &checkout, &reading);

    // Somebody else writes the same view meanwhile, so that its files are read once more, and it is then
    // that they change.
    checkout.take_read();
    checkout.moves_after = Some(2);
    let other = kept.again();
    let elsewhere = move || {
        let mut touched = three();
        touched.touched.insert("src/c.py".into(), 1);
        other
            .synchronise(&working(), None, &touched, &Reading::default())
            .unwrap();
    };
    let interrupted = Reading {
        meanwhile: Mutex::new(Some(Box::new(elsewhere))),
        ..Reading::default()
    };
    let third = kept
        .store
        .synchronise(&working(), None, &checkout, &interrupted);

    for refused in [first, second, third] {
        assert!(matches!(refused, Err(StoreError::Moved)), "{refused:?}");
    }
    let reader = kept.store.reader(&working()).unwrap();
    assert_eq!(places(&reader, "send"), ["src/a.rs#send"]);
    assert_eq!(places(&reader, "deliver"), [""; 0]);
}

/// Makes the facts of a view ones that nobody parsed here, as those are that came from elsewhere.
fn forget_that_it_was_parsed(kept: &Kept) {
    kept.database().execute("DELETE FROM parsed", []).unwrap();
}

#[test]
fn a_base_lends_the_facts_of_the_files_that_are_the_same_in_it() {
    let base = view("local", ViewName::Base(revision('a')));
    let kept = Kept::new();
    let mut checkout = three();
    kept.store
        .synchronise(&base, None, &checkout, &Reading::default())
        .unwrap();
    forget_that_it_was_parsed(&kept);
    checkout.write("src/b.rs", "fn carry_out");

    let report = kept
        .store
        .synchronise(&working(), Some(&base), &checkout, &Reading::default())
        .unwrap();
    assert_eq!((report.from_base, report.parsed, report.reused), (2, 1, 0));
    let again = kept
        .store
        .synchronise(&working(), Some(&base), &checkout, &Reading::default())
        .unwrap();
    assert_eq!((again.from_base, again.parsed, again.reused), (2, 0, 1));

    let alone = kept
        .store
        .synchronise(&working(), None, &checkout, &Reading::default())
        .unwrap();
    assert_eq!((alone.from_base, alone.parsed, alone.reused), (0, 2, 1));
}

#[test]
fn a_base_lends_nothing_that_other_rules_made_and_nothing_to_another_project() {
    let base = view("local", ViewName::Base(revision('a')));
    let kept = Kept::new();
    let checkout = three();
    kept.store
        .synchronise(&base, None, &checkout, &Reading::default())
        .unwrap();
    forget_that_it_was_parsed(&kept);

    let newer = Reading {
        rust: "2",
        ..Reading::default()
    };
    let report = kept
        .store
        .synchronise(&working(), Some(&base), &checkout, &newer)
        .unwrap();
    assert_eq!((report.from_base, report.parsed), (1, 2), "only the Python");

    let elsewhere = view("other", ViewName::Working);
    let refused = kept
        .store
        .synchronise(&elsewhere, Some(&base), &checkout, &Reading::default());
    assert!(matches!(refused, Err(StoreError::OtherShelf)));
}

#[test]
fn a_view_says_which_code_it_is_of_and_what_was_done_last() {
    let kept = Kept::new();
    assert_eq!(kept.store.status(&working()).unwrap(), None);
    assert!(matches!(
        kept.store.reader(&working()),
        Err(StoreError::NoView)
    ));
    let mut checkout = three();
    let synchronise = |checkout: &Checkout| {
        kept.store
            .synchronise(&working(), None, checkout, &Reading::default())
            .unwrap();
        kept.store.status(&working()).unwrap().unwrap()
    };
    let first = synchronise(&checkout);
    assert_eq!(first.files, 3);
    assert_eq!(first.version.layer, Layer::Working);
    assert_eq!(first.version.revision, revision('a'));
    assert_eq!(first.version.snapshot, first.inputs.identity());
    assert_eq!(
        first.last,
        SyncReport {
            parsed: 3,
            reanalysed: vec![Reanalysis {
                reason: Reason::Changed,
                files: 3
            }],
            ..SyncReport::default()
        }
    );
    checkout.write("src/a.rs", "fn deliver");
    let second = synchronise(&checkout);
    assert_ne!(second.version.snapshot, first.version.snapshot);
    checkout.write("src/a.rs", "fn send");
    let third = synchronise(&checkout);
    assert_eq!(third.version.snapshot, first.version.snapshot);
}

/// Whether a reader has an answer to a question about `src/a.rs`, and it is the right one.
type Answers = fn(&Reader) -> bool;

#[test]
fn a_rebuild_makes_whatever_is_damaged_anew() {
    let checkout = Checkout::of(&[("src/a.rs", "fn send\nuse mail::push\nbroken\ncall send")]);
    let damages: [(&str, &str, Answers); 9] = [
        ("the facts", "UPDATE facts SET text = x'0102'", |reader| {
            let file = reader.file(&path("src/a.rs")).unwrap().unwrap().file.id;
            let facts = reader.facts(file);
            facts.is_ok_and(|facts| facts.unwrap().declarations[0].name == "send")
        }),
        (
            "what is told of the file as a whole",
            "UPDATE outlines SET lines = '?'",
            |reader| reader.file(&path("src/a.rs")).is_ok(),
        ),
        (
            "the declarations",
            "UPDATE declarations SET declaration = x'0102'",
            |reader| reader.declarations_named("send", 9).is_ok(),
        ),
        ("the words", "DELETE FROM words", |reader| {
            let found = reader.search(&["send".to_owned()], 9).unwrap();
            found.len() == 1
        }),
        (
            "the references",
            "UPDATE refs SET rows = x'0102'",
            |reader| reader.references_named("send", None, 9).is_ok(),
        ),
        (
            "the imports",
            "UPDATE imports SET import = x'0102'",
            |reader| {
                let file = reader.file(&path("src/a.rs")).unwrap().unwrap().file.id;
                reader.imports(file).is_ok()
            },
        ),
        ("the gaps", "UPDATE gaps SET gap = '?'", |reader| {
            reader.gaps(GapScope::Everything, 9).is_ok()
        }),
        (
            "the skeleton",
            "UPDATE skeletons SET skeleton = x'0102'",
            |reader| {
                let file = reader.file(&path("src/a.rs")).unwrap().unwrap().file.id;
                reader.skeleton(file).is_ok()
            },
        ),
        (
            "what was resolved",
            "UPDATE kept SET resolution = '?'",
            |reader| {
                let calls = reader.references_named("send", None, 9).unwrap();
                reader.resolved(calls.rows[0].id()).is_ok()
            },
        ),
    ];
    let mut left = Vec::new();
    for (what, damage, answers) in damages {
        let kept = Kept::new();
        kept.store
            .synchronise(&working(), None, &checkout, &Reading::default())
            .unwrap();
        let reader = kept.store.reader(&working()).unwrap();
        let resolution = Resolution {
            reference: reader.references_named("send", None, 9).unwrap().rows[0].id(),
            targets: Vec::new(),
            outside: Vec::new(),
            gaps: Vec::new(),
            used: [].into(),
        };
        reader.keep(&resolution).unwrap();
        assert_eq!(reader.finish().unwrap(), 1);
        let answers = || answers(&kept.store.reader(&working()).unwrap());
        assert!(answers(), "{what}");
        kept.database().execute_batch(damage).unwrap();
        assert!(!answers(), "{what}: nothing is damaged");

        let rebuilt = kept
            .store
            .rebuild(&working(), &checkout, &Reading::default(), &[]);
        assert_eq!(rebuilt.unwrap().parsed, 1, "{what}");

        if !answers() {
            left.push(what);
        }
    }
    assert_eq!(left, [""; 0], "it is damaged still");
}
