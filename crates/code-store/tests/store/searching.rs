//! Search by words.

use yw_code_model::reader::GraphReader;

use crate::support::{Checkout, Kept, Reading, working};

const TEXT: &str = "type ModuleMap\n  fn enabledDirs\nfn carry_out\nfn HTTPServer\nfn відкритиФайл\nfn cafe\nfn café\nfn near\nfn out\n";

fn search(kept: &Kept, words: &[&str]) -> Vec<String> {
    let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
    let reader = kept.store.reader(&working()).unwrap();
    let found = reader.search(&words, 9).unwrap();
    assert!(
        found.is_sorted_by(|(_, one), (_, next)| one >= next),
        "the best match comes first"
    );
    found.into_iter().map(|(row, _)| row.qualified).collect()
}

fn kept() -> Kept {
    let kept = Kept::new();
    kept.store
        .synchronise(
            &working(),
            None,
            &Checkout::of(&[("src/a.rs", TEXT)]),
            &Reading::default(),
        )
        .unwrap();
    kept
}

#[test]
fn a_declaration_is_found_by_the_words_of_its_name_and_of_what_holds_it() {
    let kept = kept();
    for (words, first) in [
        (&["dirs"][..], &["ModuleMap::enabledDirs"][..]),
        (&["enableddirs"], &["ModuleMap::enabledDirs"]),
        (&["EnabledDirs"], &["ModuleMap::enabledDirs"]),
        (&["carry_out"], &["carry_out"]),
        (&["carry"], &["carry_out"]),
        (&["server"], &["HTTPServer"]),
        (&["http"], &["HTTPServer"]),
        (&["файл"], &["відкритиФайл"]),
        (&["ВІДКРИТИ"], &["відкритиФайл"]),
        (&["cafe"], &["cafe"]),
        (&["café"], &["café"]),
        (&["method"], &["ModuleMap::enabledDirs"]),
        (&["absent", "carry"], &["carry_out"]),
        // Its own name counts for more than that of what holds it.
        (&["map"], &["ModuleMap", "ModuleMap::enabledDirs"]),
        (&["absent"], &[]),
    ] {
        assert_eq!(search(&kept, words), first, "{words:?}");
    }
}

#[test]
fn what_a_person_types_is_words_and_never_a_query() {
    let kept = kept();
    for (words, found) in [
        (&["\"near\""][..], &["near"][..]),
        (&["NEAR(carry out)"], &[]),
        (&["NEAR"], &["near"]),
        (&["near*"], &["near"]),
        (&["nea*"], &[]),
        (&["name:near"], &[]),
        (&["near", "AND", "absent"], &["near"]),
        (&["\"", "near"], &["near"]),
        (&["*"], &[]),
        (&["\""], &[]),
        (&[""], &[]),
        (&["a\0b"], &[]),
        (&[], &[]),
    ] {
        assert_eq!(search(&kept, words), found, "{words:?}");
    }
}
