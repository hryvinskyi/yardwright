use serde_json::json;

use super::{
    AdapterProgram, Fault, HelloRefused, Incoming, Initialized, Operation, StatedLocation,
    StatedPlace, VersionRefused,
};
use crate::digest::Digest;
use crate::facts::GrammarVersion;
use crate::names::AdapterId;
use crate::place::{Encoding, Place, Span};

fn program(id: &str, version: &str, file: &[u8]) -> Result<AdapterProgram, VersionRefused> {
    AdapterProgram::new(AdapterId::parse(id).unwrap(), version, Digest::of(file))
}

#[test]
fn the_grammar_of_facts_tells_which_program_made_them() {
    // A version can hold spaces, and they part the marks of a program too.
    let one = program("reader", "1.2 (build 7)", b"one").unwrap();
    assert_eq!(AdapterProgram::of(&one.grammar()), Some(one.clone()));
    for other in [
        program("other", "1.2 (build 7)", b"one"),
        program("reader", "1.3", b"one"),
        program("reader", "1.2 (build 7)", b"two"),
    ] {
        assert_ne!(other.unwrap().grammar(), one.grammar());
    }
    for grammar in ["tree-sitter-php 0.24", "adapter", "adapter reader 12 1.2"] {
        assert_eq!(AdapterProgram::of(&GrammarVersion(grammar.into())), None);
    }
}

#[test]
fn a_version_is_a_short_line_of_text() {
    for (version, is_taken) in [
        (String::new(), false),
        ("1".repeat(100), true),
        ("1".repeat(101), false),
        ("1\u{1b}[2J".to_owned(), false),
    ] {
        let taken = program("reader", &version, b"one").is_ok();
        assert_eq!(taken, is_taken, "{version:?}");
    }
}

#[test]
fn a_program_of_another_contract_is_told_from_one_that_makes_no_sense() {
    let said = |protocol: serde_json::Value| {
        json!({
            "protocol": protocol, "adapter": {"id": "reader", "version": "1.2"},
            "languages": ["php"], "operations": ["overview", "facts", "dreams", "facts"],
        })
    };
    let read = Initialized::read(said(json!(1))).unwrap();
    // One that this version does not know is passed over, so that a later program can still be used.
    assert_eq!(read.offers(), [Operation::Facts, Operation::Overview]);
    // Nothing else of another contract is looked at.
    let later = Initialized::read(json!({"protocol": 2, "adapter": "reader"}));
    assert_eq!(later, Err(HelloRefused::Protocol(2)));
    for nonsense in [said(json!("1")), json!({"protocol": 1}), json!(null)] {
        let read = Initialized::read(nonsense);
        assert_eq!(read, Err(HelloRefused::Unreadable));
    }
}

#[test]
fn an_answer_is_told_from_what_a_program_says_by_itself() {
    let read = |text: &str| Incoming::read(text.as_bytes()).ok();
    let answer = |result| Some(Incoming::Answer { id: 3, result });
    assert_eq!(
        read(r#"{"jsonrpc":"2.0","id":3,"result":[1]}"#),
        answer(Ok(json!([1])))
    );
    assert_eq!(
        read(r#"{"jsonrpc":"2.0","id":3,"result":null}"#),
        answer(Ok(json!(null)))
    );
    let fault = Fault {
        code: -32_003,
        message: "another one".to_owned(),
    };
    assert_eq!(
        read(r#"{"jsonrpc":"2.0","id":3,"error":{"code":-32003,"message":"another one"}}"#),
        answer(Err(fault))
    );
    assert_eq!(
        read(r#"{"jsonrpc":"2.0","id":"a","method":"ask","params":[]}"#),
        Some(Incoming::Question {
            id: json!("a"),
            method: "ask".to_owned(),
            params: json!([]),
        })
    );
    assert_eq!(
        read(r#"{"jsonrpc":"2.0","method":"note"}"#),
        Some(Incoming::Notice)
    );
    for nonsense in ["{}", "warming up", r#"{"id":"3","result":1}"#] {
        assert_eq!(read(nonsense), None, "{nonsense}");
    }
}

#[test]
fn a_program_names_a_place_by_its_bytes_or_by_a_column_in_a_unit_that_it_names() {
    let read = |at: serde_json::Value| {
        let mut location = json!({"path": "one.php"});
        let whole = location.as_object_mut().unwrap();
        whole.extend(at.as_object().unwrap().clone());
        serde_json::from_value::<StatedLocation>(location).map(|read| read.at)
    };
    let span = Span { start: 4, end: 8 };
    assert_eq!(
        read(json!({"span": {"start": 4, "end": 8}})).unwrap(),
        StatedPlace::Bytes { span }
    );
    let place = json!({"line": 2, "column": 5});
    assert_eq!(
        read(json!({"place": place, "encoding": "utf16"})).unwrap(),
        StatedPlace::LineAndColumn {
            place: Place { line: 2, column: 5 },
            encoding: Encoding::Utf16,
        }
    );
    assert!(read(json!({"place": place})).is_err());
}
