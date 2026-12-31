use super::{Address, Link, LinkParts};
use crate::digest::Digest;
use crate::evidence::{Confidence, Evidence, Relation};
use crate::facts::FileModule;
use crate::names::{RelativePath, RepositoryId};
use crate::place::{Place, Site, Span};

fn parts(relation: Relation, confidence: Confidence) -> LinkParts {
    let site = Site {
        span: Span { start: 3, end: 7 },
        place: Place { line: 1, column: 4 },
    };
    let path = RelativePath::parse("src/lib.rs").unwrap();
    let address = Address {
        repository: RepositoryId::parse("widgets").unwrap(),
        path: path.clone(),
        module: FileModule::Tree(Vec::new()),
        qualified: "send".into(),
        site,
        extent: Span { start: 0, end: 12 },
        digest: Digest::of(b"fn send() {}"),
    };
    LinkParts {
        from: address.key(),
        to: address.key(),
        relation,
        confidence,
        at: site,
        path,
        evidence: vec![Evidence::Name],
        distance: 1,
    }
}

#[test]
fn a_call_is_told_as_one_only_when_it_is_proven() {
    use Confidence::{Observed, Possible, Proven};
    use Relation::{Calls, MayCall, References};
    for (relation, confidence, told) in [
        (Calls, Proven, (Calls, Proven)),
        (Calls, Possible, (MayCall, Possible)),
        (Calls, Observed, (MayCall, Observed)),
        (MayCall, Proven, (MayCall, Possible)),
        (References, Possible, (References, Possible)),
        (References, Proven, (References, Proven)),
    ] {
        let link = Link::new(parts(relation, confidence));
        assert_eq!((link.relation(), link.confidence()), told);
    }
}

#[test]
fn a_received_call_without_proof_is_no_call() {
    let sent = serde_json::to_string(&Link::new(parts(Relation::Calls, Confidence::Proven)))
        .unwrap()
        .replace("proven", "guessed");
    let link: Link = serde_json::from_str(&sent).unwrap();
    assert_eq!(link.relation(), Relation::MayCall);
    assert_eq!(link.confidence(), Confidence::Possible);
}

#[test]
fn a_definition_keeps_its_key_until_its_file_changes() {
    let of = |text: &[u8]| Address {
        repository: RepositoryId::parse("widgets").unwrap(),
        path: RelativePath::parse("src/lib.rs").unwrap(),
        module: FileModule::Tree(Vec::new()),
        qualified: "Shop::open".into(),
        site: Site {
            span: Span { start: 20, end: 24 },
            place: Place { line: 2, column: 4 },
        },
        extent: Span { start: 17, end: 30 },
        digest: Digest::of(text),
    };
    assert_eq!(
        of(b"abc").key().as_str(),
        "widgets:src/lib.rs#Shop::open@20~ba7816bf8f01"
    );
    assert_ne!(of(b"abc").key(), of(b"abd").key());
}
