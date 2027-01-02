//! Which sections a question finds, and in which order.

use yw_note_index::{Facts, Found, Query};

use crate::support::{Desk, MODEL, SHELF, alike, facts, words};

const NORTH: [f32; 2] = [1.0, 0.0];
const EAST: [f32; 2] = [0.0, 1.0];

/// The vector of words that say a direction.
fn direction(words: &str) -> Vec<f32> {
    if words.contains("north") {
        NORTH.to_vec()
    } else {
        EAST.to_vec()
    }
}

#[test]
fn a_section_that_both_ways_find_comes_first() {
    let desk = Desk::new();
    desk.put(1, &["apples in the east"]);
    desk.put(2, &["pears in the north"]);
    desk.put(3, &["apples in the north"]);
    desk.give_vectors(direction);
    let hits = desk.index.search(SHELF, &alike("apples", &NORTH)).unwrap();
    assert_eq!(hits[0].document, 3);
    assert_eq!(
        hits[0].found,
        Found {
            by_words: true,
            by_meaning: true,
            by_name: false
        }
    );
    assert_eq!((hits[0].text, hits[0].place.clone()), ([7; 32], 0..1));
}

#[test]
fn words_that_the_shelf_hardly_knows_do_not_outweigh_the_meaning() {
    let desk = Desk::new();
    desk.put(1, &["smtp in the east"]);
    desk.put(2, &["mail in the north"]);
    desk.give_vectors(direction);
    assert_eq!(desk.found(&alike("smtp east", &NORTH))[0], 1);
    assert_eq!(
        desk.found(&alike("чому smtp не надсилає листи", &NORTH))[0],
        2
    );
}

#[test]
fn a_question_of_names_puts_what_has_them_first() {
    let desk = Desk::new();
    desk.put(
        1,
        &["how to send with a mailer, when to send, whom to send to"],
    );
    desk.put(
        2,
        &["a long section about other things that says Mailer::send() once among many more words"],
    );
    assert_eq!(desk.found(&words("Mailer::send")), [2, 1]);
    assert!(
        desk.index.search(SHELF, &words("Mailer::send")).unwrap()[0]
            .found
            .by_name
    );
}

#[test]
fn signs_of_the_search_language_are_read_as_words() {
    let desk = Desk::new();
    desk.put(1, &["near apples and pears"]);
    for question in [
        "\"apples",
        "apples*",
        "NEAR(apples",
        "words:apples",
        "apples AND NOT",
        "^apples",
        "-apples",
    ] {
        assert_eq!(desk.found(&words(question)), [1], "{question}");
    }
    for question in ["", "\"", "* ^ -"] {
        assert_eq!(
            desk.found(&words(question)),
            Vec::<u64>::new(),
            "{question}"
        );
    }
}

#[test]
fn what_counts_less_comes_later() {
    let desk = Desk::new();
    let journal = Facts {
        weight: 0.9,
        label: "journal".to_owned(),
        ..facts(1)
    };
    desk.put_on(SHELF, &journal, &["apples"]);
    desk.put(2, &["apples"]);
    assert_eq!(desk.found(&words("apples")), [2, 1]);
}

#[test]
fn a_search_can_be_kept_to_a_label_and_a_folder() {
    let desk = Desk::new();
    let journal = Facts {
        label: "journal".to_owned(),
        path: "Journal/1_a.md".to_owned(),
        ..facts(1)
    };
    desk.put_on(SHELF, &journal, &["apples"]);
    desk.put(2, &["apples"]);
    desk.give_vectors(|_| NORTH.to_vec());
    let both = alike("apples", &NORTH);
    assert_eq!(
        desk.found(&Query {
            label: Some("journal"),
            ..both
        }),
        [1]
    );
    assert_eq!(
        desk.found(&Query {
            within: Some("Notes/"),
            ..both
        }),
        [2]
    );
    assert_eq!(
        desk.found(&Query {
            within: Some("Journal/1%"),
            ..both
        }),
        Vec::<u64>::new()
    );
}

#[test]
fn nothing_of_another_shelf_is_found_or_counted() {
    let desk = Desk::new();
    desk.put(1, &["mail in the north"]);
    desk.put_on(
        "gadgets",
        &facts(2),
        &["листи надсилає smtp", "in the north"],
    );
    desk.give_vectors(direction);
    assert_eq!(desk.found(&alike("smtp", &NORTH)), [1]);
    assert!(
        !desk.index.search(SHELF, &alike("smtp", &NORTH)).unwrap()[0]
            .found
            .by_words
    );
    assert_eq!(desk.index.standing(SHELF, MODEL).unwrap().sections, 1);
    assert_eq!(desk.index.search("none", &words("mail")).unwrap(), []);
}

#[test]
fn documents_lie_close_by_their_closest_section() {
    let desk = Desk::new();
    desk.put(1, &["north"]);
    desk.put(2, &["east", "north too"]);
    desk.put(3, &["east again"]);
    desk.give_vectors(direction);
    let close = desk.index.close_to(SHELF, 1, MODEL, -1.0, 9).unwrap();
    let documents: Vec<u64> = close.iter().map(|(document, _)| *document).collect();
    assert_eq!(documents, [2, 3]);
    assert!(close[0].1 > 0.99 && close[1].1 < 0.01);
    let only = |least, most| {
        let close = desk.index.close_to(SHELF, 1, MODEL, least, most);
        close.unwrap().len()
    };
    assert_eq!((only(-1.0, 1), only(0.5, 9)), (1, 1));
}

#[test]
fn a_document_of_many_sections_leaves_room_for_the_others() {
    let desk = Desk::new();
    let many: Vec<String> = (0..60).map(|number| format!("north {number}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    desk.put(1, &many);
    desk.put(
        2,
        &["a longer text in which the north is named once among others"],
    );
    desk.give_vectors(direction);
    for query in [words("north"), alike("nowhere", &NORTH)] {
        let mut found = desk.found(&query);
        found.dedup();
        assert_eq!(found, [1, 2]);
    }
}

#[test]
fn a_late_place_among_the_words_does_not_outweigh_what_is_meant() {
    let desk = Desk::new();
    desk.put(1, &["pears in the north"]);
    desk.put(
        2,
        &["a long text of the north that names apples once among much else"],
    );
    for document in 3..43 {
        desk.put(document, &["apples"]);
    }
    desk.give_vectors(|words| match words {
        words if words.contains("pears") => NORTH.to_vec(),
        words if words.contains("north") => vec![1.0, 0.2],
        _ => EAST.to_vec(),
    });
    let found = desk.found(&alike("apples", &NORTH));
    let place = |document| found.iter().position(|found| *found == document);
    assert!(place(1) < place(2), "{found:?}");
    assert!(place(2).is_some());
}
