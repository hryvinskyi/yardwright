//! What a graph answers to labelled questions, and where all references of a commit lead.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use yw_code_graph::measuring::{Examples, Leads, Reply};
use yw_code_model::gaps::{GapReason, StopReason};
use yw_code_model::names::Language;
use yw_code_model::reader::Budget;
use yw_code_model::snapshot::Revision;

use crate::support::{Checkout, place};

const MANIFEST: &str = "[package]
name = \"post\"
version = \"0.1.0\"

[dependencies]
letters = \"1\"
";

/// A budget that ends or does not.
struct Hurry(bool);

impl Budget for Hurry {
    fn stop(&self) -> Option<StopReason> {
        self.0.then_some(StopReason::Time)
    }
}

/// What a commit answers to a question, which `asks` tells in the words of a file of examples.
fn reply(checkout: &Checkout, commit: &str, query: &str, asks: &str, hurry: bool) -> Reply {
    let text = format!(
        r#"{{"revision": "{commit}", "questions": [
            {{"id": "one", "query": "{query}", {asks}, "expected": []}}
        ]}}"#
    );
    let examples = Examples::parse(&text).unwrap();
    let [example] = examples.questions.as_slice() else {
        panic!("one question");
    };
    checkout
        .graph
        .reply(&examples.revision, example, &Hurry(hurry))
        .unwrap()
}

/// The definitions of a reply, those that are only possible with a question mark.
fn told(reply: &Reply) -> Vec<String> {
    let (Reply::Around(_, told) | Reply::Types(told)) = reply else {
        panic!("definitions: {reply:?}");
    };
    let told = told.iter();
    told.map(|(address, proven)| format!("{address}{}", if *proven { "" } else { "?" }))
        .collect()
}

#[test]
fn each_question_is_answered_with_what_stands_so_to_its_definition() {
    let text = "pub struct Mark;
pub trait Seal { fn close(&self) -> Mark; }
pub struct Wax;
impl Seal for Wax { fn close(&self) -> Mark { press(); Mark } }
#[cfg(unix)]
fn press() {}
#[cfg(not(unix))]
fn press() {}
pub fn send(one: &dyn Seal) { let mark = one.close(); keep(mark); keep(Mark); }
fn keep(mark: Mark) {}
pub fn spare() { let kept = keep; }
";
    let checkout = Checkout::of(&[("Cargo.toml", MANIFEST), ("src/lib.rs", text)]);
    let commit = checkout.commit();
    let mark = place("src/lib.rs", text, 9, "mark", 1);
    for (query, asks, expected) in [
        (
            "src/lib.rs#keep",
            r#""asks": "used_by", "relation": "calls""#,
            &["src/lib.rs#send"][..],
        ),
        (
            "src/lib.rs#keep",
            r#""asks": "used_by", "relation": "references""#,
            &["src/lib.rs#spare"],
        ),
        (
            "src/lib.rs#<Wax as Seal>::close",
            r#""asks": "uses", "relation": "calls""#,
            &["src/lib.rs#press?"],
        ),
        (
            "src/lib.rs#Seal::close",
            r#""asks": "implementations""#,
            &["src/lib.rs#<Wax as Seal>::close"],
        ),
        (mark.as_str(), r#""asks": "type""#, &["src/lib.rs#Mark"]),
    ] {
        let reply = reply(&checkout, &commit, query, asks, false);
        assert_eq!(told(&reply), expected, "{query} {asks}");
    }
    let search = r#""asks": "search""#;
    let Reply::Roots(roots) = reply(&checkout, &commit, "keep it", search, false) else {
        panic!("roots");
    };
    assert_eq!(roots[0], "src/lib.rs#keep");
}

#[test]
fn an_answer_in_several_parts_is_compared_as_a_whole_and_one_that_was_cut_short_is_not() {
    let mut text = "pub fn send() {}\n".to_owned();
    for number in 0..230 {
        writeln!(text, "pub fn run_{number}() {{ send(); }}").unwrap();
    }
    let checkout = Checkout::of(&[("Cargo.toml", MANIFEST), ("src/lib.rs", &text)]);
    let commit = checkout.commit();
    let callers = r#""asks": "used_by", "relation": "calls""#;
    let whole = reply(&checkout, &commit, "src/lib.rs#send", callers, false);
    assert_eq!(told(&whole).len(), 230);
    let short = reply(&checkout, &commit, "src/lib.rs#send", callers, true);
    assert_eq!(short, Reply::OutOfTime);
    let gone = reply(&checkout, &commit, "src/lib.rs#gone", callers, false);
    assert!(matches!(gone, Reply::NoStart(_)), "{gone:?}");
}

#[test]
fn every_call_of_a_commit_is_counted_once_by_where_it_leads() {
    let rust = "use letters::seal;
#[cfg(unix)]
fn stamp() {}
#[cfg(not(unix))]
fn stamp() {}
pub fn post() {}
pub fn run() { post(); stamp(); seal(); }
";
    let php = "<?php
function stop($any, string $name): void {
    $any->halt();
    $any->$name();
}
";
    let checkout = Checkout::of(&[
        ("Cargo.toml", MANIFEST),
        ("src/lib.rs", rust),
        ("bus.php", php),
    ]);
    let commit = Revision::parse(&checkout.commit()).unwrap();
    checkout.write("src/lib.rs", "pub fn post() {}\n");
    let tally = checkout.graph.tally(&commit).unwrap();
    let languages: Vec<_> = tally.keys().cloned().collect();
    assert_eq!(languages, [Language::php(), Language::rust()]);
    assert_eq!(
        tally[&Language::rust()].calls,
        Leads {
            proven: 1,
            possible: 1,
            outside: 1,
            ..Leads::default()
        }
    );
    assert_eq!(
        tally[&Language::php()].calls,
        Leads {
            nowhere: 1,
            reasons: BTreeMap::from([(GapReason::UnknownReceiver, 1)]),
            ..Leads::default()
        }
    );
    // A call whose name is made while the program runs is no reference, and is not passed over.
    let left_open = &tally[&Language::php()].left_open;
    assert_eq!(*left_open, BTreeMap::from([(GapReason::DynamicName, 1)]));
    // The import is a use that calls nothing.
    assert_eq!(tally[&Language::rust()].others.outside, 1);
}
