use super::{
    CanonicalFacts, DeclarationKind, FactsRefused, FileFacts, FileModule, LocalId, MOST_FACTS,
    ModuleRef, NameGround, Parameter, Reference, ReferenceRole, Target,
};
use crate::digest::Digest;
use crate::fakes::{FactsBuilder, leads_to, segments};
use crate::names::Language;
use crate::publication::{FactsPart, JoinRefused, MOST_PART_BYTES};
use crate::terms::{Call, Callee, DEEPEST_TERM, Origin, Term, TermKind};

fn builder(text: &str) -> FactsBuilder {
    FactsBuilder::new(Language::rust(), FileModule::Tree(segments(&["src"])), text)
}

fn declared(kind: TermKind) -> Term {
    Term::new(kind, None, Origin::Declared)
}

#[test]
fn the_order_in_which_facts_were_gathered_does_not_change_their_digest() {
    let gathered = |words: [&str; 2], turned: bool| {
        let mut file = builder("a b");
        for word in words {
            file.word(word);
        }
        let mut locals = ["a", "b"];
        if turned {
            locals.reverse();
        }
        for name in locals {
            file.local(name, name, declared(TermKind::Null));
        }
        file.build().unwrap().canonical().unwrap().digest()
    };
    assert_eq!(gathered(["x", "y"], false), gathered(["y", "x"], true));
    assert_ne!(gathered(["x", "y"], false), gathered(["x", "z"], false));
}

#[test]
fn the_words_of_a_plain_text_are_left_out_and_two_texts_have_two_digests() {
    let read = |word: &str| {
        let mut file = FactsBuilder::new(Language::text(), FileModule::Tree(Vec::new()), word);
        file.word(word);
        file.build().unwrap()
    };
    let (one, other) = (read("sealCrate"), read("tallyRoom"));
    let kept = one.canonical().unwrap();
    assert!(!kept.text().contains("sealCrate"), "{}", kept.text());
    assert_ne!(kept.digest(), other.canonical().unwrap().digest());
    let told = kept.facts().unwrap();
    assert!(told.lacks_words() && !one.lacks_words());
    // Whoever writes them into the text all the same is not believed.
    let text = serde_json::to_string(&one).unwrap();
    assert!(matches!(
        CanonicalFacts::read(text).facts(),
        Err(FactsRefused::NotCanonical)
    ));
}

/// Facts of as many references as one file may have, whose names are not ASCII.
fn greatest() -> FileFacts {
    let mut facts = builder("назва").build().unwrap();
    let mut file = builder("назва");
    file.refer(ReferenceRole::Value, "назва", "назва", Target::Dynamic);
    let one = file.build().unwrap().references.remove(0);
    facts.references = (0..MOST_FACTS)
        .map(|id| Reference {
            id: LocalId(u32::try_from(id).unwrap()),
            ..one.clone()
        })
        .collect();
    facts
}

#[test]
fn the_facts_of_a_large_file_travel_in_parts() {
    let facts = greatest();
    let whole = facts.canonical().unwrap();
    let parts = whole.parts();
    assert!(parts.len() > 2);
    assert!(parts.iter().all(|part| part.text.len() <= MOST_PART_BYTES));

    let mut arrived = parts.clone();
    arrived.reverse();
    let joined = CanonicalFacts::join(&arrived).unwrap();
    assert_eq!(joined.digest(), whole.digest());
    assert_eq!(joined.facts().unwrap(), facts);

    let mut missing = parts.clone();
    missing.remove(1);
    assert_eq!(
        CanonicalFacts::join(&missing),
        Err(JoinRefused::Missing { part: 1 })
    );
    let mut repeated = parts.clone();
    repeated.push(parts[1].clone());
    assert_eq!(
        CanonicalFacts::join(&repeated),
        Err(JoinRefused::Repeated { part: 1 })
    );
    let mut changed = parts.clone();
    changed[1].text = changed[1].text.replacen("value", "field", 1);
    assert_eq!(CanonicalFacts::join(&changed), Err(JoinRefused::Changed));
    let mut foreign = parts.clone();
    foreign[1].facts = Digest::of(b"another file");
    assert_eq!(CanonicalFacts::join(&foreign), Err(JoinRefused::Mixed));
    assert_eq!(CanonicalFacts::join(&[]), Err(JoinRefused::Nothing));
}

#[test]
fn a_part_that_is_of_another_number_of_parts_is_refused() {
    let whole = builder("a").build().unwrap().canonical().unwrap();
    let parts = whole.parts();
    let [only] = parts.as_slice() else {
        panic!("a small file has one part");
    };
    let cut = FactsPart {
        parts: 2,
        ..only.clone()
    };
    assert_eq!(
        CanonicalFacts::join(&[cut]),
        Err(JoinRefused::Missing { part: 1 })
    );
}

#[test]
fn the_deepest_type_that_can_be_stated_can_be_read_back() {
    let leaf = || {
        declared(TermKind::Named {
            path: leads_to(
                ModuleRef::Package {
                    name: "acme".into(),
                    path: segments(&["shop"]),
                },
                "Shop",
                NameGround::Import,
            ),
            arguments: Vec::new(),
        })
    };
    let argument: fn(Term) -> TermKind = |term| TermKind::Named {
        path: leads_to(ModuleRef::Root(Vec::new()), "List", NameGround::Import),
        arguments: vec![term],
    };
    let call: fn(Term) -> TermKind = |term| {
        TermKind::ResultOf(Call::of(Callee::Member {
            receiver: Box::new(term),
            name: "next".into(),
        }))
    };
    let given: fn(Term) -> TermKind = |term| {
        let make = leads_to(ModuleRef::Root(Vec::new()), "make", NameGround::Import);
        TermKind::ResultOf(Call {
            callee: Callee::Path(make),
            arguments: vec![term],
        })
    };
    for wrap in [argument, call, given] {
        let mut term = leaf();
        for _ in 1..DEEPEST_TERM {
            term = declared(wrap(term));
        }
        assert_eq!(term.nodes(), DEEPEST_TERM);
        let mut file = builder("fn run() {}");
        file.declare(DeclarationKind::Function, "fn run() {}", "run")
            .parameters = vec![Parameter {
            name: "deep".into(),
            term,
        }];
        let facts = file.build().unwrap();
        assert_eq!(facts.canonical().unwrap().facts().unwrap(), facts);
    }
}

#[test]
fn a_kept_text_that_is_not_what_the_facts_would_give_is_refused() {
    let text = builder("a").build().unwrap().canonical().unwrap();
    let text = text.text();
    let read = |text: String| CanonicalFacts::read(text).facts();
    assert!(read(text.to_owned()).is_ok());
    assert!(matches!(
        read(text.replacen('{', "{ ", 1)),
        Err(FactsRefused::NotCanonical)
    ));
    assert!(matches!(
        read(text.replacen('{', r#"{"note":"kept","#, 1)),
        Err(FactsRefused::NotCanonical)
    ));
    assert!(matches!(
        read(text.replacen('{', "", 1)),
        Err(FactsRefused::Unreadable(_))
    ));
    let broken = text.replacen(r#""lines""#, r#""words":["a","a"],"lines""#, 1);
    assert!(matches!(read(broken), Err(FactsRefused::Broken(_))));
}

#[test]
fn a_declaration_may_be_replaced_unless_its_facts_say_otherwise() {
    let kept = |replaceable: bool| {
        let mut file = builder("a");
        file.declare(DeclarationKind::Type, "a", "a").replaceable = replaceable;
        file.build().unwrap().canonical().unwrap()
    };
    assert!(!kept(true).text().contains("replaceable"));
    for replaceable in [true, false] {
        let read = kept(replaceable).facts().unwrap();
        assert_eq!(read.declarations[0].replaceable, replaceable);
    }
}

#[test]
fn what_a_declaration_does_not_say_is_not_written() {
    let kept = |rebound: bool, on_type: bool| {
        let mut file = builder("a");
        let declaration = file.declare(DeclarationKind::Method, "a", "a");
        declaration.rebound = rebound;
        declaration.on_type = on_type;
        file.build().unwrap().canonical().unwrap()
    };
    let silent = kept(false, false);
    assert!(!silent.text().contains("rebound") && !silent.text().contains("on_type"));
    for (rebound, on_type) in [(true, false), (false, true), (false, false)] {
        let read = kept(rebound, on_type).facts().unwrap();
        let own = &read.declarations[0];
        assert_eq!((own.rebound, own.on_type), (rebound, on_type));
    }
}
