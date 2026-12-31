//! What a question names, in whatever language it is asked.

use std::collections::BTreeMap;

use yw_code_model::answer::{Found, FoundBy};
use yw_code_model::facts::DeclarationKind;
use yw_code_model::fakes::FactsBuilder;
use yw_code_model::gaps::{Gap, GapReason, StopReason};
use yw_code_model::interfaces::Side;
use yw_code_model::names::{Ecosystem, RepositoryId};
use yw_code_model::packages::SourceRoot;

use super::programs::{
    an_operation, describing, explored, limits, links, place, program, repository, roots, wide,
    with_reader,
};
use super::support::{
    Endless, Graph, Repository, a_package, a_root, build_outside, directory, far_send,
};
use crate::{Engine, EngineError, Likely, Question, Scope, Visible};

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

/// What a place is, and what is told of it: whether something was found, the roots, and the reasons of
/// the gaps.
type AtPlace<'w> = (&'w str, Found, Vec<String>, Vec<GapReason>);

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
fn what_leaves_open_where_the_name_at_a_place_leads_is_told_with_what_it_leads_to() {
    use Found::{Ambiguous, Incomplete, Yes};
    use GapReason::{
        Conditional, ConflictingEvidence, ExternalPackage, UnknownReceiver, UnresolvedName,
    };
    let text = "fn asks { .persist ~store::open store::open !open }";
    let graph = || program(&[("store", "fn open"), ("use", text)]);
    // A build leads the name into another package.
    let led_away = |word: &str| {
        let graph = graph();
        let reference = graph.reference("src/use.rs", &format!("{word};"), word);
        let far = build_outside("one", "1", reference, far_send("far", "1.0.0"));
        graph.bound(vec![far])
    };
    let open = || vec!["store#open".to_owned()];
    let nothing = Vec::new;
    let unknown = "of something unknown";
    let uncovered = "covered by no reference";
    let disputed = "here by the text and outside by a build";
    let rows: [(Graph, &str, AtPlace<'_>); 6] = [
        (graph(), "w0_2", ("sure", Yes, open(), vec![])),
        (
            graph(),
            "w0_1",
            ("possible", Yes, open(), vec![Conditional]),
        ),
        (
            graph(),
            "w0_0",
            (unknown, Incomplete, nothing(), vec![UnknownReceiver]),
        ),
        (
            graph(),
            "w0_3",
            (uncovered, Incomplete, nothing(), vec![UnresolvedName]),
        ),
        (
            led_away("w0_0"),
            "w0_0",
            ("outside", Incomplete, nothing(), vec![ExternalPackage]),
        ),
        (
            led_away("w0_2"),
            "w0_2",
            (disputed, Ambiguous, open(), vec![ConflictingEvidence]),
        ),
    ];
    let (mut told, mut expected) = (Vec::new(), Vec::new());
    for (graph, word, row) in rows {
        let at = place(&graph, "src/use.rs", &format!("{word};"));
        // No step is taken from what is found, so that no link tells the doubt.
        let answer = explored(&graph, &at, limits(0, 200)).unwrap();
        let reasons = answer.gaps().iter().map(|gap| gap.reason);
        let reasons: Vec<GapReason> = reasons.collect();
        told.push((row.0, answer.found(), roots(&answer.result), reasons));
        expected.push(row);
    }
    assert_eq!(told, expected);
}

#[test]
fn a_name_that_means_one_definition_counts_also_beside_a_choice_that_holds_it() {
    let graph = program(&[(
        "a",
        "
        type Queue
          fn run
        end
        type Other
          fn run
        end
        fn user { Queue.run }
        ",
    )]);
    let exact = "src/a.rs#Queue::run";
    let told = [format!("{exact} run()"), format!("run() {exact}")].map(|question| {
        let result = explored(&graph, &question, wide()).unwrap().result;
        let found_by = result.roots.iter().map(|root| root.found_by);
        let found_by: BTreeMap<String, FoundBy> =
            roots(&result).into_iter().zip(found_by).collect();
        let beside = explored(&graph, &format!("{question} `user`"), wide()).unwrap();
        (
            links(&result),
            found_by["a#Queue::run"],
            beside.result.paths.len(),
        )
    });
    let uses = vec!["1 a#user calls a#Queue::run".to_owned()];
    let expected = (uses, FoundBy::Address, 1);
    assert_eq!(told, [expected.clone(), expected]);
}

#[test]
fn the_part_of_a_name_that_nothing_around_the_definition_has_is_told() {
    let mut package = a_package("acme-post", Ecosystem::cargo(), "");
    package.roots = vec![a_root("src", "acme_post")];
    let files = repository(&[("queue", "type Queue\n  fn run\nend")]);
    let graph = files.package(package).graph();
    let rows = [
        ("queue::Queue::run", None),
        ("billing::Queue::run", Some("billing")),
        ("billing::other::queue::Queue::run", Some("billing::other")),
        // What names the package or the repository stands around no definition.
        ("acme_post::queue::Queue::run", None),
        ("crate::queue::Queue::run", None),
        ("widgets::queue::Queue::run", None),
        ("billing::acme_post::Queue::run", Some("billing::acme_post")),
    ];
    let mut told = Vec::new();
    for (question, _) in rows {
        let answer = explored(&graph, question, wide()).unwrap();
        assert_eq!(answer.found(), Found::Yes, "{question}");
        assert_eq!(roots(&answer.result), ["queue#Queue::run"], "{question}");
        let gaps = answer.gaps().iter();
        let gaps = gaps.map(|gap| (gap.reason, gap.detail.clone().unwrap_or_default()));
        told.push((question, gaps.collect::<Vec<_>>()));
    }
    let expected = rows.map(|(question, part)| {
        let gap = part.map(|part| {
            let told = format!("nothing that holds the definition is called {part}");
            (GapReason::UnresolvedName, told)
        });
        (question, gap.into_iter().collect::<Vec<_>>())
    });
    assert_eq!(told, expected);
}

#[test]
fn a_definition_at_the_root_of_a_package_has_the_name_of_the_package_before_its_own() {
    let files: [(&str, &str, &[&str]); 9] = [
        ("kit/src/lib.rs", "kit::src", &["wire", "boot"]),
        (
            "kit/src/queue.rs",
            "kit::src::queue",
            &["boot", "push", "send"],
        ),
        ("kit/src/deep/queue.rs", "kit::src::deep::queue", &["send"]),
        ("kit/src/bin/extra.rs", "kit::src::bin::extra", &["tool"]),
        ("app/src/index.ts", "app::src", &["panel"]),
        ("app/src/view.ts", "app::src::view", &["render"]),
        ("post/src/Letter.php", "Acme::Post", &["letter"]),
        ("post/src/Mail/Sender.php", "Acme::Post::Mail", &["sender"]),
        ("main.rs", "", &["top"]),
    ];
    let text = |names: &[&str]| -> String {
        let one = |name: &&str| format!("fn {name}() {{}}\n");
        names.iter().map(one).collect()
    };
    let written = |all: Repository, (at, module, names): (&str, &str, &[&str])| {
        all.file(at, module, &text(names), |file| {
            for name in names {
                let piece = format!("fn {name}() {{}}");
                file.declare(DeclarationKind::Function, &piece, name);
            }
        })
    };
    let shape = "enum Shape { Small }\ntrait Frame { fn carry(); }";
    let files = files.into_iter().fold(Repository::default(), written);
    let files = files.file("kit/src/shape.rs", "kit::src::shape", shape, |file| {
        file.declare(DeclarationKind::Enum, "enum Shape { Small }", "Shape");
        file.declare(DeclarationKind::Variant, "Small", "Small");
        file.declare(
            DeclarationKind::Trait,
            "trait Frame { fn carry(); }",
            "Frame",
        );
        file.declare(DeclarationKind::Method, "fn carry();", "carry");
    });
    // Two packages may stand in one directory, each of its own ecosystem.
    let beside = a_package("site", Ecosystem::npm(), "kit");
    let mut kit = a_package("acme-kit", Ecosystem::cargo(), "kit");
    let alone = SourceRoot {
        each_file_alone: true,
        ..a_root("kit/src/bin", "")
    };
    kit.roots = vec![a_root("kit/src", "acme_kit"), alone];
    let mut app = a_package("app", Ecosystem::npm(), "app");
    app.roots = vec![a_root("app/src", "app"), a_root("app", "app")];
    let mut post = a_package("acme/post", Ecosystem::composer(), "post");
    post.roots = vec![a_root("post/src", "Acme::Post")];
    let files = files.package(beside).package(kit);
    let graph = files.package(app).package(post).graph();

    let inside =
        |name: &str, whole: &str| Some(format!("nothing called {name} stands directly in {whole}"));
    let rows: [(&str, &[&str], Option<String>); 19] = [
        ("acme_kit::wire", &["kit/src/lib#wire"], None),
        ("crate::wire", &["kit/src/lib#wire"], None),
        ("widgets::wire", &["kit/src/lib#wire"], None),
        ("app::panel", &["app/src/index.ts#panel"], None),
        ("widgets::letter", &["post/src/Letter.php#letter"], None),
        ("widgets::top", &["main#top"], None),
        ("post::letter", &["post/src/Letter.php#letter"], None),
        // Each file of a directory of programs is the root of one.
        ("crate::tool", &["kit/src/bin/extra#tool"], None),
        // What stands where the name says goes before what stands deeper.
        ("crate::boot", &["kit/src/lib#boot"], None),
        ("crate::queue::send", &["kit/src/queue#send"], None),
        // A root may pass on what stands in a module below it, so such a name is no mistake for sure.
        (
            "acme_kit::push",
            &["kit/src/queue#push"],
            inside("push", "acme_kit"),
        ),
        (
            "app::render",
            &["app/src/view.ts#render"],
            inside("render", "app"),
        ),
        (
            "crate::Small",
            &["kit/src/shape#Shape::Small"],
            inside("Small", "crate"),
        ),
        (
            "crate::Frame::carry",
            &["kit/src/shape#Frame::carry"],
            inside("carry", "crate::Frame"),
        ),
        // What only a type has, no module passes on.
        ("crate::carry", &[], None),
        // A namespace holds what is declared in it, and nothing else.
        ("Acme::Post::letter", &["post/src/Letter.php#letter"], None),
        ("Acme::Post::sender", &[], None),
        ("acme_kit::panel", &[], None),
        ("billing::wire", &[], None),
    ];
    let mut told = Vec::new();
    for (question, ..) in &rows {
        let answer = explored(&graph, question, wide()).unwrap();
        let gaps = answer
            .gaps()
            .iter()
            .map(|gap| gap.detail.clone().unwrap_or_default());
        let gaps: Vec<String> = gaps.collect();
        told.push((*question, answer.found(), roots(&answer.result), gaps));
    }
    let expected = rows.map(|(question, names, gap)| {
        let found = if names.is_empty() {
            Found::No
        } else {
            Found::Yes
        };
        let names = names.iter().map(|name| (*name).to_owned()).collect();
        (question, found, names, gap.into_iter().collect())
    });
    assert_eq!(told, expected);
}

#[test]
fn a_module_called_like_a_package_takes_nothing_from_the_root_of_that_package() {
    let text = "fn open() {} type Db { fn read() {} }";
    let both = [
        ("store/src/lib.rs", "store::src"),
        ("server/src/store.rs", "server::src::store"),
    ];
    let files = both
        .into_iter()
        .fold(Repository::default(), |all, (at, module)| {
            all.file(at, module, text, |file| {
                file.declare(DeclarationKind::Function, "fn open() {}", "open");
                file.declare(DeclarationKind::Type, "type Db { fn read() {} }", "Db");
                file.declare(DeclarationKind::Method, "fn read() {}", "read");
            })
        });
    let package = |name: &str| {
        let mut package = a_package(name, Ecosystem::cargo(), name);
        package.roots = vec![a_root(&format!("{name}/src"), name)];
        package
    };
    let files = files.package(package("store"));
    let graph = files.package(package("server")).graph();
    let rows = [
        (
            "store::open",
            ["server/src/store#open", "store/src/lib#open"],
        ),
        (
            "store::Db::read",
            ["server/src/store#Db::read", "store/src/lib#Db::read"],
        ),
    ];
    for (question, expected) in rows {
        let answer = explored(&graph, question, wide()).unwrap();
        assert_eq!(roots(&answer.result), expected, "{question}");
        assert_eq!(answer.found(), Found::Ambiguous, "{question}");
    }
}

#[test]
fn the_name_of_a_package_in_front_chooses_among_definitions_of_several_packages() {
    let text = "type Queue\n  fn run\nend";
    let graph = repository(&[("mail/queue", text), ("chat/queue", text)])
        .package(a_package("acme-mail", Ecosystem::cargo(), "src/mail"))
        .package(a_package("acme-chat", Ecosystem::cargo(), "src/chat"))
        .graph();
    let answer = explored(&graph, "acme_mail::queue::Queue::run", wide()).unwrap();
    assert_eq!(roots(&answer.result), ["mail/queue#Queue::run"]);
    assert_eq!(answer.gaps(), []);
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
        let found = found.map(|found| found.definitions);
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
fn however_many_tests_match_better_they_hide_no_other_definition_without_a_word() {
    let question = "where is a refund rounded";
    let found = |files: u32| {
        let many = (0..files).map(|file| {
            let one = |number: u32| format!("test fn refund_rounded_{file}_{number}\n");
            (format!("checks{file}"), (0..1000).map(one).collect())
        });
        let mut files: Vec<(String, String)> = many.collect();
        files.push(("total".to_owned(), "fn refundTotal".to_owned()));
        let files: Vec<(&str, &str)> = files
            .iter()
            .map(|(name, text)| (name.as_str(), text.as_str()))
            .collect();
        let graph = program(&files);
        let answer = explored(&graph, question, wide()).unwrap();
        let by_words = graph.engine().by_words(&Question::parse(question).unwrap());
        // Who looks for likely definitions by themselves learns of it as well.
        let is_cut = by_words.unwrap().unwrap().is_cut;
        assert_eq!(is_cut, answer.stopped().is_some());
        let roots = roots(&answer.result);
        let is_first = roots.first().is_some_and(|one| one == "total#refundTotal");
        (roots.len(), is_first, answer.stopped())
    };
    // Behind very many the search ends, and the answer says so.
    let expected = [(10, true, None), (10, false, Some(StopReason::Nodes))];
    assert_eq!([1, 5].map(found), expected);

    // One of them that fits as well as the tests does not end the search for the others.
    let one = |number: u32| format!("test fn refund_rounded_{number}\n");
    let checks: String = (1..1000).map(one).collect();
    let files = [
        ("a", "fn refund_rounded"),
        ("b", &checks),
        ("c", "fn refundTotal"),
    ];
    let answer = explored(&program(&files), question, wide()).unwrap();
    let first: Vec<String> = roots(&answer.result).into_iter().take(2).collect();
    assert_eq!(first, ["a#refund_rounded", "c#refundTotal"]);
    assert_eq!(answer.stopped(), None);
}

#[test]
fn what_a_caller_found_likely_is_told_in_its_order_and_nothing_else_is_searched_for() {
    let graph = world();
    let explore_cut = |question: &str, definitions: &[_], is_cut| {
        let question = Question::parse(question).unwrap();
        let likely = Likely::Given {
            definitions,
            is_cut,
        };
        let explored = graph.engine().explore(&question, likely, &wide(), None);
        explored.unwrap()
    };
    let explore = |question: &str, given: &[_]| explore_cut(question, given, false);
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
    assert_eq!(answer.stopped(), None);
    // That the caller did not look at all is told of the answer.
    let cut = explore_cut("чому letter", &given, true);
    assert_eq!(cut.stopped(), Some(StopReason::Nodes));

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

    // Of very many places that were not read some are told, and how many there are besides.
    let details = |count: u32| {
        let one = |own: u32| Gap {
            path: Some(super::support::path(&format!("src/b{own}.rs"))),
            ..Gap::new(GapReason::GrammarError)
        };
        let graph = with_reader(program(&[("a", "fn send")]), |reader| {
            reader.with_gaps((0..count).map(one).collect())
        });
        let answer = explored(&graph, "Store::missing", wide()).unwrap();
        let details = answer.gaps().iter().filter_map(|gap| gap.detail.clone());
        details.collect::<Vec<String>>()
    };
    assert_eq!(details(20), Vec::<String>::new());
    assert_eq!(details(21), ["1 more place was not read"]);
    assert_eq!(details(22), ["2 more places were not read"]);

    // A macro may declare what its text names.
    let hidden = program(&[("a", "fn send\ntop !missing")]);
    let answer = explored(&hidden, "Store::missing", wide()).unwrap();
    assert_eq!(answer.found(), Found::Incomplete);

    // Of very many files that may hide it some are named, and it is told that there are more.
    let files: Vec<String> = (0..21).map(|own| format!("f{own}")).collect();
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|at| (at.as_str(), "top !missing"))
        .collect();
    let answer = explored(&program(&files), "missing()", wide()).unwrap();
    let of_no_file = answer.gaps().iter().filter(|gap| gap.path.is_none());
    let details: Vec<Option<&str>> = of_no_file.map(|gap| gap.detail.as_deref()).collect();
    let more = "more files hold missing where no reference covers it";
    assert_eq!((answer.gaps().len(), details), (21, vec![Some(more)]));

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
        ("missing", "missing", Found::Incomplete),
        ("missing", "anything missing", Found::Incomplete),
        ("send", "send()", Found::Yes),
    ] {
        let answer = explored(&beside(word), question, wide()).unwrap();
        assert_eq!(answer.found(), found, "{question}");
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
fn a_question_says_once_of_how_many_files_the_words_are_not_known() {
    let files = ["src/open/one.yaml", "src/closed/two.yaml"];
    let files = files
        .into_iter()
        .fold(repository(&[("open/a", "fn send")]), |all, at| {
            all.file(at, "plain", "text", FactsBuilder::without_words)
        });
    let graph = files.graph();
    let widgets = RepositoryId::parse("widgets").unwrap();
    let all = Scope::default().open(widgets.clone()).whole_project();
    let a_part = Scope::default().open_below(widgets, directory("src/open"));
    // Of a file that is closed not even its number is told.
    for (scope, files) in [(all, "2 files"), (a_part, "1 file")] {
        let visible = Visible::of(Some(&graph.reader), &scope).unwrap();
        let engine = Engine::new(&visible, &Endless).within(&scope);
        let question = Question::parse("`missing` or Store::absent").unwrap();
        let answer = engine
            .explore(&question, Likely::Own, &wide(), None)
            .unwrap();
        assert_eq!(answer.found(), Found::Incomplete, "{files}");
        let [gap] = answer.gaps() else {
            panic!("one gap and not {:?}", answer.gaps());
        };
        assert_eq!(gap.reason, GapReason::TextUnavailable);
        let detail = gap.detail.clone().unwrap_or_default();
        assert!(detail.contains(&format!(" {files} but ")), "{detail}");
    }
}

#[test]
fn of_very_many_words_that_name_nothing_the_answer_says_how_many_were_not_looked_for() {
    let clean = program(&[("a", "fn send")]);
    let words = |count: u32| {
        let words: Vec<String> = (0..count).map(|own| format!("word{own}")).collect();
        let answer = explored(&clean, &words.join(" "), wide()).unwrap();
        let details = answer.gaps().iter().map(|gap| gap.detail.clone().unwrap());
        (answer.found(), details.collect::<Vec<_>>())
    };
    assert_eq!(words(16), (Found::No, Vec::new()));
    for (count, told) in [
        (17, "1 more word was not looked for"),
        (18, "2 more words were not looked for"),
    ] {
        assert_eq!(words(count), (Found::Incomplete, vec![told.to_owned()]));
    }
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

    // Of plain words those count that name a definition, which only the code tells.
    let word = |own: u32| format!("word{own}");
    let declared: String = (0..17).map(|own| format!("fn {}\n", word(own))).collect();
    let graph = program(&[("a", &declared)]);
    let is_refused = |(count, beside): (u32, &str)| {
        let words: Vec<String> = (0..count).map(word).collect();
        let question = format!("{} {beside}", words.join(" "));
        let answer = explored(&graph, &question, limits(0, 200));
        matches!(answer, Err(EngineError::TooManyNames { most: 16 }))
    };
    let refused = [(16, "beside others"), (17, ""), (16, "`gone`")].map(is_refused);
    assert_eq!(refused, [false, true, true]);
}
