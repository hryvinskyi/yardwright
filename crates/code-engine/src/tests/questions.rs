//! What a question names, in whatever language it is asked.

use yw_code_model::answer::{Found, FoundBy};
use yw_code_model::gaps::{Gap, GapReason, StopReason};
use yw_code_model::interfaces::Side;
use yw_code_model::names::Ecosystem;
use yw_code_model::packages::SourceRoot;

use super::programs::{
    an_operation, describing, explored, limits, place, program, repository, roots, wide,
    with_reader,
};
use super::support::{Graph, a_package, a_root};
use crate::{EngineError, Likely, Question};

const MAIL: &str = "
trait Transport
  fn send
  fn settle
end
type Catalog
  fn items
  field items
end
type Store
end
fn deliverLetter { Transport.send }
fn fetch
type Client
end
block Client : Transport
  fn send
end
";

fn world() -> Graph {
    program(&[
        ("mail", MAIL),
        ("old/stock", "fn reserve"),
        ("shop/stock", "type Store\nend\nfn count\nfn reserve"),
    ])
}

#[test]
fn a_question_leads_to_what_it_names_whatever_words_stand_around() {
    use Found::{Ambiguous, No, Yes};
    use FoundBy::{Address, Name, Words};
    let graph = world();
    let at_send = place(&graph, "src/mail.rs", "L1;");
    let at_call = format!("що тут: {}?", place(&graph, "src/mail.rs", "w10_0;"));
    let rows: &[(&str, Found, FoundBy, &[&str])] = &[
        // The words around a name are declared nowhere, in any language.
        (
            "Хто використовує Transport::send і що доведеться перевірити?",
            Yes,
            Name,
            &["mail#Transport::send"],
        ),
        ("Who uses `fetch`, and why?", Yes, Name, &["mail#fetch"]),
        // Where a name is found, plain words are not tried as names.
        ("does `count` fetch", Yes, Name, &["shop/stock#count"]),
        ("(see deliverLetter)", Yes, Name, &["mail#deliverLetter"]),
        ("fetch", Yes, Name, &["mail#fetch"]),
        (
            "from fetch to count",
            Yes,
            Name,
            &["mail#fetch", "shop/stock#count"],
        ),
        // Places come before names.
        (&at_send, Yes, Address, &["mail#Transport::send"]),
        (&at_call, Yes, Address, &["mail#Transport::send"]),
        (
            "src/mail.rs#Catalog::items()",
            Yes,
            Address,
            &["mail#Catalog::items"],
        ),
        // Every language's way to write a member, and what tells a method from a field.
        ("Catalog::items()", Yes, Name, &["mail#Catalog::items"]),
        ("Catalog.items()", Yes, Name, &["mail#Catalog::items"]),
        (
            "$catalog Catalog->items()",
            Yes,
            Name,
            &["mail#Catalog::items"],
        ),
        (
            "Catalog.items",
            Ambiguous,
            Name,
            &["mail#Catalog::items", "mail#Catalog::items"],
        ),
        // As an answer itself writes the member of a block, and as code does.
        (
            "src/mail.rs#<Client as Transport>::send",
            Yes,
            Address,
            &["mail#<Client as Transport>::send"],
        ),
        (
            "what is <Client as Transport>::send?",
            Yes,
            Name,
            &["mail#<Client as Transport>::send"],
        ),
        (
            "Client::send",
            Yes,
            Name,
            &["mail#<Client as Transport>::send"],
        ),
        // A star asks for all that begin so, which is no choice.
        (
            "Transport::se*",
            Yes,
            Name,
            &["mail#Transport::send", "mail#Transport::settle"],
        ),
        // One name of two definitions, and the modules that tell them apart.
        (
            "Store",
            Ambiguous,
            Name,
            &["mail#Store", "shop/stock#Store"],
        ),
        ("shop\\stock\\Store", Yes, Name, &["shop/stock#Store"]),
        // The longest part of what stands before a name decides.
        ("shop::stock::reserve", Yes, Name, &["shop/stock#reserve"]),
        // Nothing has such a name, and one definition has the word in its own.
        ("чому letter", Yes, Words, &["mail#deliverLetter"]),
        // Among several words a name of two definitions leaves a choice, so none of them is a name.
        (
            "fetch or reserve the letters",
            Ambiguous,
            Words,
            &[
                "mail#deliverLetter",
                "mail#fetch",
                "old/stock#reserve",
                "shop/stock#reserve",
            ],
        ),
        ("nothingOfTheKind", No, Name, &[]),
    ];
    for (question, found, found_by, expected) in rows {
        let answer = explored(&graph, question, wide()).unwrap();
        assert_eq!(roots(&answer.result), *expected, "{question}");
        assert_eq!(answer.found(), *found, "{question}");
        for root in &answer.result.roots {
            assert_eq!(root.found_by, *found_by, "{question}");
        }
    }
    // What `()` leaves out is the field of the same name.
    let called = explored(&graph, "Catalog::items()", wide()).unwrap();
    let kind = called.result.nodes[0].kind;
    assert_eq!(kind, yw_code_model::facts::DeclarationKind::Method);
}

#[test]
fn only_a_question_that_names_nothing_leads_by_its_words_to_what_is_likely() {
    let graph = world();
    let symbol = |at: &str| graph.symbol(at);
    let letter = symbol("src/mail.rs#deliverLetter()");
    let choice = [
        symbol("src/old/stock.rs#reserve()"),
        symbol("src/shop/stock.rs#reserve()"),
    ];
    for (question, expected) in [
        ("чому letter", Some(vec![letter])),
        ("чому довго", Some(vec![])),
        // A word that is the name of a definition names it.
        ("fetch the letter", None),
        // The only word asks for all definitions of its name, and beside another it is just a word.
        ("why reserve", None),
        ("reserve anew", Some(choice.to_vec())),
        // What can only be a name is one, although nothing is declared so.
        ("`letter`", None),
    ] {
        let question = Question::parse(question).unwrap();
        let found = graph.engine().by_words(&question).unwrap();
        assert_eq!(found, expected, "{}", question.text());
    }
}

#[test]
fn a_word_that_only_holds_a_sentence_together_is_a_name_alone_or_where_it_is_marked_as_one() {
    let graph = program(&[("a", "fn fetch\nfn from\nfn to\ntype Which\nend")]);
    let rows: &[(&str, &[&str])] = &[
        ("Which of them fetch (from/to)?", &["a#fetch"]),
        ("from", &["a#from"]),
        ("does `from` fetch", &["a#from"]),
        // It does not stand in for a name that is not found.
        ("is `gone` from here", &[]),
    ];
    for (question, expected) in rows {
        let answer = explored(&graph, question, wide()).unwrap();
        assert_eq!(roots(&answer.result), *expected, "{question}");
    }
}

#[test]
fn among_what_words_lead_to_tests_come_last_and_then_the_better_match_comes_first() {
    let mut package = a_package("acme-post", Ecosystem::cargo(), "");
    package.roots = vec![
        a_root("src", "acme_post"),
        SourceRoot {
            test: true,
            ..a_root("src/checks", "")
        },
    ];
    let files = [
        ("a", "test fn late_letter_is_delivered"),
        ("b", "fn oldLetter"),
        ("c", "fn deliverLetter"),
        ("checks/d", "fn late_letter_delivery"),
    ];
    let graph = repository(&files).package(package).graph();
    let answer = explored(&graph, "deliver a late letter", wide()).unwrap();
    assert_eq!(
        roots(&answer.result),
        [
            "c#deliverLetter",
            "b#oldLetter",
            "a#late_letter_is_delivered",
            "checks/d#late_letter_delivery",
        ]
    );
}

#[test]
fn what_a_caller_found_likely_is_told_in_its_order_and_nothing_else_is_searched_for() {
    let graph = world();
    let explore = |question: &str, given: &[_]| {
        let question = Question::parse(question).unwrap();
        let likely = Likely::Given(given);
        let explored = graph.engine().explore(&question, likely, &wide(), None);
        explored.unwrap()
    };
    let given = [
        (graph.symbol("src/shop/stock.rs#count()"), FoundBy::Meaning),
        (graph.symbol("src/mail.rs#fetch()"), FoundBy::Words),
    ];
    let answer = explore("чому letter", &given);
    assert_eq!(roots(&answer.result), ["shop/stock#count", "mail#fetch"]);
    let found_by = answer.result.roots.iter().map(|root| root.found_by);
    let found_by: Vec<FoundBy> = found_by.collect();
    assert_eq!(found_by, [FoundBy::Meaning, FoundBy::Words]);
    // Likeness means none of them for sure.
    assert_eq!(answer.found(), Found::Ambiguous);
    assert!(answer.result.links.is_empty() && answer.result.paths.is_empty());

    assert_eq!(explore("чому letter", &[]).found(), Found::No);
    let named = explore("fetch", &given);
    assert_eq!(roots(&named.result), ["mail#fetch"]);
    assert_eq!(named.result.roots[0].found_by, FoundBy::Name);
}

#[test]
fn a_choice_is_a_list_of_addresses_and_nothing_is_said_of_their_uses() {
    let graph = program(&[
        ("a", "fn send\nfn one { send }"),
        ("b", "fn send\nfn two { send }"),
    ]);
    let answer = explored(&graph, "send", wide()).unwrap();
    assert_eq!(roots(&answer.result), ["a#send", "b#send"]);
    assert!(answer.result.links.is_empty());
    // A choice that is wider than an answer may be says so.
    let narrow = explored(&graph, "send", limits(8, 1)).unwrap();
    assert_eq!(narrow.stopped(), Some(StopReason::Nodes));
    assert_eq!(roots(&narrow.result), ["a#send"]);
}

#[test]
fn a_name_that_is_not_found_is_none_only_where_all_was_read() {
    let clean = program(&[("a", "fn send")]);
    let answer = explored(&clean, "Store::missing", wide()).unwrap();
    assert_eq!((answer.found(), answer.gaps().len()), (Found::No, 0));

    let broken = Gap {
        path: Some(super::support::path("src/b.rs")),
        ..Gap::new(GapReason::GrammarError)
    };
    let graph = with_reader(program(&[("a", "fn send")]), |reader| {
        reader.with_gaps(vec![broken.clone()])
    });
    let answer = explored(&graph, "Store::missing", wide()).unwrap();
    assert_eq!(answer.found(), Found::Incomplete);
    assert_eq!(answer.gaps(), [broken]);

    // A macro may declare what its text names.
    let hidden = program(&[("a", "fn send\ntop !missing")]);
    let answer = explored(&hidden, "Store::missing", wide()).unwrap();
    assert_eq!(answer.found(), Found::Incomplete);

    // A file that nothing reads hides the names that stand in it, and no others.
    let beside = |word: &str| {
        let files = repository(&[("a", "fn send")]);
        let files = files.file("conf/app.yaml", "conf::app", word, |file| file.word(word));
        files.graph()
    };
    let answer = explored(&beside("other"), "Store::missing", wide()).unwrap();
    assert_eq!((answer.found(), answer.gaps().len()), (Found::No, 0));
    let document = vec![an_operation(Side::Unstated, "conf/app.yaml", None)];
    for (word, question, found) in [
        ("missing", "Store::missing", Found::Incomplete),
        ("send", "send()", Found::Yes),
    ] {
        let answer = explored(&beside(word), question, wide()).unwrap();
        assert_eq!(answer.found(), found, "{word}");
        let [gap] = answer.gaps() else {
            panic!("one gap and not {:?}", answer.gaps());
        };
        assert_eq!(gap.reason, GapReason::UnknownLanguage);
        assert_eq!(gap.path, Some(super::support::path("conf/app.yaml")));
        let told = format!("{word} stands here, and nothing reads the file");
        assert_eq!(gap.detail, Some(told));

        let answer = explored(
            &describing(beside(word), document.clone()),
            question,
            wide(),
        )
        .unwrap();
        let told = format!("{word} stands here, and of this document only the operations are read");
        assert_eq!(answer.gaps()[0].detail, Some(told));
    }

    // Beside a name that is found, one that is not is told.
    let answer = explored(&clean, "`send` or Store::missing", wide()).unwrap();
    assert_eq!(answer.found(), Found::Yes);
    let [gap] = answer.gaps() else {
        panic!("one gap and not {:?}", answer.gaps());
    };
    assert_eq!(gap.reason, GapReason::UnresolvedName);
    assert!(gap.detail.as_ref().unwrap().contains("Store::missing"));
}

#[test]
fn a_question_beyond_its_limits_is_refused_with_the_limit() {
    let many = |count: usize| {
        let names: Vec<String> = (0..count).map(|own| format!("name_{own}")).collect();
        names.join(" ")
    };
    assert!(Question::parse(&many(16)).is_ok());
    let refused = Question::parse(&many(17)).unwrap_err();
    assert!(matches!(refused, EngineError::TooManyNames { most: 16 }));
    // Characters count, not bytes.
    assert!(Question::parse(&"ї".repeat(2000)).is_ok());
    let refused = Question::parse(&"ї".repeat(2001)).unwrap_err();
    assert!(matches!(
        refused,
        EngineError::QuestionTooLong { most: 2000 }
    ));
    assert!(refused.to_string().contains("2000"));
    let refused = Question::parse(" ?! ").unwrap_err();
    assert!(matches!(refused, EngineError::EmptyQuestion));
}
