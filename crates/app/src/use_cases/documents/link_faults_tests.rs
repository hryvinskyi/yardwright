use time::OffsetDateTime;

use yw_domain::document::Document;
use yw_domain::ids::VersionId;

use super::*;

/// What lies around the note `Guide/Here.md`, whose links are looked at; `-` stands before what is removed.
const AROUND: [&str; 8] = [
    "Guide/Here.md",
    "Guide/Plan.md",
    "New/Fees.md",
    "Old/Fees.md",
    "-Gone.md",
    "image.png",
    "-New/Plan.md",
    "New.md",
];

fn path(text: &str) -> DocumentPath {
    DocumentPath::parse(text).unwrap()
}

fn looked_at(text: &str) -> LinksLookedAt {
    let documents = (1..).zip(AROUND).map(|(id, place)| Document {
        id: DocumentId(id),
        path: path(place.trim_start_matches('-')),
        head: VersionId(1),
        removed_at: place.starts_with('-').then_some(OffsetDateTime::UNIX_EPOCH),
    });
    let documents: Vec<Document> = documents.collect();
    let around = Surroundings {
        there: Directory::of(&documents, &[]),
        removed: Directory::of_removed(&documents),
    };
    let here = path("Guide/Here.md");
    let settings = KnowledgeSettings::default();
    NoteAt::read(text, &here).looked_at_links(text, &settings, &around)
}

#[test]
fn a_link_is_wrong_when_it_leads_to_no_document_alone() {
    let gone = || LinkFault::Removed {
        path: path("Gone.md"),
    };
    let both = LinkFault::Ambiguous {
        paths: vec![path("New/Fees.md"), path("Old/Fees.md")],
        more: 0,
    };
    for (text, fault) in [
        ("[[Plan]]", None),
        ("[[Nobody]]", Some(LinkFault::NoDocument)),
        ("~~[[Nobody]]~~", None),
        (
            "<!-- yw:generated x -->\n\n[[Nobody]]\n\n<!-- /yw:generated -->",
            None,
        ),
        ("[[Gone]]", Some(gone())),
        ("[[Fees]]", Some(both)),
        ("[[New/Fees]]", None),
        ("![[image.png]]", None),
        ("[a](Plan.md)", None),
        ("[a](Nobody.md)", Some(LinkFault::NoDocument)),
        ("[a](../Gone.md)", Some(gone())),
        ("![a](other.png)", Some(LinkFault::NoDocument)),
        // It names code, or what lies above the documents.
        ("[a](src/fees.rs)", None),
        ("[a](../../README.md)", None),
    ] {
        let faults = looked_at(text).faults.into_iter();
        let faults: Vec<LinkFault> = faults.map(|one| one.fault).collect();
        assert_eq!(faults, Vec::from_iter(fault), "{text}");
    }
}

#[test]
fn a_wrong_link_is_told_with_its_paragraph() {
    let text = "---\na: \"[[Gone]]\"\n---\n# [[Nobody]]\n\nFirst.\n\nBy [[x|this]].\n";
    let fingerprint = Note::read(text, &super::super::content::MARKS).paragraphs[1].fingerprint;
    let faults = looked_at(text).faults.into_iter();
    let told: Vec<_> = faults
        .map(|one| (one.at.written, one.at.paragraph))
        .collect();
    let expected = [
        ("[[Gone]]", None),
        ("[[Nobody]]", None),
        ("[[x|this]]", digest_of(fingerprint)),
    ];
    assert_eq!(
        told,
        expected.map(|(link, digest)| (link.to_owned(), digest))
    );
}

#[test]
fn only_the_text_of_a_note_tells_whether_it_has_a_place() {
    for (text, document) in [
        ("[[Plan#Steps]]", Some(2)),
        ("[[Plan#^first]]", Some(2)),
        ("[[#Steps]]", Some(1)),
        ("[[Plan]]", None),
        ("[[image.png#Steps]]", None),
    ] {
        let places = looked_at(text).places.into_iter();
        let places: Vec<DocumentId> = places.map(|one| one.document).collect();
        assert_eq!(places, Vec::from_iter(document.map(DocumentId)), "{text}");
    }
}

#[test]
fn a_note_that_was_replaced_names_what_took_its_place() {
    for (said, successors, faults) in [
        ("superseded by [[New]]", vec![8], vec![]),
        ("superseded", vec![], vec![LinkFault::NoSuccessor]),
        (
            "superseded by [[Nobody]]",
            vec![],
            vec![LinkFault::NoDocument],
        ),
        ("accepted", vec![], vec![]),
    ] {
        let looked = looked_at(&format!(
            "---\nstatus: {said}\nother: \"[[Plan]]\"\n---\n[[Plan]]\n"
        ));
        let named = looked.successors.into_iter().map(|(_, document)| document);
        let successors: Vec<DocumentId> = successors.into_iter().map(DocumentId).collect();
        assert_eq!(named.collect::<Vec<_>>(), successors, "{said}");
        let found: Vec<LinkFault> = looked.faults.into_iter().map(|one| one.fault).collect();
        assert_eq!(found, faults, "{said}");
    }
}
