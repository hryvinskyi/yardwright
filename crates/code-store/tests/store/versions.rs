//! An index that other versions of the program wrote.

use std::io::Write;

use flate2::Compression;
use flate2::write::DeflateEncoder;
use rusqlite::{Connection, params};
use yw_code_model::facts::{FactsVersion, Skeleton};
use yw_code_model::reader::GraphReader;
use yw_code_store::{Purpose, Reanalysis, Reason, Store, StoreError};

use crate::support::{Checkout, Kept, Reading, path, places, working};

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
    report INTEGER NOT NULL REFERENCES reports ON DELETE CASCADE, place INTEGER NOT NULL,
    target_file INTEGER NOT NULL REFERENCES bound_files ON DELETE CASCADE, target INTEGER NOT NULL,
    test TEXT, result TEXT NOT NULL, PRIMARY KEY (report, place)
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
