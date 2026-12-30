//! The operations that the documents of checkouts describe, and the code that they lead to.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use yw_code_engine::{Engine, Federation, Likely, Limits, Question};
use yw_code_graph::{Graph, Limits as AskedLimits, View};
use yw_code_languages::{Described, InterfaceReader, InterfaceReport, Languages};
use yw_code_model::digest::Digest;
use yw_code_model::evidence::{Confidence, Evidence, InterfaceDocument};
use yw_code_model::gaps::{GapReason, StopReason};
use yw_code_model::interfaces::{InterfaceFact, Protocol, Side};
use yw_code_model::names::{RelativePath, RepositoryId};
use yw_code_model::place::{Place, Site, Span};
use yw_code_model::publication::Checked;
use yw_code_model::reader::{Budget, GraphReader};
use yw_code_model::snapshot::{Revision, Shelf};
use yw_code_store::{Purpose, Reader, Store, ViewKey, ViewName};

use crate::support::{Checkout, gaps, path};

struct Unlimited;

impl Budget for Unlimited {
    fn stop(&self) -> Option<StopReason> {
        None
    }
}

fn id(name: &str) -> RepositoryId {
    RepositoryId::parse(name).unwrap()
}

fn key(repository: &str, name: ViewName) -> ViewKey {
    ViewKey {
        shelf: Shelf {
            project: "local".to_owned(),
            repository: id(repository),
        },
        name,
    }
}

/// What the cache of a checkout holds.
fn store(checkout: &Checkout) -> Store {
    let file = checkout.graph.status(&View::Working).unwrap().cache;
    Store::open(&file.unwrap(), Purpose::Machine).unwrap()
}

/// The code of a checkout as that of a repository of this name, the way a team would share it.
fn shared(checkout: &Checkout, name: &str) -> Reader {
    let commit = checkout.commit();
    checkout
        .graph
        .synchronise(&View::Revision(commit.clone()))
        .unwrap();
    let view = ViewName::Revision(Revision::parse(&commit).unwrap());
    let (from, own) = (store(checkout), key("local", view.clone()));
    let mut manifest = from.manifest(&own).unwrap();
    manifest.inputs.repository = id(name);
    let (into, own_name) = (Store::in_memory().unwrap(), key(name, view));
    let restored = into.restore(&own_name, &manifest, |kind, after| {
        from.packs_of(&own, kind, after)
    });
    assert_eq!(restored.unwrap(), Checked::Whole);
    into.reader(&own_name).unwrap()
}

#[test]
fn a_document_of_another_checkout_that_describes_the_operation_of_a_handler_may_use_it() {
    let served = Checkout::of(&[
        ("src/api.rs", "pub fn show_widget() {}\n"),
        (
            "openapi.yaml",
            "openapi: 3.0.0\ninfo: {title: Widgets, version: 3.1.0}\npaths:\n  \
             /widgets/{id}:\n    get: {operationId: show_widget}\n",
        ),
    ]);
    let using = Checkout::of(&[
        ("src/page.rs", "pub fn page() {}\n"),
        (
            "clients/widgets.openapi.json",
            r#"{
              "openapi": "3.0.0",
              "info": {"title": "Widgets", "version": "2.0.0"},
              "paths": {
                "/widgets/{widget}": {
                  "get": {"operationId": "fetchWidget"},
                  "post": {"operationId": "changeWidget"}
                },
                "/gadgets/{id}": {"get": {"operationId": "show_widget"}}
              }
            }"#,
        ),
    ]);
    let (served, using) = (shared(&served, "a"), shared(&using, "b"));
    let federation = Federation::new(Engine::new(&served, &Unlimited), vec![&using]).unwrap();
    let limits = Limits::new(2, 40, 1 << 20).unwrap();
    let question = Question::parse("show_widget()").unwrap();
    let answer = federation
        .explore(&question, Likely::Own, &limits, None)
        .unwrap();
    let [link] = answer.result.links.as_slice() else {
        panic!("one use: {:?}", answer.result.links);
    };
    assert_eq!(link.confidence(), Confidence::Possible);
    assert_eq!(*link.to(), answer.result.roots[0].address.key());
    assert_eq!(
        (link.path(), link.at().place.line),
        (&path("clients/widgets.openapi.json"), 6)
    );
    let document = |repository: &str, at: &str, version: &str| InterfaceDocument {
        repository: id(repository),
        document: path(at),
        version: Some(version.to_owned()),
    };
    assert_eq!(
        link.evidence(),
        [Evidence::Interface {
            provided: document("a", "openapi.yaml", "3.1.0"),
            used: document("b", "clients/widgets.openapi.json", "2.0.0"),
        }]
    );
}

/// `side operation handler` of everything that is kept of the working tree.
fn kept(checkout: &Checkout) -> Vec<String> {
    let reader = store(checkout).reader(&key("local", ViewName::Working));
    let interfaces = reader.unwrap().interfaces().unwrap();
    let told = interfaces.iter().map(|fact| {
        let handler = fact.handler.as_deref().unwrap_or("-");
        format!("{} {} {handler}", fact.side.words(), fact.operation)
    });
    told.collect()
}

#[test]
fn the_code_of_an_operation_is_the_only_definition_of_its_name_whatever_file_changes() {
    let checkout = Checkout::of(&[
        (
            "openapi.json",
            r#"{"openapi": "3.0.0", "info": {"version": "1"},
                "paths": {"/widgets": {"get": {"operationId": "listWidgets"}}}}"#,
        ),
        (
            "asyncapi.yaml",
            "asyncapi: 2.0.0\ninfo: {title: Orders, version: 1}\nchannels:\n  orders:\n    \
             publish: {operationId: onOrder, message: {name: OrderPlaced}}\n",
        ),
        (
            "web/own.ts",
            "function onOrder() {}\nfunction listWidgets() {}\n",
        ),
    ]);
    let synchronised = || {
        checkout.graph.synchronise(&View::Working).unwrap();
        assert!(checkout.graph.status(&View::Working).unwrap().current);
        kept(&checkout)
    };
    let served = "provides listWidgets listWidgets";
    let unserved = "describes listWidgets -";
    // What only its own file sees serves nobody, and may receive an event all the same.
    let received = "uses OrderPlaced onOrder";
    assert_eq!(synchronised(), [received, unserved]);

    checkout.write("web/list.ts", "export function listWidgets() {}\n");
    assert_eq!(synchronised(), [received, served]);
    checkout.write("web/other.ts", "export function listWidgets() {}\n");
    assert_eq!(synchronised(), [received, unserved]);
    let told = gaps(&checkout.explore("web/list.ts#listWidgets"));
    assert_eq!(told, ["UnresolvedName openapi.json:2"]);
    checkout.remove("web/other.ts");
    checkout.write(
        "Cargo.toml",
        "[package]\nname = \"shop\"\nversion = \"0.1.0\"\n",
    );
    checkout.write("tests/list.rs", "pub fn listWidgets() {}\n");
    assert_eq!(synchronised(), [received, served]);

    // Nothing but a document changed, which is no file with code.
    checkout.remove("openapi.json");
    assert!(!checkout.graph.status(&View::Working).unwrap().current);
    assert_eq!(synchronised(), [received]);
}

/// What changed of `openapi.yaml` since the last commit, and all that is not known.
fn told(checkout: &Checkout) -> (Vec<String>, Vec<String>) {
    let answer = checkout.impact("HEAD", &View::Working, AskedLimits::default());
    let changes = answer.result.changes.iter();
    let changes = changes.filter(|change| change.path == Some(path("openapi.yaml")));
    let changes = changes.map(|change| {
        let detail = change.detail.as_deref().unwrap_or_default();
        format!("{}: {detail}", change.kind.words())
    });
    (changes.collect(), gaps(&answer))
}

#[test]
fn a_changed_document_is_a_change_of_its_operations() {
    let document = |operations: &str| {
        format!("openapi: 3.0.0\ninfo: {{version: 1}}\npaths:\n  /widgets: {operations}\n")
    };
    let checkout = Checkout::of(&[(
        "openapi.yaml",
        &document("{get: {operationId: list}, delete: {operationId: clear}}"),
    )]);
    checkout.commit();
    checkout.write(
        "openapi.yaml",
        &document("{post: {operationId: add}, get: {operationId: list, deprecated: true}}"),
    );
    let (changes, open) = told(&checkout);
    assert_eq!(
        changes,
        [
            "configuration changed: DELETE /widgets removed, version 1",
            "configuration changed: GET /widgets changed, version 1",
            "configuration changed: POST /widgets added, version 1",
        ]
    );
    assert_eq!(open, ["UnknownLanguage openapi.yaml"]);

    checkout.write("openapi.yaml", &document("{get: {operationId: list}"));
    let (changes, open) = told(&checkout);
    let not_known = "it is not known whether the document still describes it";
    assert_eq!(
        changes,
        [
            format!("configuration changed: DELETE /widgets: {not_known}"),
            format!("configuration changed: GET /widgets: {not_known}"),
        ]
    );
    for expected in ["GrammarError openapi.yaml", "OperationsUnread openapi.yaml"] {
        assert!(open.iter().any(|gap| gap.starts_with(expected)), "{open:?}");
    }
}

#[cfg(unix)]
#[test]
fn a_document_that_a_link_took_the_place_of_is_not_told_as_gone() {
    let checkout = Checkout::of(&[(
        "openapi.yaml",
        "openapi: 3.0.0\ninfo: {version: 1}\npaths:\n  /widgets: {get: {operationId: list}}\n",
    )]);
    checkout.commit();
    checkout.remove("openapi.yaml");
    let link = checkout.root.join("openapi.yaml");
    std::os::unix::fs::symlink("shared/openapi.yaml", link).unwrap();
    let (changes, open) = told(&checkout);
    let not_known = "it is not known whether the document still describes it";
    assert_eq!(
        changes,
        [format!("configuration changed: GET /widgets: {not_known}")]
    );
    assert!(
        open.contains(&"OperationsUnread openapi.yaml".to_owned()),
        "{open:?}"
    );
    let census = checkout.graph.census(&View::Working).unwrap();
    let [gap] = census.gaps.as_slice() else {
        panic!("one gap: {:?}", census.gaps);
    };
    let detail = gap.detail.as_deref().unwrap_or_default();
    assert!(detail.contains("a link"), "{gap:?}");
}

#[test]
fn how_a_changed_document_is_read_is_told_in_one_way_however_little_of_it_is_known() {
    let document = |paths: &str| format!("openapi: 3.0.0\ninfo: {{version: 1}}\npaths: {paths}\n");
    let checkout = Checkout::of(&[(
        "openapi.yaml",
        &document("{/widgets: {get: {operationId: list}}}"),
    )]);
    checkout.commit();
    for (what, paths) in [
        ("broken", "{/widgets: {get: {operationId: list}"),
        ("elsewhere", "{/widgets: {$ref: 'other.yaml#/widgets'}}"),
        ("without an operation", "{}"),
    ] {
        checkout.write("openapi.yaml", &document(paths));
        let answer = checkout.impact("HEAD", &View::Working, AskedLimits::default());
        let gaps = answer.gaps().iter();
        let told = gaps.filter(|gap| gap.reason == GapReason::UnknownLanguage);
        let told: Vec<_> = told.filter_map(|gap| gap.detail.as_deref()).collect();
        assert_eq!(
            told,
            ["of this document only the operations are read"],
            "{what}"
        );
    }
}

/// Reads each document as one operation that is called by its text, and counts how often it reads.
struct Counting {
    version: &'static str,
    read: Arc<AtomicUsize>,
}

impl InterfaceReader for Counting {
    fn reads(&self, file_name: &str) -> bool {
        file_name == "widgets.api"
    }

    fn version(&self) -> &'static str {
        self.version
    }

    fn operations(&self, document: &RelativePath, text: &[u8]) -> InterfaceReport {
        self.read.fetch_add(1, Ordering::Relaxed);
        let name = String::from_utf8(text.to_vec()).unwrap();
        let fact = InterfaceFact {
            side: Side::Unstated,
            protocol: Protocol::Http,
            document: document.clone(),
            title: "Widgets".to_owned(),
            version: None,
            operation: name.clone(),
            method: Some("GET".to_owned()),
            route: Some("/widgets".to_owned()),
            handler: None,
            content: Digest::of(text),
            site: Site {
                span: Span::default(),
                place: Place { line: 1, column: 1 },
            },
        };
        InterfaceReport {
            operations: vec![Described {
                name: Some(name),
                fact,
            }],
            gaps: Vec::new(),
            has_more: false,
        }
    }
}

#[test]
fn a_document_is_read_again_only_when_its_text_or_its_reader_is_another_one() {
    let checkout = Checkout::of(&[
        ("src/api.rs", "pub fn show() {}\n"),
        ("widgets.api", "show"),
    ]);
    let read = Arc::new(AtomicUsize::new(0));
    // Each question is one of a program that was just started.
    let asked = |version: &'static str| {
        let before = read.load(Ordering::Relaxed);
        let reader = Counting {
            version,
            read: Arc::clone(&read),
        };
        let languages = Languages::standard().with_interfaces(Box::new(reader));
        let cache = checkout.cache();
        let graph = Graph::open(&checkout.root, Some(&cache), languages).unwrap();
        graph.synchronise(&View::Working).unwrap();
        let kept = store(&checkout);
        let kept = kept.reader(&key("local", ViewName::Working)).unwrap();
        let told = kept.interfaces().unwrap();
        let told = told.iter().map(|one| {
            let handler = one.handler.as_deref().unwrap_or("-");
            format!("{} {handler}", one.operation)
        });
        let told: Vec<String> = told.collect();
        (read.load(Ordering::Relaxed) - before, told.join(", "))
    };
    let told = |count: usize, words: &str| (count, words.to_owned());
    assert_eq!(asked("1"), told(1, "show show"));
    assert_eq!(asked("1"), told(0, "show show"));
    // The code that serves it is looked for all the same.
    checkout.write("src/api.rs", "pub fn list() {}\n");
    assert_eq!(asked("1"), told(0, "show -"));
    checkout.write("widgets.api", "list");
    assert_eq!(asked("1"), told(1, "list list"));
    assert_eq!(asked("2"), told(1, "list list"));
}
