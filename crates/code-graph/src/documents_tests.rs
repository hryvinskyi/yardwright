use yw_code_model::digest::Digest;
use yw_code_model::gaps::GapReason;
use yw_code_model::interfaces::{InterfaceFact, Protocol, Side};
use yw_code_model::names::RelativePath;
use yw_code_model::place::{Place, Site, Span};

use yw_code_languages::{Described, InterfaceReport};

use super::Documents;

fn operation(document: &str) -> Described {
    Described {
        name: None,
        fact: InterfaceFact {
            side: Side::Unstated,
            protocol: Protocol::Http,
            document: RelativePath::parse(document).unwrap(),
            title: "Shop".to_owned(),
            version: None,
            operation: "GET /widgets".to_owned(),
            method: Some("GET".to_owned()),
            route: Some("/widgets".to_owned()),
            handler: None,
            content: Digest::of(b"as it is"),
            site: Site {
                span: Span::default(),
                place: Place { line: 1, column: 1 },
            },
        },
    }
}

#[test]
fn a_document_behind_the_limit_of_all_is_left_out_whole_and_told() {
    let length = |one: &Described| serde_json::to_vec(&one.fact).unwrap().len();
    let own = length(&operation("a.json"));
    let mut documents = Documents::default();
    for (document, count, has_more) in [
        ("a.json", 1, false),
        ("b.json", 2, false),
        ("c.json", 1, true),
    ] {
        let report = InterfaceReport {
            operations: vec![operation(document); count],
            gaps: Vec::new(),
            has_more,
        };
        documents.take(&RelativePath::parse(document).unwrap(), report, 2 * own);
    }
    let kept: Vec<_> = documents
        .operations
        .iter()
        .map(|one| one.fact.document.as_str())
        .collect();
    assert_eq!(kept, ["a.json", "c.json"]);
    let told: Vec<_> = documents
        .gaps
        .iter()
        .map(|gap| (gap.reason, gap.path.as_ref().map(RelativePath::as_str)))
        .collect();
    assert_eq!(
        told,
        [
            (GapReason::TooManyFacts, Some("b.json")),
            (GapReason::OperationsUnread, Some("b.json")),
            (GapReason::OperationsUnread, Some("c.json")),
        ]
    );
}
