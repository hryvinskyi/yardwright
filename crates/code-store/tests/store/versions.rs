//! An index that other versions of the program wrote.

use std::io::Write;

use flate2::Compression;
use flate2::write::DeflateEncoder;
use rusqlite::{Connection, params};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::TestResult;
use yw_code_model::facts::{FactsVersion, LocalId, Skeleton};
use yw_code_model::publication::FactsEnd;
use yw_code_model::reader::{GraphReader, Resolution};
use yw_code_store::{ObservedRun, Purpose, Reanalysis, Reason, Store, StoreError, ViewName};

use crate::support::{
    Archive, Checkout, Kept, Machine, Reading, branch, main_branch, only, path, places, revision,
    view, working,
};

fn checkout() -> Checkout {
    Checkout::of(&[
        ("src/a.rs", "fn send"),
        ("src/b.rs", "fn carry"),
        ("src/c.py", "fn draw"),
    ])
}

#[test]
fn facts_of_other_rules_are_made_anew_and_the_status_says_why() {
    let selected = Checkout {
        selection: 1,
        ..checkout()
    };
    let facts = Reading {
        facts: FactsVersion::CURRENT.0 + 1,
        ..Reading::default()
    };
    let grammar = Reading {
        rust: "2",
        ..Reading::default()
    };
    for (reason, source, reading, files) in [
        (Reason::FactsVersion, checkout(), facts, 3),
        (Reason::Grammar, checkout(), grammar, 2),
        (Reason::Selection, selected, Reading::default(), 3),
        (Reason::Requested, checkout(), Reading::default(), 3),
    ] {
        let kept = Kept::new();
        kept.store
            .synchronise(&working(), None, &checkout(), &Reading::default())
            .unwrap();
        let opened = kept.again();
        let report = if reason == Reason::Requested {
            opened.rebuild(&working(), &source, &reading, &[]).unwrap()
        } else {
            opened
                .synchronise(&working(), None, &source, &reading)
                .unwrap()
        };
        assert_eq!(report.parsed, files, "{reason:?}");
        // A later question that finds nothing to do does not take the reason away.
        let idle = opened
            .synchronise(&working(), None, &source, &reading)
            .unwrap();
        assert_eq!(idle.reanalysed, []);
        let told = opened.status(&working()).unwrap().unwrap().last.reanalysed;
        assert_eq!(told, [Reanalysis { reason, files }]);
    }
}

/// Facts whose text only another version of the program could read, under a digest that is right.
fn write_in_another_shape(kept: &Kept, facts: Digest) {
    let text = br#"{"written":"otherwise"}"#;
    let mut packed = DeflateEncoder::new(Vec::new(), Compression::default());
    packed.write_all(text).unwrap();
    let changed = kept
        .database()
        .execute(
            "UPDATE facts SET digest = ?2, text = ?3 WHERE digest = ?1",
            params![
                facts.as_bytes(),
                Digest::of(text).as_bytes(),
                packed.finish().unwrap()
            ],
        )
        .unwrap();
    assert_eq!(changed, 1);
}

#[test]
fn facts_that_may_hold_the_words_of_a_file_that_nothing_reads_are_made_anew() {
    // The last version of facts that did.
    let older = Reading {
        facts: 2,
        ..Reading::default()
    };
    let kept = Kept::new();
    let checkout = Checkout::of(&[("src/a.rs", "fn send"), ("notes.txt", "no hunterTwo")]);
    let mut made = Vec::new();
    for reading in [older, Reading::default()] {
        let did = kept
            .store
            .synchronise(&working(), None, &checkout, &reading);
        made.push(did.unwrap().parsed);
    }
    assert_eq!(made, [2, 2]);
}

#[test]
fn facts_that_are_made_anew_are_not_read_before_even_when_something_was_resolved_by_them() {
    let older = Reading {
        facts: FactsVersion::CURRENT.0 - 1,
        ..Reading::default()
    };
    let mut ended = Vec::new();
    for (reason, reading) in [
        (Reason::FactsVersion, older),
        (Reason::Requested, Reading::default()),
    ] {
        let kept = Kept::new();
        let store = &kept.store;
        let mut checkout = Checkout::of(&[("src/a.rs", "fn send"), ("src/b.rs", "call send")]);
        store
            .synchronise(&working(), None, &checkout, &reading)
            .unwrap();
        let reader = store.reader(&working()).unwrap();
        let resolution = Resolution {
            reference: reader.references_named("send", None, 9).unwrap().rows[0].id(),
            targets: Vec::new(),
            outside: Vec::new(),
            gaps: Vec::new(),
            used: [].into(),
        };
        reader.keep(&resolution).unwrap();
        assert_eq!(reader.finish().unwrap(), 1);
        write_in_another_shape(&kept, checkout.digest("src/a.rs"));

        checkout.write("src/a.rs", "fn carry\nfn send");
        let now = Reading::default();
        let made = if reason == Reason::Requested {
            store.rebuild(&working(), &checkout, &now, &[])
        } else {
            store.synchronise(&working(), None, &checkout, &now)
        };
        match made {
            Ok(report) => {
                assert_eq!(report.reanalysed, [Reanalysis { reason, files: 2 }]);
                let reader = store.reader(&working()).unwrap();
                assert_eq!(places(&reader, "send"), ["src/a.rs#send"]);
                assert_eq!(reader.resolved(resolution.reference).unwrap(), None);
            }
            Err(error) => ended.push(format!("{reason:?}: {error:?}")),
        }
    }
    assert_eq!(ended, [""; 0]);
}

/// The tables as the first layout had them.
const FIRST_LAYOUT: &str = "
CREATE TABLE shelves (
    id INTEGER PRIMARY KEY, project TEXT NOT NULL, repository TEXT NOT NULL,
    UNIQUE (project, repository)
);
CREATE TABLE facts (
    id INTEGER PRIMARY KEY, shelf INTEGER NOT NULL REFERENCES shelves, digest BLOB NOT NULL,
    text BLOB NOT NULL, UNIQUE (shelf, digest)
);
CREATE TABLE parsed (
    shelf INTEGER NOT NULL REFERENCES shelves, path TEXT NOT NULL, content BLOB NOT NULL,
    language TEXT NOT NULL, facts_version INTEGER NOT NULL, grammar TEXT NOT NULL,
    facts INTEGER NOT NULL REFERENCES facts ON DELETE CASCADE,
    PRIMARY KEY (shelf, path, content, language, facts_version, grammar)
) WITHOUT ROWID;
CREATE INDEX parsed_by_facts ON parsed (facts);
CREATE TABLE views (
    id INTEGER PRIMARY KEY AUTOINCREMENT, shelf INTEGER NOT NULL REFERENCES shelves,
    name TEXT NOT NULL, change INTEGER NOT NULL, revision TEXT NOT NULL, layer TEXT NOT NULL,
    snapshot BLOB NOT NULL, built_at TEXT, facts_version INTEGER NOT NULL, grammars TEXT NOT NULL,
    selection INTEGER NOT NULL, resolver INTEGER NOT NULL, unread INTEGER NOT NULL,
    last TEXT NOT NULL, UNIQUE (shelf, name)
);
CREATE TABLE view_rows (
    view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE, kind TEXT NOT NULL,
    place INTEGER NOT NULL, row TEXT NOT NULL, PRIMARY KEY (view, kind, place)
) WITHOUT ROWID;
CREATE TABLE files (
    view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE, id INTEGER NOT NULL,
    path TEXT NOT NULL, stamp TEXT NOT NULL, content BLOB NOT NULL, size INTEGER NOT NULL,
    language TEXT NOT NULL, facts INTEGER NOT NULL REFERENCES facts, lent INTEGER NOT NULL,
    conditions TEXT NOT NULL, PRIMARY KEY (view, id), UNIQUE (view, path)
) WITHOUT ROWID;
CREATE INDEX files_by_facts ON files (facts, view);
CREATE TABLE view_gaps (
    view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE, place INTEGER NOT NULL,
    path TEXT, start INTEGER, end INTEGER, gap TEXT NOT NULL, PRIMARY KEY (view, place)
) WITHOUT ROWID;
CREATE TABLE bound_files (
    id INTEGER PRIMARY KEY, view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE,
    path TEXT NOT NULL, facts BLOB NOT NULL, file INTEGER, UNIQUE (view, path, facts)
);
CREATE INDEX bound_files_by_file ON bound_files (view, file);
CREATE TABLE witnesses (
    id INTEGER PRIMARY KEY, view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE,
    name TEXT NOT NULL, source TEXT NOT NULL, revision TEXT NOT NULL, UNIQUE (view, name)
);
CREATE TABLE covered (
    witness INTEGER NOT NULL REFERENCES witnesses ON DELETE CASCADE,
    file INTEGER NOT NULL REFERENCES bound_files ON DELETE CASCADE, PRIMARY KEY (witness, file)
) WITHOUT ROWID;
CREATE INDEX covered_by_file ON covered (file);
CREATE TABLE lost (
    witness INTEGER NOT NULL REFERENCES witnesses ON DELETE CASCADE, path TEXT NOT NULL,
    PRIMARY KEY (witness, path)
) WITHOUT ROWID;
CREATE TABLE bindings (
    reference_file INTEGER NOT NULL REFERENCES bound_files ON DELETE CASCADE,
    reference INTEGER NOT NULL, witness INTEGER NOT NULL REFERENCES witnesses ON DELETE CASCADE,
    target_file INTEGER NOT NULL REFERENCES bound_files ON DELETE CASCADE, target INTEGER NOT NULL,
    PRIMARY KEY (reference_file, reference, witness, target_file, target)
) WITHOUT ROWID;
CREATE INDEX bindings_by_target ON bindings (target_file, target);
CREATE INDEX bindings_by_witness ON bindings (witness);
CREATE TABLE outsides (
    id INTEGER PRIMARY KEY, view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE,
    target TEXT NOT NULL, UNIQUE (view, target)
);
CREATE TABLE bindings_outside (
    reference_file INTEGER NOT NULL REFERENCES bound_files ON DELETE CASCADE,
    reference INTEGER NOT NULL, witness INTEGER NOT NULL REFERENCES witnesses ON DELETE CASCADE,
    outside INTEGER NOT NULL REFERENCES outsides ON DELETE CASCADE,
    PRIMARY KEY (reference_file, reference, witness, outside)
) WITHOUT ROWID;
CREATE INDEX bindings_outside_by_witness ON bindings_outside (witness);
CREATE INDEX bindings_outside_by_outside ON bindings_outside (outside);
CREATE TABLE reports (
    id INTEGER PRIMARY KEY, view INTEGER NOT NULL REFERENCES views ON DELETE CASCADE,
    digest BLOB NOT NULL, revision TEXT NOT NULL, UNIQUE (view, digest)
);
CREATE TABLE observations (
    report INTEGER NOT NULL REFERENCES reports ON DELETE CASCADE,
    target_file INTEGER NOT NULL REFERENCES bound_files ON DELETE CASCADE, target INTEGER NOT NULL,
    place INTEGER NOT NULL, test TEXT, result TEXT NOT NULL,
    PRIMARY KEY (report, target_file, target, place)
) WITHOUT ROWID;
CREATE INDEX observations_by_target ON observations (target_file, target);
PRAGMA user_version = 1;
";

#[test]
fn tables_of_an_older_layout_are_brought_up_to_date_and_nothing_is_parsed_for_it() {
    let checkout = checkout();
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("graph.sqlite3");
    let older = Connection::open(&file).unwrap();
    older.execute_batch(FIRST_LAYOUT).unwrap();
    older
        .execute_batch(&format!(
            "INSERT INTO shelves VALUES (1, 'local', 'widgets');
            INSERT INTO views VALUES (1, 1, 'working', 1, '{}', '{{\"kind\":\"working\"}}', zeroblob(32),
                NULL, {}, '{{\"python\":\"1\",\"rust\":\"1\"}}', 0, 1, 0,
                '{{\"parsed\":3,\"reused\":0,\"from_base\":0,\"removed\":0,\"reanalysed\":[]}}');",
            "a".repeat(40),
            FactsVersion::CURRENT.0
        ))
        .unwrap();
    let listed = yw_code_store::ViewSource::list(&checkout).unwrap().files;
    for (id, ((path, facts), listed)) in (1..).zip(checkout.facts().into_iter().zip(listed)) {
        let canonical = facts.canonical().unwrap();
        let mut packed = DeflateEncoder::new(Vec::new(), Compression::default());
        packed.write_all(canonical.text().as_bytes()).unwrap();
        let packed = packed.finish().unwrap();
        older
            .execute(
                "INSERT INTO facts VALUES (?1, 1, ?2, ?3)",
                params![id, canonical.digest().as_bytes(), packed],
            )
            .unwrap();
        older
            .execute(
                "INSERT INTO files VALUES (1, ?1, ?2, ?3, zeroblob(32), 7, ?4, ?1, 0, '[]')",
                params![id, path.as_str(), listed.stamp, listed.language.as_str()],
            )
            .unwrap();
    }
    drop(older);

    let store = Store::open(&file, Purpose::Machine).unwrap();
    assert!(store.layout_version().unwrap() > 1);
    let report = store
        .synchronise(&working(), None, &checkout, &Reading::default())
        .unwrap();
    assert_eq!((report.parsed, report.reused), (0, 3));
    assert_eq!(checkout.take_read(), [""; 0]);
    let reader = store.reader(&working()).unwrap();
    assert_eq!(places(&reader, "carry"), ["src/b.rs#carry"]);
    let found = reader.search(&["draw".to_owned()], 5).unwrap();
    assert_eq!(found[0].0.file.path, path("src/c.py"));
    for (path, facts) in checkout.facts() {
        let file = reader.file(&path).unwrap().unwrap().file.id;
        let skeleton = reader.skeleton(file).unwrap().unwrap();
        assert_eq!(*skeleton, Skeleton::of(&facts), "{path}");
    }
    drop(reader);

    // What is written from now on goes into the tables that were there.
    let run = ObservedRun {
        target: FactsEnd {
            path: path("src/b.rs"),
            facts: checkout.digest("src/b.rs"),
            local: LocalId(0),
        },
        test: Some("fast".to_owned()),
        result: TestResult::Passed,
    };
    store
        .replace_observations(&working(), &Digest::of(b"report"), &revision('a'), &[run])
        .unwrap();
    let reader = store.reader(&working()).unwrap();
    let seen = reader.observations(only(&reader, "carry"), 9).unwrap();
    assert_eq!(seen[0].test.as_deref(), Some("fast"));
}

#[test]
fn tables_of_the_present_number_that_lack_the_last_column_get_it_and_keep_what_they_hold() {
    let kept = Kept::new();
    let checkout = checkout();
    let commit = view("local", ViewName::Revision(revision('a')));
    for key in [&working(), &commit] {
        kept.store
            .synchronise(key, None, &checkout, &Reading::default())
            .unwrap();
    }
    checkout.take_read();
    kept.database()
        .execute_batch("DROP TABLE word_places; ALTER TABLE views DROP COLUMN asked;")
        .unwrap();

    let store = kept.again();
    let report = store
        .synchronise(&working(), None, &checkout, &Reading::default())
        .unwrap();
    assert_eq!((report.parsed, report.reused), (0, 3));
    assert_eq!(checkout.take_read(), [""; 0]);
    let found = store
        .reader(&working())
        .unwrap()
        .search(&["draw".to_owned()], 5)
        .unwrap();
    assert_eq!(found[0].0.file.path, path("src/c.py"));
    assert_eq!(store.forget_revisions(&commit.shelf, 0, &[]).unwrap(), 1);
}

#[test]
fn what_an_older_layout_holds_of_plain_texts_goes_and_their_target_can_be_published_again() {
    // By either of them the facts are those of a file of which only the words were read.
    for as_plain in [
        "UPDATE outlines SET language = 'text' WHERE facts IN
            (SELECT facts FROM leads WHERE name = 'hunterTwo')",
        "INSERT INTO gaps SELECT facts, 0, NULL, NULL, '{\"reason\":\"adapter_failed\"}'
            FROM leads WHERE name = 'hunterTwo'",
    ] {
        let mut archive = Archive::new();
        let other = branch("other");
        archive.publish(&other, &Machine::at('a', &[("src/a.rs", "fn send")]));
        // The generation before holds no such text, and is reached by its target only.
        archive.publish(
            &main_branch(),
            &Machine::at('c', &[("src/a.rs", "fn send")]),
        );
        let files = [("src/a.rs", "fn send"), ("src/b.rs", "word hunterTwo")];
        let machine = Machine::at('b', &files);
        archive.publish(&main_branch(), &machine);
        let published = archive.state(&main_branch()).unwrap();
        assert_eq!(published.generations.len(), 2);
        let changed = archive.database().execute(as_plain, []).unwrap();
        assert_eq!(changed, 1);
        archive
            .database()
            .execute_batch("DROP TABLE word_places; ALTER TABLE views DROP COLUMN asked;")
            .unwrap();

        archive.store = archive.again();

        let count = |of: &str| -> u32 {
            let statement = format!("SELECT count(*) FROM {of}");
            let database = archive.database();
            database
                .query_row(&statement, [], |row| row.get(0))
                .unwrap()
        };
        assert_eq!(count("leads WHERE name = 'hunterTwo'"), 0);
        assert_eq!(count("facts"), 1);
        assert_eq!(archive.state(&main_branch()), None);
        let stays = archive.open(&archive.named(&other)).unwrap();
        assert_eq!(places(&*stays, "send"), ["src/a.rs#send"]);

        archive.publish(&main_branch(), &machine);
        assert_eq!(count("leads WHERE name = 'hunterTwo'"), 1);
    }
}

#[test]
fn a_store_of_a_later_layout_is_refused_and_left_as_it_is() {
    let kept = Kept::new();
    kept.store
        .synchronise(&working(), None, &checkout(), &Reading::default())
        .unwrap();
    let known = kept.store.layout_version().unwrap();
    let database = kept.database();
    database
        .pragma_update(None, "user_version", known + 1)
        .unwrap();
    database
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    drop(database);
    let before = std::fs::read(kept.file()).unwrap();

    let refused = Store::open(&kept.file(), Purpose::Machine);

    assert!(
        matches!(refused, Err(StoreError::NewerLayout { found, known: last })
            if found == known + 1 && last == known),
        "{refused:?}"
    );
    assert_eq!(std::fs::read(kept.file()).unwrap(), before);
}
