//! A question over several repositories: how a name leads from one into another.

use std::collections::BTreeSet;

use yw_code_model::answer::{Answer, Continuation, ContinuationRefused, Exploration, Found, Link};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::{Confidence, Evidence, InterfaceDocument};
use yw_code_model::facts::{DeclarationKind, ModuleRef, NameGround, NamePath, Target, Visibility};
use yw_code_model::fakes::{MemoryGraph, leads_to};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::interfaces::{InterfaceFact, Protocol, Side};
use yw_code_model::names::{Ecosystem, RepositoryId};
use yw_code_model::packages::{Dependency, Package};
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::reader::GraphReader;
use yw_code_model::snapshot::Version;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::programs::{
    consumers, limits, link, links, names, repository, tests, wide, with_reader,
};
use super::support::{
    Graph, Repository, a_dependency, a_package, a_root, absolute, build_outside, caller, candidate,
    far_send, member, named, one_of, path, under, with_origin,
};
use crate::{Delta, Engine, EngineError, Federation, Limits, Question};

fn id(name: &str) -> RepositoryId {
    RepositoryId::parse(name).unwrap()
}

/// The graph as that of a repository of this name. Its files and its packages decide its snapshot.
fn of(name: &str, graph: Graph) -> Graph {
    with_reader(graph, |reader| {
        let old = reader.version().clone();
        let packages = reader.packages().unwrap();
        let snapshot = format!("{name} {} {packages:?}", old.snapshot);
        let snapshot = Digest::of(snapshot.as_bytes());
        reader.with_version(Version {
            repository: id(name),
            snapshot,
            ..old
        })
    })
}

/// The package `far`, whose code begins at the module `src::lib`.
fn far(version: Option<&str>) -> Package {
    let mut package = a_package("far", Ecosystem::cargo(), "");
    package.version = version.map(str::to_owned);
    package.roots = vec![a_root("src/lib", "far")];
    package
}

const LIBRARY: &[(&str, &str)] = &[("lib", "fn post { own }\nfn own")];

fn library(name: &str, version: Option<&str>) -> Graph {
    of(name, repository(LIBRARY).package(far(version)).graph())
}

fn needing_far(locked: &[&str]) -> Package {
    let mut package = a_package("app", Ecosystem::cargo(), "");
    package.dependencies = vec![Dependency {
        requirement: Some("^1".to_owned()),
        locked: locked.iter().map(|one| (*one).to_owned()).collect(),
        ..a_dependency("far", &[])
    }];
    package
}

const CONSUMER: &[(&str, &str)] = &[
    ("app", "fn ask { @far::post }\nfn top { ask }"),
    ("tests", "test fn asks { app::ask }"),
];

fn consumer(locked: &[&str]) -> Graph {
    of(
        "shop",
        repository(CONSUMER).package(needing_far(locked)).graph(),
    )
}

fn across<'a>(home: &'a Graph, others: &[&'a Graph]) -> Federation<'a, MemoryGraph> {
    let others = others.iter().map(|graph| &graph.reader).collect();
    Federation::new(home.engine(), others).unwrap()
}

fn ask(home: &Graph, others: &[&Graph], asked: &str) -> Answer<Exploration> {
    let question = Question::parse(asked).unwrap();
    across(home, others)
        .explore(&question, &[], &wide(), None)
        .unwrap()
}

/// The reasons of the gaps that name a repository, with it and their details.
fn doubts(answer: &Answer<Exploration>) -> Vec<(GapReason, String, String)> {
    let gaps = answer.gaps().iter();
    gaps.filter_map(|gap| {
        let repository = gap.repository.as_ref()?.to_string();
        Some((
            gap.reason,
            repository,
            gap.detail.clone().unwrap_or_default(),
        ))
    })
    .collect()
}

fn found<'l>(answer: &'l Answer<Exploration>, told: &str) -> &'l Link {
    let names = names(&answer.result.nodes);
    let mut links = answer.result.links.iter();
    links.find(|one| link(&names, one) == told).unwrap()
}

#[test]
fn a_use_of_another_repository_is_proven_when_it_locks_the_version_that_is_there() {
    let (library, consumer) = (library("library", Some("1.2.0")), consumer(&["1.2.0"]));
    let answer = ask(&library, &[&consumer], "`post`");
    assert_eq!(
        links(&answer.result),
        [
            "1 lib#post calls lib#own",
            "1 app#ask calls lib#post",
            "2 app#top calls app#ask",
            "2 tests#asks calls app#ask",
        ]
    );
    assert_eq!(answer.gaps(), []);
    let evidence = Evidence::Manifest {
        path: path("manifest"),
        package: "far".to_owned(),
        required: Some("^1".to_owned()),
        locked: vec!["1.2.0".to_owned()],
        provided: Some("1.2.0".to_owned()),
    };
    let one = found(&answer, "1 app#ask calls lib#post");
    assert_eq!(one.evidence(), [evidence]);
    // The place of a use is one of the repository that uses.
    assert_eq!(one.path(), &path("src/app.rs"));
    let told = tests(&answer.result.nodes, &answer.result.tests);
    assert_eq!(told, ["tests#asks leads to lib#post"]);

    assert_eq!(answer.actual.repository, id("library"));
    assert_eq!(answer.also, [consumer.reader.version().clone()]);
    let users: BTreeSet<String> = answer
        .result
        .nodes
        .iter()
        .map(|node| format!("{} {}", node.address.repository, node.address.qualified))
        .collect();
    let users: Vec<&str> = users.iter().map(String::as_str).collect();
    assert_eq!(
        users,
        [
            "library own",
            "library post",
            "shop ask",
            "shop asks",
            "shop top"
        ]
    );

    // The other way the same link is found.
    let answer = ask(&consumer, &[&library], "`top`");
    assert_eq!(
        links(&answer.result),
        [
            "1 app#top calls app#ask",
            "2 app#ask calls lib#post",
            "3 lib#post calls lib#own",
        ]
    );
    let way = ask(&consumer, &[&library], "`top` `ask`");
    assert_eq!(way.result.paths[0].found, Found::Yes);
}

#[test]
fn a_use_is_only_possible_when_the_versions_differ_or_nobody_states_the_one() {
    for (locked, provided, words) in [
        (&["1.2.0"][..], Some("2.0.0"), ["1.2.0", "2.0.0"]),
        (&["1.2.0"], None, ["1.2.0", "no version"]),
        (&[], Some("1.2.0"), ["no version", "1.2.0"]),
        (
            &["1.2.0", "2.0.0"],
            Some("2.0.0"),
            ["1.2.0, 2.0.0", "2.0.0"],
        ),
    ] {
        let (library, consumer) = (library("library", provided), consumer(locked));
        for (home, other, asked) in [
            (&library, &consumer, "`post`"),
            (&consumer, &library, "`ask`"),
        ] {
            let answer = ask(home, &[other], asked);
            let one = found(&answer, "1 app#ask may call lib#post");
            assert_eq!(one.confidence(), Confidence::Possible);
            let [(reason, place, detail)] = &doubts(&answer)[..] else {
                panic!("{locked:?} {provided:?}: {:?}", answer.gaps());
            };
            assert_eq!(*reason, GapReason::VersionUnknown);
            assert_eq!(place, "shop");
            for word in words.into_iter().chain(["shop", "library", "far"]) {
                assert!(detail.contains(word), "{detail}");
            }
        }
    }
}

#[test]
fn of_two_repositories_that_have_a_package_neither_is_surely_meant() {
    let (one, other) = (
        library("library", Some("1.2.0")),
        library("copy", Some("1.2.0")),
    );
    let consumer = consumer(&["1.2.0"]);
    let answer = ask(&consumer, &[&one, &other], "`ask`");
    let targets: Vec<(String, Confidence)> = answer
        .result
        .links
        .iter()
        .filter(|link| link.from().to_string().contains("app.rs#ask"))
        .map(|link| (link.to().to_string(), link.confidence()))
        .collect();
    assert_eq!(targets.len(), 2, "{targets:?}");
    assert!(targets[0].0.starts_with("copy:") && targets[1].0.starts_with("library:"));
    assert!(
        targets
            .iter()
            .all(|(_, sure)| *sure == Confidence::Possible)
    );
    let reasons: Vec<GapReason> = doubts(&answer).iter().map(|one| one.0).collect();
    assert_eq!(reasons, [GapReason::SeveralTargets]);
    // The order in which the repositories are given says nothing.
    let turned = ask(&consumer, &[&other, &one], "`ask`");
    assert_eq!(turned, answer);
}

#[test]
fn a_name_that_the_package_does_not_offer_links_nothing() {
    let offering = |files: &[(&str, &str)]| {
        let graph = repository(files).package(far(Some("1.2.0"))).graph();
        of("library", graph)
    };
    let consumer = consumer(&["1.2.0"]);
    let used = |library: &Graph| {
        let answer = ask(&consumer, &[library], "`ask`");
        let mut told = links(&answer.result);
        told.retain(|one| one.contains("app#ask calls"));
        (told, doubts(&answer).iter().map(|one| one.0).collect())
    };
    let nothing = (Vec::new(), vec![GapReason::ExternalPackage]);
    assert_eq!(used(&offering(&[("lib", "fn send")])), nothing);
    // It is there, and nothing passes it on to the name that was asked for.
    assert_eq!(
        used(&offering(&[("lib", ""), ("inner", "fn post")])),
        nothing
    );
    let passed = offering(&[("lib", "pass post = inner::post"), ("inner", "fn post")]);
    let found = ["1 app#ask calls inner#post".to_owned()];
    assert_eq!(used(&passed), (found.to_vec(), Vec::new()));

    let mut hidden = Repository::default().package(far(Some("1.2.0")));
    hidden = hidden.file("src/lib.rs", "src::lib", "fn post", |file| {
        let post = file.declare(DeclarationKind::Function, "fn post", "post");
        post.visibility = Visibility::Package;
    });
    assert_eq!(used(&of("library", hidden.graph())), nothing);
}

#[test]
fn what_may_be_a_use_in_another_repository_is_told_as_not_known() {
    let library = repository(&[("lib", "fn own"), ("inner", "fn post")]);
    let library = library.package(far(Some("1.2.0"))).graph();
    let unread = Gap {
        path: Some(path("src/lib.rs")),
        ..Gap::new(GapReason::GrammarError)
    };
    let library = with_reader(library, |reader| reader.with_gaps(vec![unread]));
    let library = of("library", library);
    let files = [
        ("app", "fn ask { @far::post }"),
        ("loose", "fn go { .post }"),
        ("macros", "fn hide { !post }"),
    ];
    let told = |package: Package| {
        let shop = of("shop", repository(&files).package(package).graph());
        let answer = ask(&library, &[&shop], "`post`");
        assert_eq!(links(&answer.result), [""; 0]);
        let doubts = doubts(&answer).into_iter();
        doubts
            .map(|(reason, place, _)| (place, reason))
            .collect::<BTreeSet<_>>()
    };
    let expected = [
        ("library", GapReason::GrammarError),
        ("shop", GapReason::UnknownReceiver),
        ("shop", GapReason::UnresolvedName),
    ];
    let expected = expected.map(|(place, reason)| (place.to_owned(), reason));
    assert_eq!(told(needing_far(&["1.2.0"])), BTreeSet::from(expected));
    // A repository that is built from nothing of it cannot mean it.
    let stranger = a_package("app", Ecosystem::cargo(), "");
    assert_eq!(told(stranger), BTreeSet::new());
}

#[test]
fn of_two_versions_under_two_names_the_one_that_is_named_counts() {
    let mut package = needing_far(&["1.2.0"]);
    package.dependencies.push(Dependency {
        locked: vec!["0.9.0".to_owned()],
        ..a_dependency("far", &["far_old"])
    });
    let shop = of("shop", repository(CONSUMER).package(package).graph());
    let answer = ask(&shop, &[&library("library", Some("1.2.0"))], "`ask`");
    assert!(links(&answer.result).contains(&"1 app#ask calls lib#post".to_owned()));
}

#[test]
fn a_name_that_is_equal_and_leads_to_no_package_links_nothing() {
    let library = library("library", Some("1.2.0"));
    // It has a `post` of its own, and one of a package that nobody here has.
    let files = [(
        "app",
        "fn ask { post @near::post }\nfn post\nfn also { @far::post }",
    )];
    let mut package = needing_far(&["1.2.0"]);
    package.dependencies.push(a_dependency("near", &[]));
    let stranger = of("stranger", repository(&files).package(package).graph());
    let answer = ask(&library, &[&stranger], "`post`");
    assert_eq!(
        links(&answer.result),
        ["1 lib#post calls lib#own", "1 app#also calls lib#post"]
    );
    let answer = ask(&stranger, &[&library], "`ask`");
    assert_eq!(links(&answer.result), ["1 app#ask calls app#post"]);
    // The same name of a package of another ecosystem is another package.
    let mut python = far(Some("1.2.0"));
    python.ecosystem = Ecosystem::python();
    let python = of("library", repository(LIBRARY).package(python).graph());
    let answer = ask(&python, &[&consumer(&["1.2.0"])], "`post`");
    assert_eq!(links(&answer.result), ["1 lib#post calls lib#own"]);
}

/// A repository whose function `ask` calls `send` so.
fn calling(target: Target) -> Graph {
    let text = "fn ask() { send() }";
    let graph = Repository::default()
        .package(needing_far(&["1.2.0"]))
        .file("src/app.rs", "src::app", text, |file| {
            caller(file, text, "ask", "send", target);
        })
        .graph();
    of("shop", graph)
}

fn far_name(name: &str) -> NamePath {
    leads_to(absolute("far"), name, NameGround::Import)
}

#[test]
fn a_member_of_a_type_of_a_package_is_found_and_proven_only_by_a_stated_type() {
    let lines = "
        type Client
          fn send
        end
        fn send
        ";
    let library = repository(&[("lib", lines)]).package(far(Some("1.2.0")));
    let library = of("library", library.graph());
    let client = || TermKind::Named {
        path: far_name("Client"),
        arguments: Vec::new(),
    };
    let conditional = {
        let mut one = candidate(absolute("far"), "send", NameGround::Import, 0);
        one.conditions = under(&["unix"]);
        one_of(vec![one])
    };
    let class = |term: Term| with_origin(Origin::Declared, TermKind::Class(Box::new(term)));
    for (target, expected) in [
        (
            member(named(far_name("Client")), "send"),
            "1 app#ask calls lib#Client::send",
        ),
        (
            member(class(named(far_name("Client"))), "send"),
            "1 app#ask calls lib#Client::send",
        ),
        (
            member(with_origin(Origin::Inferred, client()), "send"),
            "1 app#ask may call lib#Client::send",
        ),
        (Target::Path(far_name("send")), "1 app#ask calls lib#send"),
        (Target::Path(conditional), "1 app#ask may call lib#send"),
    ] {
        let consumer = calling(target.clone());
        let answer = ask(&consumer, &[&library], "`ask`");
        assert_eq!(links(&answer.result), [expected], "{target:?}");
        let is_doubted = !doubts(&answer).is_empty();
        assert_eq!(is_doubted, expected.contains("may"), "{target:?}");
    }
}

#[test]
fn the_word_of_a_build_proves_a_use_only_together_with_the_module_that_the_text_states() {
    let library = repository(&[("lib", "fn send")]).package(far(Some("1.2.0")));
    let library = of("library", library.graph());
    let bound = |graph: Graph| {
        let reference = graph.reference("src/app.rs", "{ send() }", "send");
        let word = build_outside("one", "1", reference, far_send("far", "1.2.0"));
        graph.bound(vec![word])
    };
    let stated = calling(Target::Path(far_name("send")));
    let unstated = calling(Target::Path(leads_to(
        ModuleRef::Tree(Vec::new()),
        "send",
        NameGround::Import,
    )));
    for (consumer, expected) in [
        (bound(stated), "1 app#ask calls lib#send"),
        (bound(unstated), "1 app#ask may call lib#send"),
    ] {
        let answer = ask(&consumer, &[&library], "`ask`");
        assert_eq!(links(&answer.result), [expected]);
    }
}

fn an_operation(side: Side, document: &str, handler: Option<&str>) -> InterfaceFact {
    InterfaceFact {
        side,
        protocol: Protocol::Http,
        document: path(document),
        title: "Widgets".to_owned(),
        version: Some("3".to_owned()),
        operation: "own".to_owned(),
        method: Some("GET".to_owned()),
        route: Some("/widgets/{id}".to_owned()),
        handler: handler.map(str::to_owned),
        site: Site {
            span: Span::default(),
            place: Place { line: 7, column: 3 },
        },
    }
}

fn describing(graph: Graph, facts: Vec<InterfaceFact>) -> Graph {
    with_reader(graph, |reader| reader.with_interfaces(facts))
}

#[test]
fn a_document_that_uses_an_operation_is_a_possible_use_of_what_serves_it() {
    let served = an_operation(Side::Provides, "api/served.json", Some("own"));
    let library = describing(library("library", None), vec![served]);
    let used = |change: &dyn Fn(&mut InterfaceFact)| {
        let mut fact = an_operation(Side::Uses, "api/used.json", None);
        fact.version = Some("2".to_owned());
        fact.operation = "fetch".to_owned();
        change(&mut fact);
        let graph = repository(&[("app", "fn fetch { 1 }\nfn top { fetch }\nfn own")]).graph();
        describing(of("shop", graph), vec![fact])
    };
    let linked = |consumer: &Graph| {
        let answer = ask(&library, &[consumer], "`own`");
        let told: Vec<String> = links(&answer.result)
            .into_iter()
            .filter(|one| !one.contains("lib#post"))
            .collect();
        (answer, told)
    };
    let by_document = "1 api/used.json#GET /widgets/{id} perhaps references lib#own";
    let (answer, told) = linked(&used(&|_| {}));
    assert_eq!(told, [by_document]);
    let document = |repository: &str, at: &str, version: &str| InterfaceDocument {
        repository: id(repository),
        document: path(at),
        version: Some(version.to_owned()),
    };
    let one = found(&answer, by_document);
    let expected = Evidence::Interface {
        provided: document("library", "api/served.json", "3"),
        used: document("shop", "api/used.json", "2"),
    };
    assert_eq!(one.evidence(), [expected]);
    assert_eq!(
        (one.path(), one.at().place.line),
        (&path("api/used.json"), 7)
    );

    let (_, told) = linked(&used(&|fact| {
        fact.route = Some("/widgets/{widget}".to_owned())
    }));
    assert_eq!(
        told,
        ["1 api/used.json#GET /widgets/{widget} perhaps references lib#own"]
    );
    let (_, told) = linked(&used(&|fact| fact.side = Side::Unstated));
    assert_eq!(told, [by_document]);
    let (_, told) = linked(&used(&|fact| fact.method = Some("get".to_owned())));
    assert_eq!(told.len(), 1);
    // Where the document leads to the code that uses it, the walk goes on from there.
    let by_code = used(&|fact| fact.handler = Some("fetch".to_owned()));
    let (_, told) = linked(&by_code);
    assert_eq!(
        told,
        [
            "1 app#fetch perhaps references lib#own",
            "2 app#top calls app#fetch"
        ]
    );
    let outwards = links(&ask(&by_code, &[&library], "`fetch`").result);
    assert_eq!(
        outwards,
        [
            "1 app#top calls app#fetch",
            "1 app#fetch perhaps references lib#own"
        ]
    );

    let changes: [&dyn Fn(&mut InterfaceFact); 7] = [
        &|fact| fact.method = Some("POST".to_owned()),
        &|fact| fact.method = None,
        &|fact| fact.route = Some("/widgets".to_owned()),
        &|fact| fact.route = Some("/gadgets/{id}".to_owned()),
        &|fact| fact.route = None,
        &|fact| fact.protocol = Protocol::Events,
        &|fact| fact.side = Side::Provides,
    ];
    for (number, change) in changes.into_iter().enumerate() {
        let consumer = used(&|fact| {
            fact.operation = "own".to_owned();
            change(fact);
        });
        assert_eq!(linked(&consumer).1, [""; 0], "{number}");
    }
}

#[test]
fn an_event_is_matched_by_its_channel_and_its_name() {
    let event = |side, channel: &str, name: &str, handler: Option<&str>| InterfaceFact {
        protocol: Protocol::Events,
        method: None,
        route: Some(channel.to_owned()),
        operation: name.to_owned(),
        ..an_operation(side, "api/events.json", handler)
    };
    let sent = event(Side::Provides, "orders", "OrderPlaced", Some("own"));
    let library = describing(library("library", None), vec![sent]);
    for (channel, name, many) in [
        ("orders", "OrderPlaced", 1),
        ("orders", "OrderCancelled", 0),
        ("returns", "OrderPlaced", 0),
    ] {
        let shop = of("shop", repository(&[("app", "fn top")]).graph());
        let shop = describing(shop, vec![event(Side::Uses, channel, name, None)]);
        let told = links(&ask(&library, &[&shop], "`own`").result);
        let by_events = told.iter().filter(|one| one.contains("events.json"));
        assert_eq!(by_events.count(), many, "{channel} {name}");
    }
}

#[test]
fn a_handler_that_several_functions_may_be_links_nothing() {
    let served = an_operation(Side::Provides, "api/served.json", Some("send"));
    let used = an_operation(Side::Uses, "api/used.json", None);
    let shop = of("shop", repository(&[("app", "fn top")]).graph());
    let shop = describing(shop, vec![used]);
    let many = |lines: &str| {
        let library = of("library", repository(&[("lib", lines)]).graph());
        let library = describing(library, vec![served.clone()]);
        ask(&library, &[&shop], "src/lib.rs:1:4").result.links.len()
    };
    assert_eq!(many("fn send"), 1);
    assert_eq!(many("fn send\ntest fn send"), 1);
    assert_eq!(many("fn send\ntype Other\n  fn send\nend"), 0);
}

#[test]
fn a_walk_goes_through_two_definitions_of_one_id_in_two_repositories() {
    // The first function of each file has the same id everywhere.
    let library = of(
        "library",
        repository(&[
            ("app", ""),
            ("lib", "fn post\nfn near { post }\nfn more { near }"),
        ])
        .package(far(Some("1.2.0")))
        .graph(),
    );
    let consumer = repository(&[
        ("app", ""),
        ("shop", "fn other\nfn ask { @far::post }\nfn top { ask }"),
    ]);
    let consumer = of("shop", consumer.package(needing_far(&["1.2.0"])).graph());
    let answer = ask(&library, &[&consumer], "`post`");
    assert_eq!(
        library.symbol("src/lib.rs#near()"),
        consumer.symbol("src/shop.rs#ask()")
    );
    assert_eq!(
        links(&answer.result),
        [
            "1 lib#near calls lib#post",
            "1 shop#ask calls lib#post",
            "2 lib#more calls lib#near",
            "2 shop#top calls shop#ask",
        ]
    );
}

#[test]
fn a_repository_that_is_named_and_not_there_is_told_and_nothing_more() {
    let (library, consumer) = (library("library", Some("1.2.0")), consumer(&["1.2.0"]));
    let question = Question::parse("`post`").unwrap();
    let federation = across(&library, &[&consumer]).without(id("secret"));
    let answer = federation.explore(&question, &[], &wide(), None).unwrap();
    let expected = (GapReason::NoSnapshot, "secret".to_owned(), String::new());
    assert_eq!(doubts(&answer), [expected]);
    assert_eq!(answer.also.len(), 1);

    let twice = Federation::new(library.engine(), vec![&consumer.reader, &library.reader]);
    assert!(matches!(twice, Err(EngineError::RepositoryTwice)));
}

#[test]
fn a_repository_alone_is_answered_for_as_it_is_without_others() {
    let library = library("library", Some("1.2.0"));
    let question = Question::parse("`post`").unwrap();
    let small = limits(8, 1);
    let alone = library.engine().explore(&question, &[], &small, None);
    let answer = across(&library, &[]).explore(&question, &[], &small, None);
    assert_eq!(answer.unwrap(), alone.unwrap());
}

/// Everything that an answer in parts of this size tells of links.
fn in_parts(federation: &Federation<'_, MemoryGraph>, limits: &Limits) -> (usize, Vec<String>) {
    let question = Question::parse("`post`").unwrap();
    let mut more: Option<Continuation> = None;
    let mut told = Vec::new();
    for number in 1..100 {
        let part = federation.explore(&question, &[], limits, more.as_ref());
        let part = part.unwrap();
        let links = part.result.links.iter();
        told.extend(links.map(|one| serde_json::to_string(one).unwrap()));
        more = part.more;
        if more.is_none() {
            told.sort();
            return (number, told);
        }
    }
    panic!("the parts have no end");
}

#[test]
fn an_answer_over_several_repositories_goes_on_only_over_the_same_ones() {
    let (library, consumer) = (library("library", Some("1.2.0")), consumer(&["1.2.0"]));
    let federation = across(&library, &[&consumer]);
    let (parts, told) = in_parts(&federation, &limits(8, 1));
    let (one, whole) = in_parts(&federation, &wide());
    assert!(parts > 2 && one == 1);
    assert_eq!(told, whole);

    let question = Question::parse("`post`").unwrap();
    let first = federation.explore(&question, &[], &limits(8, 1), None);
    let more = first.unwrap().more;
    let newer = self::consumer(&["1.2.1"]);
    for other in [across(&library, &[]), across(&library, &[&newer])] {
        let refused = other.explore(&question, &[], &limits(8, 1), more.as_ref());
        assert!(matches!(
            refused.unwrap_err(),
            EngineError::Continuation(ContinuationRefused::SnapshotChanged)
        ));
    }
}

#[test]
fn a_change_reaches_those_who_use_what_changed_in_other_repositories() {
    let state = |files: &[(&str, &str)]| {
        let graph = repository(files).package(far(Some("1.2.0"))).graph();
        of("library", graph)
    };
    let consumer = consumer(&["1.2.0"]);
    let reached = |before: &Graph, after: &Graph| {
        let delta = Delta::between(&before.reader, &after.reader).unwrap();
        let federation = across(after, &[&consumer]);
        let engine: Engine<'_, _> = before.engine();
        let answer = federation.impact(&engine, &delta, &wide(), None).unwrap();
        assert_eq!(answer.also, [consumer.reader.version().clone()]);
        consumers(&answer.result)
    };
    let further = [
        "before 2 app#top calls app#ask",
        "before 2 tests#asks calls app#ask",
    ];
    let one = state(&[("lib", "fn post { 1 }")]);
    let other = state(&[("lib", "fn post { 1 2 }")]);
    let gone = state(&[("lib", "fn own")]);
    let told = reached(&one, &other);
    assert_eq!(told[0], "before 1 app#ask calls lib#post");
    assert_eq!(told[1..], further);
    let told = reached(&one, &gone);
    assert_eq!(told[0], "broken before 1 app#ask calls lib#post");
    assert_eq!(told[1..], further);

    // What passed the name on is gone, and the definition is as it was.
    let inner = ("inner", "fn post");
    let passed = state(&[("lib", "pass post = inner::post\nfn own"), inner]);
    let closed = state(&[("lib", "fn own"), inner]);
    let told = reached(&passed, &closed);
    assert_eq!(told[0], "broken before 1 app#ask calls inner#post");
}
