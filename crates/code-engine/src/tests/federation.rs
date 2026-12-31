//! A question over several repositories: how a name leads from one into another.

use std::collections::BTreeSet;

use yw_code_model::answer::{Answer, Continuation, ContinuationRefused, Exploration, Found, Link};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::{Confidence, Evidence, InterfaceDocument};
use yw_code_model::facts::{
    DeclarationKind, ModuleRef, NameGround, NamePath, ReferenceRole, SupertypeRole, Target,
    Visibility,
};
use yw_code_model::fakes::{FactsBuilder, MemoryGraph, leads_to};
use yw_code_model::gaps::{Gap, GapReason};
use yw_code_model::interfaces::{InterfaceFact, Protocol, Side};
use yw_code_model::names::{Ecosystem, RepositoryId};
use yw_code_model::packages::{Dependency, Package};
use yw_code_model::reader::GraphReader;
use yw_code_model::snapshot::Version;
use yw_code_model::terms::{Origin, Term, TermKind};

use super::programs::{
    an_operation, changes, consumers, describing, limits, link, links, names, repository, tests,
    wide, with_reader,
};
use super::support::{
    Graph, Repository, a_dependency, a_package, a_root, absolute, build_outside, caller, candidate,
    declared, far_send, imported, member, named, one_of, path, result_of, stands_under, tree,
    under, with_origin,
};
use crate::{Delta, Engine, EngineError, Federation, Likely, Limits, Question};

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
        .explore(&question, Likely::Own, &wide(), None)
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
    // Its documents say of both that they send it, and neither receives it.
    let sent = event(Side::Provides, "orders", "OrderPlaced", Some("top"));
    let shop = of("shop", repository(&[("app", "fn top")]).graph());
    let answer = ask(&library, &[&describing(shop, vec![sent])], "`own`");
    assert_eq!(links(&answer.result), ["1 lib#post calls lib#own"]);
}

#[test]
fn of_two_repositories_with_code_of_an_operation_each_may_use_the_other() {
    let library = describing(
        library("library", None),
        vec![an_operation(Side::Provides, "api/served.json", Some("own"))],
    );
    let shop = of(
        "shop",
        repository(&[("app", "fn fetch\nfn top { fetch }")]).graph(),
    );
    let shop = describing(
        shop,
        vec![an_operation(Side::Provides, "api/used.json", Some("fetch"))],
    );
    let answer = ask(&library, &[&shop], "`own`");
    assert_eq!(
        links(&answer.result),
        [
            "1 lib#post calls lib#own",
            "1 lib#own perhaps references app#fetch",
            "1 app#fetch perhaps references lib#own",
            "2 app#top calls app#fetch",
        ]
    );
    let open = |repository: &str| {
        let detail = "GET /widgets/{id}: the documents do not say which of the two serves it";
        let told = (
            GapReason::NotStated,
            repository.to_owned(),
            detail.to_owned(),
        );
        doubts(&answer).contains(&told)
    };
    assert!(open("library") && open("shop"), "{:?}", doubts(&answer));
}

#[test]
fn of_two_repositories_that_serve_an_operation_either_may_be_meant() {
    let serving = |name: &str| {
        let served = an_operation(Side::Provides, "api/served.json", Some("own"));
        describing(library(name, None), vec![served])
    };
    let (one, other) = (serving("library"), serving("copy"));
    let shop = of("shop", repository(&[("app", "fn fetch")]).graph());
    let mut used = an_operation(Side::Uses, "api/used.json", Some("fetch"));
    used.operation = "fetch".to_owned();
    let shop = describing(shop, vec![used]);
    let answer = ask(&shop, &[&one, &other], "`fetch`");
    let meant = answer.result.links.iter().filter(|link| {
        let from = link.from().to_string();
        from.starts_with("shop:")
    });
    let mut meant: Vec<_> = meant
        .map(|link| {
            let to = link.to().to_string();
            let repository = to.split(':').next().unwrap_or_default();
            (repository.to_owned(), link.confidence())
        })
        .collect();
    meant.sort();
    let possible = |name: &str| (name.to_owned(), Confidence::Possible);
    assert_eq!(meant, [possible("copy"), possible("library")]);
    let open = (
        GapReason::SeveralTargets,
        "shop".to_owned(),
        "GET /widgets/{id}".to_owned(),
    );
    assert!(doubts(&answer).contains(&open), "{:?}", doubts(&answer));
}

#[test]
fn an_operation_that_leads_to_no_code_is_told() {
    let unsettled = |side, handler| {
        let library = library("library", None);
        describing(
            library,
            vec![an_operation(side, "api/served.json", handler)],
        )
    };
    let shop = |handler| {
        let shop = of("shop", repository(&[("app", "fn fetch")]).graph());
        describing(
            shop,
            vec![an_operation(Side::Uses, "api/used.json", handler)],
        )
    };
    let told = |library: &Graph, shop: &Graph| {
        let doubts = doubts(&ask(library, &[shop], "`own`"));
        doubts
            .into_iter()
            .map(|(_, repository, detail)| format!("{repository} {detail}"))
            .collect::<Vec<_>>()
    };
    let served = unsettled(Side::Provides, Some("own"));
    assert_eq!(
        told(&served, &shop(None)),
        ["shop GET /widgets/{id}: which code uses it is not known"]
    );
    assert_eq!(told(&served, &shop(Some("fetch"))), [""; 0]);
    // The operation has the name of the definition that is asked for.
    assert_eq!(
        told(&unsettled(Side::Unstated, None), &shop(None)),
        ["library GET /widgets/{id}: which code serves it is not known"]
    );
}

#[test]
fn a_changed_operation_reaches_the_documents_that_use_it() {
    // What is described, and what is not known of the document.
    type State<'g> = (Vec<InterfaceFact>, &'g [GapReason]);
    let state = |(facts, reasons): State<'_>| {
        let gaps = reasons.iter().map(|reason| Gap {
            path: Some(path("api/served.json")),
            ..Gap::new(*reason)
        });
        with_reader(library("library", None), |reader| {
            reader.with_interfaces(facts).with_gaps(gaps.collect())
        })
    };
    let one = |version: &str, content: &str| InterfaceFact {
        version: Some(version.to_owned()),
        content: Digest::of(content.as_bytes()),
        ..an_operation(Side::Provides, "api/served.json", Some("own"))
    };
    let other = |route: &str| InterfaceFact {
        route: Some(route.to_owned()),
        operation: "others".to_owned(),
        ..an_operation(Side::Unstated, "api/used.json", None)
    };
    let mut posted = other("/widgets/{id}");
    posted.method = Some("POST".to_owned());
    let shop = of("shop", repository(&[("app", "fn fetch")]).graph());
    let shop = describing(
        shop,
        vec![other("/widgets/{one}"), other("/gadgets"), posted],
    );
    let told = |before: &Graph, after: &Graph| {
        let delta = Delta::between(&before.reader, &after.reader).unwrap();
        let federation = across(after, &[&shop]);
        let answer = federation.impact(&before.engine(), &delta, &wide(), None);
        let answer = answer.unwrap();
        assert!(
            answer
                .result
                .consumers
                .iter()
                .all(|one| one.link.confidence() == Confidence::Possible)
        );
        let own = answer.gaps().iter();
        let own = own.filter(|gap| gap.path == Some(path("api/served.json")));
        let reasons: Vec<_> = own.map(|gap| gap.reason).collect();
        (changes(&answer.result), consumers(&answer.result), reasons)
    };
    let unread = &[GapReason::GrammarError, GapReason::OperationsUnread];
    let used = "api/used.json#GET /widgets/{one} perhaps references \
                api/served.json#GET /widgets/{id}";
    let cases: [(State<'_>, State<'_>, _, _, &[GapReason]); 6] = [
        (
            (vec![one("2", "a")], &[]),
            (vec![one("3", "b")], &[]),
            " changed, version 2 -> 3",
            format!("before 1 {used}"),
            &[],
        ),
        (
            (vec![one("2", "a")], &[]),
            (vec![], &[]),
            " removed, version 2",
            format!("broken before 1 {used}"),
            &[],
        ),
        // This hides no operation.
        (
            (vec![one("2", "a")], &[]),
            (vec![], &[GapReason::VersionUnknown]),
            " removed, version 2",
            format!("broken before 1 {used}"),
            &[],
        ),
        (
            (vec![one("2", "a")], &[]),
            (vec![], unread),
            ": it is not known whether the document still describes it",
            format!("before 1 {used}"),
            unread,
        ),
        (
            (vec![], &[]),
            (vec![one("3", "b")], &[]),
            " added, version 3",
            format!("after 1 {used}"),
            &[],
        ),
        (
            (vec![], unread),
            (vec![one("3", "b")], &[]),
            ": it is not known whether the document described it before",
            format!("after 1 {used}"),
            unread,
        ),
    ];
    for (before, after, change, consumer, open) in cases {
        assert_eq!(
            told(&state(before), &state(after)),
            (
                vec![format!(
                    "configuration changed api/served.json; GET /widgets/{{id}}{change}"
                )],
                vec![consumer],
                open.to_vec()
            )
        );
    }
}

#[test]
fn a_change_of_an_operation_tells_which_documents_elsewhere_were_not_read_whole() {
    let served = |content: &[u8]| {
        let fact = InterfaceFact {
            content: Digest::of(content),
            ..an_operation(Side::Provides, "api/served.json", Some("own"))
        };
        describing(library("library", None), vec![fact])
    };
    let of_document = |document: &str, reason| Gap {
        path: Some(path(document)),
        ..Gap::new(reason)
    };
    let gaps = vec![
        of_document("api/broken.json", GapReason::GrammarError),
        of_document("api/broken.json", GapReason::OperationsUnread),
        of_document("api/whole.json", GapReason::VersionUnknown),
    ];
    let shop = of("shop", repository(&[("app", "fn fetch")]).graph());
    let shop = with_reader(shop, |reader| reader.with_gaps(gaps));
    let told = |before: &Graph, after: &Graph| {
        let delta = Delta::between(&before.reader, &after.reader).unwrap();
        let federation = across(after, &[&shop]);
        let answer = federation.impact(&before.engine(), &delta, &wide(), None);
        let answer = answer.unwrap();
        let gaps = answer.gaps().iter();
        let elsewhere = gaps.filter(|gap| gap.repository == Some(id("shop")));
        let told = elsewhere.map(|gap| (gap.reason, gap.path.clone()));
        told.collect::<Vec<_>>()
    };
    let broken = Some(path("api/broken.json"));
    assert_eq!(
        told(&served(b"one"), &served(b"two")),
        [
            (GapReason::GrammarError, broken.clone()),
            (GapReason::OperationsUnread, broken)
        ]
    );
    assert_eq!(told(&served(b"one"), &served(b"one")), []);
}

#[test]
fn a_changed_operation_reaches_only_a_side_that_may_use_it() {
    let event = |side, document: &str| InterfaceFact {
        protocol: Protocol::Events,
        method: None,
        route: Some("orders".to_owned()),
        operation: "OrderPlaced".to_owned(),
        ..an_operation(side, document, None)
    };
    let request = |side, document: &str| an_operation(side, document, None);
    let removed = |fact: InterfaceFact, others: Vec<InterfaceFact>| {
        let before = describing(library("library", None), vec![fact]);
        let after = library("library", None);
        let shop = of("shop", repository(&[("app", "fn fetch")]).graph());
        let shop = describing(shop, others);
        let delta = Delta::between(&before.reader, &after.reader).unwrap();
        let federation = across(&after, &[&shop]);
        let answer = federation.impact(&before.engine(), &delta, &wide(), None);
        let answer = answer.unwrap();
        let used = answer.result.consumers.iter();
        let used: Vec<_> = used.map(|one| one.link.path().to_string()).collect();
        let is_open = answer.gaps().iter().any(|gap| {
            let detail = gap.detail.as_deref().unwrap_or_default();
            detail.ends_with("the documents do not say which of the two serves it")
        });
        (used, is_open)
    };
    let (sends, receives) = (Side::Provides, Side::Uses);
    let both = vec![
        event(sends, "api/sent.json"),
        event(receives, "api/got.json"),
    ];
    let got = vec!["api/got.json".to_owned()];
    assert_eq!(
        removed(event(sends, "api/own.json"), both.clone()),
        (got, false)
    );
    assert_eq!(
        removed(event(receives, "api/own.json"), both),
        (vec![], false)
    );

    let own = || request(Side::Unstated, "api/own.json");
    let others = vec![
        request(Side::Provides, "api/served.json"),
        request(Side::Unstated, "api/open.json"),
    ];
    let open = vec!["api/open.json".to_owned()];
    assert_eq!(removed(own(), others), (open, true));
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
    let answer = federation
        .explore(&question, Likely::Own, &wide(), None)
        .unwrap();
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
    let alone = library
        .engine()
        .explore(&question, Likely::Own, &small, None);
    let answer = across(&library, &[]).explore(&question, Likely::Own, &small, None);
    assert_eq!(answer.unwrap(), alone.unwrap());
}

/// Everything that an answer in parts of this size tells of links.
fn in_parts(federation: &Federation<'_, MemoryGraph>, limits: &Limits) -> (usize, Vec<String>) {
    let question = Question::parse("`post`").unwrap();
    let mut more: Option<Continuation> = None;
    let mut told = Vec::new();
    for number in 1..100 {
        let part = federation.explore(&question, Likely::Own, limits, more.as_ref());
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
    let first = federation.explore(&question, Likely::Own, &limits(8, 1), None);
    let more = first.unwrap().more;
    let newer = self::consumer(&["1.2.1"]);
    for other in [across(&library, &[]), across(&library, &[&newer])] {
        let refused = other.explore(&question, Likely::Own, &limits(8, 1), more.as_ref());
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

#[test]
fn a_use_elsewhere_is_not_broken_when_what_changed_was_not_read_whole() {
    let library = |text: &str, gaps: Vec<Gap>| {
        let graph = repository(&[("lib", text)]).package(far(Some("1.2.0")));
        of(
            "library",
            with_reader(graph.graph(), |reader| reader.with_gaps(gaps)),
        )
    };
    let unread = Gap {
        path: Some(path("src/lib.rs")),
        ..Gap::new(GapReason::GrammarError)
    };
    let consumer = consumer(&["1.2.0"]);
    let before = library("fn post { 1 }\nfn own", Vec::new());
    let told = |after: Graph, reason: GapReason| {
        let delta = Delta::between(&before.reader, &after.reader).unwrap();
        let answer = across(&after, &[&consumer]).impact(&before.engine(), &delta, &wide(), None);
        let answer = answer.unwrap();
        let is_said = answer.gaps().iter().any(|gap| gap.reason == reason);
        (consumers(&answer.result)[0].clone(), is_said)
    };
    let grammar = GapReason::GrammarError;
    let (broken, open) = (
        "broken before 1 app#ask calls lib#post".to_owned(),
        "before 1 app#ask calls lib#post".to_owned(),
    );
    assert_eq!(
        told(library("fn own", Vec::new()), grammar),
        (broken, false)
    );
    let after = library("fn own", vec![unread]);
    assert_eq!(told(after, grammar), (open.clone(), true));

    // A manifest that cannot be read names no package, and the definition is still there.
    let unread = Gap {
        path: Some(far(None).manifest),
        ..Gap::new(GapReason::GrammarError)
    };
    let after = repository(&[("lib", "fn post { 2 }\nfn own")]).graph();
    let after = of(
        "library",
        with_reader(after, |reader| reader.with_gaps(vec![unread])),
    );
    assert_eq!(told(after, grammar), (open.clone(), true));

    // A new file that was not read may hold the name, wherever it stands.
    let unread = Gap {
        path: Some(path("src/other.rs")),
        ..Gap::new(GapReason::FileTooLarge)
    };
    let after = library("fn own", vec![unread]);
    assert_eq!(told(after, GapReason::FileTooLarge), (open.clone(), true));

    // Another file of the module calls a macro, which may declare the name.
    let after = repository(&[("lib", "fn own")])
        .file("src/lib/made.rs", "src::lib", "make!()", |file| {
            let make = Target::Path(imported(tree("src::macros"), "make"));
            file.refer(ReferenceRole::Macro, "make!()", "make", make);
        })
        .package(far(Some("1.2.0")));
    let after = of("library", after.graph());
    assert_eq!(told(after, GapReason::MacroCall), (open, true));
}

#[test]
fn a_member_elsewhere_is_not_broken_while_its_type_may_stand_in_a_file_that_was_not_read() {
    let library = |text: &str, unread: &str| {
        let gap = Gap {
            path: Some(path(unread)),
            ..Gap::new(GapReason::FileTooLarge)
        };
        let graph = repository(&[("lib", text)]).package(far(Some("1.2.0")));
        let graph = with_reader(graph.graph(), |reader| reader.with_gaps(vec![gap]));
        of("library", graph)
    };
    let user = |text: &str, state: fn(&mut FactsBuilder)| {
        let all = Repository::default().package(needing_far(&["1.2.0"]));
        of(
            "shop",
            all.file("src/app.rs", "src::app", text, state).graph(),
        )
    };
    // Neither of them writes the name of the package where it takes the member.
    let of_a_result = user("fn make() {} fn ask() { run() }", |file| {
        let make = file.declare(DeclarationKind::Function, "fn make() {}", "make");
        make.result = named(far_name("Base"));
        let made = result_of(leads_to(tree("src::app"), "make", NameGround::SameFile));
        let ask = "fn ask() { run() }";
        caller(file, ask, "ask", "run", member(made, "run"));
    });
    let of_itself = user("type Sub { fn ask() { run() } }", |file| {
        let sub = file.declare(
            DeclarationKind::Type,
            "type Sub { fn ask() { run() } }",
            "Sub",
        );
        stands_under(sub, SupertypeRole::Extends, far_name("Base"));
        let ask = "fn ask() { run() }";
        file.declare(DeclarationKind::Method, ask, "ask");
        let own = member(declared(TermKind::This), "run");
        file.refer(ReferenceRole::Call, ask, "run", own);
    });
    // The file has the text that it had, so that only the way of the name leads to it.
    let told = [
        (&of_a_result, "src/root.rs"),
        (&of_itself, "src/root.rs"),
        // Nothing passes on what stands in this one.
        (&of_a_result, "src/other.rs"),
    ]
    .map(|(user, unread)| {
        let before = library("type Base\n  fn run\nend", unread);
        let after = library("pass * = root", unread);
        let mut delta = Delta::between(&before.reader, &after.reader).unwrap();
        delta.unread.clear();
        let answer = across(&after, &[user]).impact(&before.engine(), &delta, &wide(), None);
        let answer = answer.unwrap();
        let mut used = consumers(&answer.result);
        used.retain(|one| one.ends_with("Base::run"));
        let mut gaps = answer.gaps().iter();
        (used, gaps.any(|gap| gap.path == Some(path(unread))))
    });
    let by_a_result = "before 1 app#ask may call lib#Base::run";
    assert_eq!(
        told,
        [
            (vec![by_a_result.to_owned()], true),
            (
                vec!["before 1 app#Sub::ask may call lib#Base::run".to_owned()],
                true
            ),
            (vec![format!("broken {by_a_result}")], false),
        ]
    );
}

/// A repository with types that fulfil the contract `Transport` of the package `far`, and with one
/// that fulfils another contract of that name.
fn fulfilling(locked: &[&str]) -> Graph {
    let text = "\
trait Transport { fn send; }
type Near; impl Transport for Near { fn send { 1 } }
type Client; impl far::Transport for Client { fn send { 2 } }
type Fax : far::Transport { fn send { 3 } }
type Late : Fax { fn send { 4 } }
";
    let graph = Repository::default()
        .package(needing_far(locked))
        .file("src/app.rs", "src::app", text, |file| {
            use DeclarationKind::{Implementation, Method, Trait, Type};
            let own = |name: &str| leads_to(tree("src::app"), name, NameGround::SameFile);
            let contract = || far_name("Transport");
            file.declare(Trait, "trait Transport { fn send; }", "Transport");
            file.declare(Method, "fn send;", "send");
            for (of, block, body, above) in [
                (
                    "Near",
                    "impl Transport for Near { fn send { 1 } }",
                    "fn send { 1 }",
                    own("Transport"),
                ),
                (
                    "Client",
                    "impl far::Transport for Client { fn send { 2 } }",
                    "fn send { 2 }",
                    contract(),
                ),
            ] {
                file.declare(Type, &format!("type {of};"), of);
                let declared = file.declare(Implementation, block, of);
                declared.target = Some(own(of));
                declared.contract = Some(above.clone());
                file.refer(ReferenceRole::Type, block, "Transport", Target::Path(above));
                file.declare(Method, body, "send");
            }
            let fax = "type Fax : far::Transport { fn send { 3 } }";
            let declared = file.declare(Type, fax, "Fax");
            stands_under(declared, SupertypeRole::Implements, contract());
            let role = ReferenceRole::Supertype;
            file.refer(role, fax, "Transport", Target::Path(contract()));
            file.declare(Method, "fn send { 3 }", "send");
            let late = "type Late : Fax { fn send { 4 } }";
            let declared = file.declare(Type, late, "Late");
            stands_under(declared, SupertypeRole::Extends, own("Fax"));
            file.refer(role, late, "Fax", Target::Path(own("Fax")));
            file.declare(Method, "fn send { 4 }", "send");
        })
        .graph();
    of("shop", graph)
}

#[test]
fn what_fulfils_a_contract_of_another_repository_may_run_in_its_place() {
    let lines = "trait Transport\n  fn send\nend\nfn run { Transport.send }";
    let library = repository(&[("lib", lines)]).package(far(Some("1.2.0")));
    let library = of("library", library.graph());
    let told = |locked: &str| {
        let answer = ask(&library, &[&fulfilling(&[locked])], "Transport::send");
        let names = names(&answer.result.nodes);
        let implementations = answer.result.implementations.iter();
        let mut told: Vec<String> = implementations
            .map(|one| {
                let (own, contract) = (&names[&one.implementation], &names[&one.contract]);
                format!("{own} for {contract} {}", one.confidence.words())
            })
            .collect();
        told.sort();
        let is_open = doubts(&answer)
            .iter()
            .any(|(reason, place, _)| *reason == GapReason::VersionUnknown && place == "shop");
        (told, is_open)
    };
    let all = |confidence: &str| {
        let own = ["<Client as Transport>", "Fax", "Late"];
        own.map(|one| format!("app#{one}::send for lib#Transport::send {confidence}"))
            .to_vec()
    };
    assert_eq!(told("1.2.0"), (all("proven"), false));
    assert_eq!(told("1.1.0"), (all("possible"), true));

    // From the other end, who calls the contract is who may come to run it.
    let answer = ask(&fulfilling(&["1.2.0"]), &[&library], "Fax::send");
    assert_eq!(
        links(&answer.result),
        [
            "1 app#Fax::send implements lib#Transport::send",
            "2 lib#run calls lib#Transport::send",
        ]
    );
}
