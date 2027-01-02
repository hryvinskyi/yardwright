//! What stands in the file, and what is gone from it.

use std::collections::BTreeSet;
use std::fs;

use rusqlite::Connection;
use yw_note_index::{Facts, Index, IndexError, Standing};

use crate::support::{Desk, MODEL, SHELF, alike, facts, words};

#[test]
fn a_document_put_again_is_found_by_its_new_words_only() {
    let desk = Desk::new();
    desk.put(1, &["apples", "pears"]);
    desk.put(1, &["plums"]);
    assert_eq!(desk.found(&words("apples")), Vec::<u64>::new());
    assert_eq!(desk.found(&words("plums")), [1]);
    assert_eq!(
        desk.index.standing(SHELF, MODEL).unwrap(),
        Standing {
            sections: 1,
            without_vector: 1
        }
    );
}

#[test]
fn the_words_of_a_text_that_is_gone_are_not_in_the_file() {
    let desk = Desk::new();
    let holds = |word: &str| {
        let files = [desk.file(), desk.file().with_file_name("index-wal")];
        files.iter().any(|file| {
            fs::read(file).is_ok_and(|bytes| {
                bytes
                    .windows(word.len())
                    .any(|part| part.eq_ignore_ascii_case(word.as_bytes()))
            })
        })
    };
    desk.put(1, &["zanzibarian"]);
    desk.put(2, &["other"]);
    assert!(holds("zanzibarian"));
    let mut reader = Connection::open(desk.file()).unwrap();
    let reading = reader.transaction().unwrap();
    let count = "SELECT count(*) FROM documents";
    let seen: u32 = reading.query_row(count, [], |row| row.get(0)).unwrap();
    assert_eq!(seen, 2);
    desk.index.remove(SHELF, &[1]).unwrap();
    assert!(!desk.index.purge().unwrap());
    assert!(holds("zanzibarian"));
    drop(reading);
    assert!(desk.index.purge().unwrap());
    assert!(!holds("zanzibarian"));
}

#[test]
fn a_vector_stays_when_a_document_moves_and_goes_with_its_opening() {
    let desk = Desk::new();
    desk.put(1, &["apples"]);
    desk.give_vectors(|_| vec![1.0, 0.0]);
    let moved = Facts {
        path: "Elsewhere/1.md".to_owned(),
        ..facts(1)
    };
    desk.put_on(SHELF, &moved, &["apples"]);
    assert_eq!(
        desk.index.documents(SHELF).unwrap(),
        std::slice::from_ref(&moved)
    );
    assert_eq!(desk.without_vector(SHELF, MODEL), 0);

    desk.index.remove(SHELF, &[1]).unwrap();
    desk.put(1, &["apples"]);
    assert_eq!(desk.without_vector(SHELF, MODEL), 1);
}

#[test]
fn a_vector_made_of_an_opening_that_changed_meanwhile_is_not_kept() {
    let desk = Desk::new();
    desk.put(1, &["apples"]);
    let asked = desk
        .index
        .without_vector(&[SHELF.to_owned()], MODEL, 9)
        .unwrap();
    desk.put(1, &["pears"]);
    let made: Vec<_> = asked
        .into_iter()
        .map(|opening| (opening, vec![1.0]))
        .collect();
    desk.index.put_vectors(MODEL, &made).unwrap();
    assert_eq!(desk.index.standing(SHELF, MODEL).unwrap().without_vector, 1);
}

#[test]
fn vectors_of_another_model_are_no_vectors() {
    let desk = Desk::new();
    desk.put(1, &["apples"]);
    desk.give_vectors(|_| vec![1.0, 0.0]);
    assert_eq!(
        desk.index
            .standing(SHELF, "other-model")
            .unwrap()
            .without_vector,
        1
    );
    assert_eq!(desk.without_vector(SHELF, "other-model"), 1);
}

#[test]
fn a_shelf_goes_with_all_that_stands_on_it_and_leaves_the_others() {
    let desk = Desk::new();
    desk.put(1, &["apples"]);
    desk.put_on("gadgets", &facts(1), &["apples"]);
    desk.give_vectors(|_| vec![1.0, 0.0]);
    desk.index.remove_shelf("gadgets").unwrap();
    assert_eq!(desk.index.shelves().unwrap(), [SHELF]);
    assert_eq!(desk.found(&alike("", &[1.0, 0.0])), [1]);
    desk.index.remove_shelf(SHELF).unwrap();
    assert_eq!(desk.without_vector(SHELF, "other-model"), 0);
}

#[test]
fn documents_are_found_by_what_they_link_to() {
    let desk = Desk::new();
    for (document, link) in [(1, "plan"), (2, "plan"), (3, "other")] {
        let links = BTreeSet::from([link.to_owned()]);
        desk.index
            .put(SHELF, &facts(document), &[], &links)
            .unwrap();
    }
    let linking = desk.index.linking_to(SHELF, &["plan".to_owned()]).unwrap();
    assert_eq!(linking, BTreeSet::from([1, 2]));
}

#[test]
fn an_opening_is_known_and_asked_for_on_its_own_shelf_only() {
    let desk = Desk::new();
    desk.put(1, &["apples", "apples"]);
    desk.give_vectors(|_| vec![1.0, 0.0]);
    desk.put_on("gadgets", &facts(1), &["apples"]);
    assert_eq!(desk.without_vector(SHELF, MODEL), 0);
    assert_eq!(desk.without_vector("gadgets", MODEL), 1);
    let standing = |shelf| desk.index.standing(shelf, MODEL).unwrap().without_vector;
    assert_eq!((standing(SHELF), standing("gadgets")), (0, 1));
}

#[test]
fn a_vector_without_a_direction_is_asked_for_once_and_finds_nothing() {
    let desk = Desk::new();
    desk.put(1, &["apples"]);
    desk.give_vectors(|_| vec![0.0, 0.0]);
    assert_eq!(desk.without_vector(SHELF, MODEL), 0);
    assert_eq!(desk.found(&alike("", &[1.0, 0.0])), Vec::<u64>::new());
}

#[test]
fn an_index_that_is_damaged_or_of_another_layout_is_made_anew() {
    let desk = Desk::new();
    desk.put(1, &["apples"]);
    let file = desk.copy();
    assert!(!Index::open(&file).unwrap().1);

    let other_layout = rusqlite::Connection::open(&file).unwrap();
    other_layout
        .pragma_update(None, "user_version", 99)
        .unwrap();
    drop(other_layout);
    let (index, was_thrown_away) = Index::open(&file).unwrap();
    assert!(was_thrown_away);
    assert_eq!(index.shelves().unwrap(), Vec::<String>::new());
    drop(index);

    let file = desk.copy();
    let mut bytes = fs::read(&file).unwrap();
    bytes[4096..].fill(0xff);
    fs::write(&file, bytes).unwrap();
    assert!(Index::open(&file).unwrap().1);
}

#[test]
fn an_index_of_the_layout_before_keeps_its_vectors() {
    let desk = Desk::new();
    desk.put(1, &["apples"]);
    desk.give_vectors(|_| vec![1.0, 0.0]);
    let file = desk.copy();
    let before = rusqlite::Connection::open(&file).unwrap();
    before
        .execute_batch("DROP TABLE findings; DROP TABLE looked; PRAGMA user_version = 1;")
        .unwrap();
    drop(before);
    let (index, was_thrown_away) = Index::open(&file).unwrap();
    assert!(!was_thrown_away);
    let standing = index.standing(SHELF, MODEL).unwrap();
    assert_eq!((standing.sections, standing.without_vector), (1, 0));
    assert_eq!(index.to_look_at(SHELF, "links", 9).unwrap(), (vec![1], 1));
    drop(index);
    assert!(!Index::open(&file).unwrap().1);
}

#[test]
fn a_file_of_somebody_else_stays_as_it_is() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("other");
    let other = rusqlite::Connection::open(&file).unwrap();
    other
        .execute_batch("CREATE TABLE theirs (id INTEGER)")
        .unwrap();
    drop(other);
    for content in [fs::read(&file).unwrap(), b"Notes of somebody.".to_vec()] {
        fs::write(&file, &content).unwrap();
        assert!(matches!(Index::open(&file), Err(IndexError::Foreign)));
        assert_eq!(fs::read(&file).unwrap(), content);
    }
}
