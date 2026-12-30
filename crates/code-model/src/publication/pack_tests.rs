use super::{
    BindingRow, CoveredEntry, FactsEnd, FactsPart, FileEntry, Fill, MOST_PACK_BYTES,
    MOST_PART_BYTES, MOST_PARTS, Pack, PackError, PackRows, PackSummary, PartText, TextPart,
    USUAL_PACK_BYTES, WitnessRow,
};
use crate::adapter::AdapterProgram;
use crate::digest::Digest;
use crate::facts::LocalId;
use crate::gaps::{Gap, GapReason};
use crate::names::{AdapterId, Ecosystem, Language, RelativePath, RepositoryId};
use crate::reader::{BindingSource, BindingTarget, OutsideTarget};
use crate::snapshot::Revision;

fn entry(path: &str) -> FileEntry {
    FileEntry {
        path: RelativePath::parse(path).unwrap(),
        content: Digest::of(b"content"),
        facts: Digest::of(b"facts"),
        language: Language::rust(),
        size: 7,
    }
}

fn two_files() -> Pack {
    Pack {
        place: 3,
        rows: PackRows::Files(vec![entry("src/a.rs"), entry("src/b.rs")]),
    }
}

#[test]
fn a_pack_is_read_back_from_its_text() {
    let pack = two_files();
    let sent = pack.encode().unwrap();
    assert_eq!(sent.lines().count(), 3);
    assert_eq!(
        sent.lines().next(),
        Some(r#"{"kind":"files","place":3,"rows":2}"#)
    );
    assert_eq!(Pack::decode(&sent), Ok(pack));
}

#[test]
fn a_binding_that_leads_outside_arrives_as_one_and_with_no_more_than_was_known() {
    let end = |local| FactsEnd {
        path: RelativePath::parse("src/a.rs").unwrap(),
        facts: Digest::of(b"facts"),
        local: LocalId(local),
    };
    let row = |target| BindingRow {
        reference: end(1),
        target,
        source: BindingSource::Adapter {
            program: AdapterProgram::new(
                AdapterId::parse("indexer").unwrap(),
                "1",
                Digest::of(b"program"),
            )
            .unwrap(),
            local: false,
        },
        revision: Revision::zero(),
    };
    let outside = OutsideTarget {
        ecosystem: Ecosystem::cargo(),
        package: "core".into(),
        module: None,
        name: "Option::unwrap".into(),
        versions: Vec::new(),
    };
    let pack = Pack {
        place: 0,
        rows: PackRows::Bindings(vec![
            row(BindingTarget::Here(end(2))),
            row(BindingTarget::Outside(outside)),
        ]),
    };
    let sent = pack.encode().unwrap();
    let last = sent.lines().last().unwrap();
    assert!(
        last.contains(
            r#""target":{"outside":{"ecosystem":"cargo","package":"core","name":"Option::unwrap"}}"#
        ),
        "{last}"
    );
    assert_eq!(Pack::decode(&sent), Ok(pack));
}

/// Every kind without a row, its word in the text, and whether the receiver asks for its rows.
fn kinds() -> [(PackRows, &'static str, bool); 9] {
    [
        (PackRows::Files(Vec::new()), "files", false),
        (PackRows::Facts(Vec::new()), "facts", true),
        (PackRows::Packages(Vec::new()), "packages", false),
        (PackRows::Interfaces(Vec::new()), "interfaces", false),
        (PackRows::Witnesses(Vec::new()), "witnesses", false),
        (PackRows::Bindings(Vec::new()), "bindings", false),
        (PackRows::Observations(Vec::new()), "observations", false),
        (PackRows::Gaps(Vec::new()), "gaps", false),
        (PackRows::Texts(Vec::new()), "texts", true),
    ]
}

#[test]
fn a_pack_of_every_kind_is_read_as_that_kind() {
    for (rows, kind, _) in kinds() {
        let pack = Pack { place: 0, rows };
        let sent = pack.encode().unwrap();
        assert_eq!(
            sent,
            format!("{{\"kind\":\"{kind}\",\"place\":0,\"rows\":0}}\n")
        );
        assert_eq!(Pack::decode(&sent), Ok(pack));
    }
}

#[test]
fn only_packs_that_were_promised_have_a_place_in_a_list() {
    for (rows, kind, asked_for) in kinds() {
        assert_eq!(rows.kind().is_asked_for(), asked_for, "{kind}");
        let pack = Pack { place: 1, rows };
        let text = format!("{{\"kind\":\"{kind}\",\"place\":1,\"rows\":0}}\n");
        if asked_for {
            assert_eq!(pack.encode(), Err(PackError::Place), "{kind}");
            assert_eq!(Pack::decode(&text), Err(PackError::Place), "{kind}");
        } else {
            assert_eq!(Pack::decode(&text), Ok(pack), "{kind}");
        }
    }
}

#[test]
fn a_pack_that_is_not_what_a_publisher_would_write_is_refused() {
    let sent = two_files().encode().unwrap();
    let (head, rest) = sent.split_once('\n').unwrap();
    let (first, second) = rest.split_once('\n').unwrap();
    let second = second.trim_end();
    for (text, refused) in [
        (format!("{head}\n{first}\n"), PackError::Rows),
        (format!("{head}\n{second}\n{first}\n"), PackError::Order),
        (format!("{head}\n{first}\n{first}\n"), PackError::Order),
        (
            sent.replace(r#""size":7"#, r#""size": 7"#),
            PackError::NotCanonical,
        ),
        (sent.replace("files", "parcels"), PackError::Unreadable),
        (sent.replace("src/a.rs", "../a.rs"), PackError::Unreadable),
        (String::new(), PackError::Unreadable),
    ] {
        assert_eq!(Pack::decode(&text), Err(refused), "{text}");
    }
}

#[test]
fn a_pack_over_the_limit_is_neither_written_nor_read() {
    let row = |text: String| FactsPart {
        facts: Digest::of(b"facts"),
        part: 0,
        parts: 1,
        text,
    };
    let pack = Pack {
        place: 0,
        rows: PackRows::Facts(vec![row("a".repeat(MOST_PACK_BYTES))]),
    };
    assert_eq!(pack.encode(), Err(PackError::TooLarge));
    assert_eq!(
        Pack::decode(&" ".repeat(MOST_PACK_BYTES + 1)),
        Err(PackError::TooLarge)
    );
}

#[test]
fn a_summary_tells_a_list_that_lacks_a_pack_or_has_them_in_another_order() {
    let [a, b] = [Digest::of(b"a"), Digest::of(b"b")];
    let whole = PackSummary::of([(a, 10), (b, 4)]);
    assert_eq!((whole.packs, whole.rows), (2, 14));
    for other in [
        PackSummary::of([(a, 10)]),
        PackSummary::of([(b, 4), (a, 10)]),
        PackSummary::of([]),
    ] {
        assert_ne!(whole.digest, other.digest);
    }
}

#[test]
fn a_pack_is_taken_only_under_the_digest_of_its_text() {
    let sent = two_files().encode().unwrap();
    let digest = Digest::of(sent.as_bytes());
    assert_eq!(Pack::open(&digest, &sent), Ok(two_files()));
    let other = Digest::of(b"other");
    assert_eq!(Pack::open(&other, &sent), Err(PackError::Digest));
}

#[test]
fn rows_that_no_publisher_would_send_are_refused() {
    let part = |part, parts, text: &str| {
        PackRows::Texts(vec![TextPart {
            content: Digest::of(text.as_bytes()),
            part,
            parts,
            text: PartText::Text(text.to_owned()),
        }])
    };
    let facts = PackRows::Facts(vec![FactsPart {
        facts: Digest::of(b"facts"),
        part: 1,
        parts: 1,
        text: String::new(),
    }]);
    let gap = Gap {
        repository: Some(RepositoryId::made_up()),
        ..Gap::new(GapReason::AdapterMissing)
    };
    let detail = Gap {
        detail: Some("a".repeat(16 * 1024)),
        ..Gap::new(GapReason::AdapterMissing)
    };
    let large = FileEntry {
        size: u64::from(u32::MAX) + 1,
        ..entry("src/a.rs")
    };
    for (what, rows, refused) in [
        ("no part at all", part(0, 0, "a"), PackError::Part),
        ("a part behind the last", part(2, 2, "a"), PackError::Part),
        (
            "too many parts",
            part(0, MOST_PARTS + 1, "a"),
            PackError::Part,
        ),
        (
            "a part over the limit",
            part(0, 1, &"a".repeat(MOST_PART_BYTES + 1)),
            PackError::Part,
        ),
        ("the same of facts", facts, PackError::Part),
        (
            "a gap of a repository",
            PackRows::Gaps(vec![gap]),
            PackError::Elsewhere,
        ),
        ("a long row", PackRows::Gaps(vec![detail]), PackError::Row),
        (
            "a file larger than a text",
            PackRows::Files(vec![large]),
            PackError::Size,
        ),
        (
            "files in no order",
            PackRows::Files(vec![entry("src/b.rs"), entry("src/a.rs")]),
            PackError::Order,
        ),
    ] {
        let pack = Pack { place: 0, rows };
        assert_eq!(pack.check(), Err(refused), "{what}");
        let sent = pack.encode().unwrap();
        assert_eq!(Pack::decode(&sent), Err(refused), "{what}");
    }
}

#[test]
fn a_program_that_covered_no_file_is_told_too() {
    let row = |files| WitnessRow {
        source: BindingSource::Adapter {
            program: AdapterProgram::new(
                AdapterId::parse("indexer").unwrap(),
                "1",
                Digest::of(b"program"),
            )
            .unwrap(),
            local: false,
        },
        revision: Revision::zero(),
        files,
    };
    let covered = CoveredEntry {
        path: RelativePath::parse("src/a.rs").unwrap(),
        facts: Digest::of(b"facts"),
    };
    let pack = Pack {
        place: 0,
        rows: PackRows::Witnesses(vec![row(Vec::new()), row(vec![covered])]),
    };
    assert_eq!(Pack::decode(&pack.encode().unwrap()), Ok(pack));
}

#[test]
fn a_pack_is_filled_to_its_usual_length_and_always_takes_one_row() {
    let text = |length| "a".repeat(length);
    let mut fill = Fill::default();
    assert!(fill.takes(&text(USUAL_PACK_BYTES * 2)).unwrap());
    assert!(!fill.takes(&text(1)).unwrap());

    let mut fill = Fill::default();
    // The quotes and the end of the line count as well.
    assert!(fill.takes(&text(USUAL_PACK_BYTES - 6)).unwrap());
    assert!(fill.takes(&text(0)).unwrap());
    assert!(!fill.takes(&text(0)).unwrap());
}
