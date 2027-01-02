use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use serde_json::json;

use super::*;

/// A part of a note as of `version`, that has these paragraphs and `left_out` after them.
fn part(version: u64, texts: &[&str], left_out: usize) -> NoteParagraphs {
    let paragraphs = texts.iter().map(|text| {
        json!({"fingerprint": "", "headings": [], "nth": 0, "kind": "paragraph", "text": text})
    });
    let document = json!({"id": 1, "path": "a.md", "kind": "note", "version": version});
    let part = json!({
        "document": document,
        "paragraphs": paragraphs.collect::<Vec<_>>(),
        "left_out": left_out,
    });
    serde_json::from_value(part).unwrap()
}

#[tokio::test]
async fn the_paragraphs_of_a_long_note_are_of_one_version() {
    let parts = VecDeque::from([
        part(7, &["One", "Two"], 1),
        part(8, &["Three, of another day"], 0),
        part(8, &["One, anew", "Two"], 1),
        part(8, &["Three, of another day"], 0),
    ]);
    let (parts, asked) = (RefCell::new(parts), RefCell::new(Vec::new()));
    let read = async |skip| {
        asked.borrow_mut().push(skip);
        Ok(parts.borrow_mut().pop_front().unwrap())
    };
    let all = joined(read).await.unwrap();
    let texts: Vec<_> = all.iter().map(|one| one.text.as_str()).collect();
    assert_eq!(texts, ["One, anew", "Two", "Three, of another day"]);
    assert_eq!(asked.into_inner(), [0, 2, 0, 2]);
}

#[tokio::test]
async fn a_note_that_changes_each_time_is_not_read_for_ever() {
    let version = Cell::new(0);
    let read = async |_| {
        version.set(version.get() + 1);
        Ok(part(version.get(), &["One"], 1))
    };
    assert_eq!(joined(read).await.unwrap_err().code, "document_busy");
}
