//! What an answer tells beside the definitions and their links: their texts, and where a caller takes
//! the value from that decides which implementation runs.

use std::fmt::Write as _;

use yw_code_graph::{Asking, View};
use yw_code_model::answer::{Answer, Exploration, Fragment, LocalDifference, TextOrigin};

use crate::support::Checkout;

const PORT: &str = "pub trait Port { fn carry(&self); }
pub struct Letter;
impl Port for Letter { fn carry(&self) {} }
pub struct Desk { port: Box<dyn Port> }
impl Desk {
    pub fn by_field(&self) { self.port.carry(); }
    pub fn by_parameter(way: &dyn Port) { way.carry(); }
    pub fn by_call(&self) { self.pick().carry(); }
    fn pick(&self) -> &dyn Port { &*self.port }
}
";

fn with_texts(checkout: &Checkout, view: &View, question: &str) -> Answer<Exploration> {
    let asking = Asking {
        texts: true,
        ..Asking::default()
    };
    checkout.graph.explore(view, question, &asking).unwrap()
}

fn texts(fragments: &[Fragment]) -> Vec<(&str, TextOrigin)> {
    let texts = fragments.iter();
    texts
        .map(|one| (one.text.as_deref().unwrap_or_default(), one.origin))
        .collect()
}

#[test]
fn an_implementation_names_what_each_caller_takes_the_value_from() {
    let checkout = Checkout::of(&[("lib.rs", PORT)]);
    let answer = checkout.explore("Port::carry");
    let [letter] = answer.result.implementations.as_slice() else {
        panic!("{:?}", answer.result.implementations);
    };
    let chosen = letter.chosen_by.as_ref().unwrap();
    for part in [
        "Letter",
        "Desk::by_field takes it from Desk::port (lib.rs:4:19)",
        "Desk::by_parameter takes it from `way` (lib.rs:7:25)",
        "Desk::by_call takes it from what Desk::pick returns (lib.rs:9:8)",
    ] {
        assert!(chosen.contains(part), "{part}: {chosen}");
    }
}

#[test]
fn callers_that_are_tests_come_last_and_those_beyond_three_are_counted() {
    let callers = "#[cfg(test)]
mod tests {
    use super::*;
    fn first(port: &dyn Port) { port.carry(); }
}
pub fn second(port: &dyn Port) { port.carry(); }
pub fn over(port: &dyn Port) { Port::carry(port); }
";
    let port = PORT.split_once("pub struct Desk").unwrap().0;
    let chosen = |callers: &str| {
        let checkout = Checkout::of(&[("lib.rs", &format!("{port}{callers}"))]);
        let answer = checkout.explore("Port::carry");
        answer.result.implementations[0].chosen_by.clone().unwrap()
    };
    let told = chosen(callers);
    let told: Vec<_> = told.split("; ").skip(1).collect();
    let [second, over, test] = told.as_slice() else {
        panic!("{told:?}");
    };
    assert!(
        second.starts_with("second takes it from `port`"),
        "{second}"
    );
    assert!(
        over.starts_with("over takes it from a value that the graph does not name"),
        "{over}"
    );
    assert!(
        test.starts_with("tests::first takes it from `port`"),
        "{test}"
    );

    let more = "pub fn third(port: &dyn Port) { port.carry(); }
pub fn fourth(port: &dyn Port) { port.carry(); }
";
    let told = chosen(&format!("{callers}{more}"));
    assert!(
        told.ends_with("; 2 more callers") && !told.contains("tests::first"),
        "{told}"
    );
}

#[test]
fn a_text_is_the_beginning_of_the_definition_as_the_view_has_it() {
    let mut long = "// Above.\npub fn send() {\n".to_owned();
    for number in 0..20 {
        writeln!(long, "    let _ = {number};").unwrap();
    }
    long.push_str("}\n");
    let checkout = Checkout::of(&[("lib.rs", &long)]);
    let commit = View::Revision(checkout.commit());
    checkout.write("lib.rs", "pub fn send() { return; }\n");

    let now = with_texts(&checkout, &View::Working, "send()");
    let expected = [("pub fn send() { return; }", TextOrigin::Checkout)];
    assert_eq!(texts(&now.result.fragments), expected);

    let before: Vec<_> = long.lines().skip(1).take(12).collect();
    let before = before.join("\n");
    for view in [commit, View::Staged] {
        let answer = with_texts(&checkout, &view, "send()");
        let expected = [(before.as_str(), TextOrigin::Revision)];
        assert_eq!(texts(&answer.result.fragments), expected, "{view:?}");
        let local = &answer.result.fragments[0].local;
        assert!(
            matches!(local, Some(LocalDifference::Changed { .. })),
            "{view:?}"
        );
    }

    let asking = Asking {
        texts: true,
        ..Asking::default()
    };
    let impact = checkout.graph.impact("HEAD", &View::Working, &asking);
    assert_eq!(texts(&impact.unwrap().result.fragments), expected);
    assert_eq!(checkout.explore("send()").result.fragments, []);
}

/// How the only definition that a question names stands in the working tree, asked of a commit whose
/// file `lib.rs` was this one, after `change` was made to the checkout.
fn beside_a_commit(before: &str, change: impl FnOnce(&Checkout)) -> Option<LocalDifference> {
    let checkout = Checkout::of(&[("lib.rs", before)]);
    let commit = View::Revision(checkout.commit());
    change(&checkout);
    let mut answer = with_texts(&checkout, &commit, "send()");
    assert_eq!(answer.result.fragments.len(), 1);
    answer.result.fragments.remove(0).local
}

const SENDS: &str = "pub fn send() { one(); }\nfn one() {}\n";

#[test]
fn a_definition_that_reads_otherwise_in_the_working_tree_is_told_beside_that_of_the_commit() {
    let local = |after: &'static str| {
        beside_a_commit(SENDS, move |checkout| checkout.write("lib.rs", after))
    };
    let Some(LocalDifference::Changed { site, text, .. }) =
        local("fn one() {}\nmod send { pub fn send() {} }\npub fn send() { two(); }\n")
    else {
        panic!("nothing is told of the change");
    };
    assert_eq!((site.place.line, site.place.column), (3, 8));
    assert_eq!(text, "pub fn send() { two(); }");
    // It stands elsewhere, and the rest of the file is another one.
    assert_eq!(local("fn two() {}\n\npub fn send() { one(); }\n"), None);
    // Git may write the ends of the lines in another way than the commit has them.
    let unix = "pub fn send() {\n    one();\n}\n";
    let windows = unix.replace('\n', "\r\n");
    let same = beside_a_commit(unix, |checkout| checkout.write("lib.rs", &windows));
    assert_eq!(same, None);
}

#[test]
fn a_file_that_git_ignores_by_now_is_not_shown_beside_a_commit_that_had_it() {
    let local = beside_a_commit(SENDS, |checkout| {
        checkout.git(&["rm", "-q", "--cached", "lib.rs"]);
        checkout.write(".gitignore", "lib.rs\n");
        checkout.write("lib.rs", "pub fn send() { hidden(); }\n");
    });
    assert_eq!(local, Some(LocalDifference::NotCompared));
}

#[test]
fn a_definition_that_the_working_tree_does_not_have_is_said_to_be_missing() {
    let local = |after: &'static str| {
        beside_a_commit(SENDS, move |checkout| checkout.write("lib.rs", after))
    };
    let gone = Some(LocalDifference::DefinitionMissing);
    assert_eq!(local("pub fn sent() { one(); }\npub struct send;\n"), gone);
    // What could not be read may hold it.
    let unknown = Some(LocalDifference::NotCompared);
    assert_eq!(local("pub fn sent( { one(); }\n"), unknown);
}

#[test]
fn a_file_that_the_working_tree_does_not_have_is_said_to_be_missing() {
    let local = beside_a_commit(SENDS, |checkout| checkout.remove("lib.rs"));
    assert_eq!(local, Some(LocalDifference::FileMissing));
}

#[cfg(unix)]
#[test]
fn the_text_behind_a_link_that_took_the_place_of_a_file_is_not_shown() {
    let local = beside_a_commit(SENDS, |checkout| {
        let outside = checkout.temp.path().join("outside.rs");
        std::fs::write(&outside, "pub fn send() { outside(); }\n").unwrap();
        checkout.remove("lib.rs");
        std::os::unix::fs::symlink(outside, checkout.root.join("lib.rs")).unwrap();
    });
    assert_eq!(local, Some(LocalDifference::NotCompared));
}

#[test]
fn what_holds_a_value_of_the_type_is_told_four_at_most_and_tests_last() {
    let source = "pub trait Port { fn carry(&self); }
pub struct Letter;
impl Port for Letter { fn carry(&self) {} }
#[cfg(test)]
struct Early { port: Box<dyn Port> }
pub fn send(port: &dyn Port) { port.carry(); }
pub struct A { port: Box<dyn Port>, other: Letter }
pub struct B { port: Box<dyn Port> }
";
    let chosen = |more: &str| {
        let checkout = Checkout::of(&[("lib.rs", &format!("{source}{more}"))]);
        let answer = checkout.explore("Port::carry");
        answer.result.implementations[0].chosen_by.clone().unwrap()
    };
    let told = chosen("");
    let kept = "the graph does not say which value that is: values of type Port are kept in \
                `A::port` (lib.rs:7:16), `B::port` (lib.rs:8:16), `Early::port` (lib.rs:5:16)";
    assert!(told.ends_with(kept), "{told}");
    let told = chosen(
        "pub struct C { port: Box<dyn Port> }\npub struct D { port: Box<dyn Port> }\npub struct E { port: Box<dyn Port> }\n",
    );
    assert!(
        told.ends_with("`D::port` (lib.rs:10:16) and 2 more"),
        "{told}"
    );
    // Where the code names the field that the value is taken from, nothing is open.
    let by_field = source.replace("(port: &dyn Port) { port.", "(desk: &Desk) { desk.port.");
    let checkout = Checkout::of(&[(
        "lib.rs",
        &format!("{by_field}pub struct Desk {{ port: Box<dyn Port> }}\n"),
    )]);
    let answer = checkout.explore("Port::carry");
    let told = answer.result.implementations[0].chosen_by.clone().unwrap();
    assert!(
        told.ends_with("send takes it from Desk::port (lib.rs:9:19)"),
        "{told}"
    );
}
