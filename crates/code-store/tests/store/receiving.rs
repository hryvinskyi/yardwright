//! What an archive takes of a publication, and what it does not.

use std::sync::Barrier;

use yw_code_model::digest::Digest;
use yw_code_model::facts::CanonicalFacts;
use yw_code_model::publication::{
    ArchiveError, AskedKind, Checked, FactsPart, FileEntry, MOST_FILES, MOST_PUBLICATION_BYTES,
    Moment, Pack, PackKind, PackRows, PackSummary, PublicationId, SnapshotArchive, StateRefused,
};

use crate::support::{
    Archive, Checkout, Endless, Machine, branch, main_branch, path, publisher, shelf,
};

fn machine() -> Machine {
    Machine::at('a', &[("src/a.rs", "fn send"), ("src/b.rs", "call send")])
}

#[test]
fn a_publisher_has_two_publications_of_a_repository_open_at_most() {
    let archive = Archive::new();
    let machine = machine();
    let begin = |by: &str, project: &str, name: &str| {
        let new = machine.announce(branch(name), None);
        archive
            .store
            .begin(&shelf(project), &publisher(by), &new, Moment(0))
    };
    let first = begin("alice", "team", "one").unwrap();
    begin("alice", "team", "two").unwrap();
    let third = || begin("alice", "team", "three");
    assert!(matches!(third(), Err(ArchiveError::TooManyOpen)));
    assert_eq!(begin("alice", "team", "one").unwrap().id, first.id);
    begin("bob", "team", "three").unwrap();
    begin("alice", "other", "three").unwrap();
    archive.store.abandon(&first.id, Moment(1)).unwrap();
    third().unwrap();
}

#[test]
fn an_announcement_over_the_limits_opens_no_publication() {
    let archive = Archive::new();
    let mut new = machine().announce(main_branch(), None);
    let summary = PackSummary {
        packs: 9,
        rows: MOST_FILES + 1,
        digest: Digest::of(b"files"),
    };
    new.manifest.packs.insert(PackKind::Files, summary);
    let begun = archive
        .store
        .begin(&shelf("team"), &publisher("alice"), &new, Moment(0));
    assert!(
        matches!(begun, Err(ArchiveError::Announced(_))),
        "{begun:?}"
    );
    assert_eq!(archive.store.publications(&shelf("team")).unwrap(), []);
}

/// Facts that nobody of this repository has.
fn foreign() -> CanonicalFacts {
    let checkout = Checkout::of(&[("src/z.rs", "fn foreign")]);
    checkout.facts()[0].1.canonical().unwrap()
}

#[test]
fn a_pack_that_does_not_belong_to_the_publication_is_refused_and_leaves_nothing() {
    let archive = Archive::new();
    let machine = machine();
    let id = archive.begin("alice", &machine.announce(main_branch(), None));
    let files = machine.packs(PackKind::Files).remove(0);
    let receive = |pack: &Pack| archive.store.receive(&id, pack, Moment(0));
    let PackRows::Files(rows) = &files.rows else {
        panic!("{files:?}")
    };
    let facts = |parts: Vec<FactsPart>| Pack {
        place: 0,
        rows: PackRows::Facts(parts),
    };
    let not_announced = |ended| matches!(ended, Err(ArchiveError::NotAnnounced { .. }));
    let second = Pack {
        place: 1,
        ..files.clone()
    };
    assert!(not_announced(receive(&second)));
    let mut more = rows.clone();
    more.push(behind(rows));
    let more = Pack {
        place: 0,
        rows: PackRows::Files(more),
    };
    assert!(not_announced(receive(&more)));

    let of_a = machine.checkout.facts()[0].1.canonical().unwrap();
    let asked = |ended| matches!(ended, Err(ArchiveError::NotAsked { .. }));
    assert!(asked(receive(&facts(of_a.parts()))), "nothing names it yet");
    receive(&files).unwrap();
    let missing = archive.missing(&id, AskedKind::Facts);
    assert_eq!(missing.len(), 2);
    assert!(asked(receive(&facts(foreign().parts()))));

    let other = Pack {
        place: 0,
        rows: PackRows::Files(vec![rows[1].clone(), behind(rows)]),
    };
    let taken = receive(&other);
    assert!(
        matches!(taken, Err(ArchiveError::PlaceTaken { .. })),
        "{taken:?}"
    );

    // One whose facts are not those of its digest takes the good ones of the pack with it.
    let of_b = machine.checkout.digest("src/b.rs");
    let mut false_part = foreign().parts();
    false_part[0].facts = of_b;
    let mut parts = of_a.parts();
    parts.extend(false_part);
    let damaged = receive(&facts(parts));
    assert!(
        matches!(damaged, Err(ArchiveError::Facts { digest }) if digest == of_b),
        "{damaged:?}"
    );
    assert_eq!(archive.missing(&id, AskedKind::Facts), missing);

    let database = archive.database();
    let set = |bytes: u64| {
        let bytes = i64::try_from(bytes).unwrap();
        let set = database.execute("UPDATE arrivals SET bytes = ?1", [bytes]);
        assert_eq!(set.unwrap(), 1);
    };
    set(MOST_PUBLICATION_BYTES - 1);
    let over = receive(&facts(of_a.parts()));
    assert!(matches!(over, Err(ArchiveError::TooLarge)), "{over:?}");
    set(0);
    receive(&facts(of_a.parts())).unwrap();
    assert_eq!(archive.missing(&id, AskedKind::Facts), [of_b]);

    let refused = archive.store.check(&id, &Endless).unwrap();
    assert!(matches!(refused, Checked::Refused { .. }), "{refused:?}");
    let late = receive(&files);
    assert!(
        matches!(late, Err(ArchiveError::State(StateRefused::Ended))),
        "{late:?}"
    );
}

/// A file behind the two that stand there.
fn behind(rows: &[FileEntry]) -> FileEntry {
    FileEntry {
        path: path("src/c.rs"),
        ..rows[1].clone()
    }
}

#[test]
fn a_text_of_the_right_digest_that_is_none_of_facts_is_refused() {
    let archive = Archive::new();
    let machine = machine();
    let mut new = machine.announce(main_branch(), None);
    let mut files = machine.packs(PackKind::Files).remove(0);
    let text = CanonicalFacts::read("{}".into());
    if let PackRows::Files(rows) = &mut files.rows {
        rows[0].facts = text.digest();
    }
    let digest = Digest::of(files.encode().unwrap().as_bytes());
    new.manifest
        .packs
        .insert(PackKind::Files, PackSummary::of([(digest, 2)]));
    let id = archive.begin("alice", &new);
    archive.store.receive(&id, &files, Moment(0)).unwrap();
    let pack = Pack {
        place: 0,
        rows: PackRows::Facts(text.parts()),
    };
    let refused = archive.store.receive(&id, &pack, Moment(0));
    assert!(
        matches!(refused, Err(ArchiveError::Facts { digest }) if digest == text.digest()),
        "{refused:?}"
    );
}

/// A publication that asks for facts of several parts, with a pack for each part.
fn in_parts(archive: &Archive) -> (PublicationId, Vec<Pack>) {
    let text: String = (0..2600).map(|line| format!("fn name_{line}\n")).collect();
    let machine = Machine::at('a', &[("src/large.rs", &text)]);
    let id = archive.begin("alice", &machine.announce(main_branch(), None));
    for pack in machine.promised() {
        archive.store.receive(&id, &pack, Moment(0)).unwrap();
    }
    let facts = machine.checkout.facts()[0].1.canonical().unwrap();
    let parts: Vec<Pack> = facts
        .parts()
        .into_iter()
        .map(|part| Pack {
            place: 0,
            rows: PackRows::Facts(vec![part]),
        })
        .collect();
    assert!(parts.len() > 2, "{}", parts.len());
    (id, parts)
}

#[test]
fn facts_in_parts_are_facts_once_all_parts_are_there_in_whatever_order_they_came() {
    let archive = Archive::new();
    let (id, mut parts) = in_parts(&archive);
    parts.reverse();
    let last = parts.pop().unwrap();
    for part in &parts {
        archive.store.receive(&id, part, Moment(0)).unwrap();
        assert_eq!(archive.missing(&id, AskedKind::Facts).len(), 1);
    }
    archive.again().receive(&id, &last, Moment(0)).unwrap();
    assert_eq!(archive.missing(&id, AskedKind::Facts), []);
    assert_eq!(archive.store.check(&id, &Endless).unwrap(), Checked::Whole);
}

#[test]
fn parts_that_come_at_one_time_are_put_together() {
    for _ in 0..8 {
        let archive = Archive::new();
        let (id, parts) = in_parts(&archive);
        let start = Barrier::new(parts.len());
        std::thread::scope(|scope| {
            for part in &parts {
                let (start, archive, id) = (&start, &archive, &id);
                scope.spawn(move || {
                    let store = archive.again();
                    start.wait();
                    store.receive(id, part, Moment(0)).unwrap();
                });
            }
        });
        assert_eq!(archive.missing(&id, AskedKind::Facts), []);
    }
}

#[test]
fn a_false_part_does_not_keep_the_right_ones_out() {
    let wrong_text: fn(&mut FactsPart) = |part| {
        part.text.pop();
        part.text.push('x');
    };
    let behind_the_last: fn(&mut FactsPart) = |part| {
        part.part += 1;
        part.parts += 1;
    };
    // Only a set that has all its parts shows that one of them is false.
    let cases = [
        (wrong_text, false, 1),
        (wrong_text, true, 0),
        (behind_the_last, false, 0),
    ];
    for (spoil, is_mended, found) in cases {
        let archive = Archive::new();
        let (id, parts) = in_parts(&archive);
        let (last, others) = parts.split_last().unwrap();
        let mut wrong = last.clone();
        if let PackRows::Facts(rows) = &mut wrong.rows {
            spoil(&mut rows[0]);
        }
        let receive = |pack: &Pack| archive.store.receive(&id, pack, Moment(0));
        receive(&wrong).unwrap();
        if is_mended {
            receive(last).unwrap();
        }
        let refused = others.iter().filter(|part| receive(part).is_err());
        assert_eq!(refused.count(), found);
        // From the first one on all are taken again.
        for part in &parts {
            receive(part).unwrap();
        }
        assert_eq!(archive.missing(&id, AskedKind::Facts), []);
    }
}

#[test]
fn what_is_missing_is_told_page_by_page() {
    let archive = Archive::new();
    let files: Vec<(String, String)> = (0..5)
        .map(|file| (format!("src/f{file}.rs"), format!("fn f{file}")))
        .collect();
    let files: Vec<(&str, &str)> = files.iter().map(|(a, b)| (&**a, &**b)).collect();
    let machine = Machine::at('a', &files);
    let id = archive.begin("alice", &machine.announce(main_branch(), None));
    for pack in machine.promised() {
        archive.store.receive(&id, &pack, Moment(0)).unwrap();
    }
    let page = |after: Option<&Digest>, most| {
        let page = archive.store.missing(&id, AskedKind::Facts, after, most);
        page.unwrap()
    };
    let first = page(None, 3);
    assert!(first.more);
    let second = page(first.rows.last(), 2);
    assert!(!second.more);
    let mut expected: Vec<Digest> = files
        .iter()
        .map(|(file, _)| machine.checkout.digest(file))
        .collect();
    expected.sort();
    assert_eq!([first.rows, second.rows].concat(), expected);
}
