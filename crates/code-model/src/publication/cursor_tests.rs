use super::{
    BindingRow, CoveredEntry, EndMark, FactsEnd, FactsPart, FileEntry, ObservationRow, Pack,
    PackCursor, PackKind, PackRows, PartMark, Passed, Speaker, WitnessMark, WitnessRow,
};
use crate::adapter::AdapterProgram;
use crate::digest::Digest;
use crate::evidence::TestResult;
use crate::facts::LocalId;
use crate::gaps::{Gap, GapReason};
use crate::names::{AdapterId, Language, RelativePath};
use crate::reader::{BindingSource, BindingTarget};
use crate::snapshot::Revision;

fn path(text: &str) -> RelativePath {
    RelativePath::parse(text).unwrap()
}

fn end(file: &str, local: u32) -> FactsEnd {
    FactsEnd {
        path: path(file),
        facts: Digest::of(file.as_bytes()),
        local: LocalId(local),
    }
}

fn source() -> BindingSource {
    BindingSource::Adapter {
        program: AdapterProgram::new(
            AdapterId::parse("asked").unwrap(),
            "1",
            Digest::of(b"program"),
        )
        .unwrap(),
        local: false,
    }
}

/// What is behind the last of some packs of one kind.
fn behind(packs: impl IntoIterator<Item = PackRows>) -> PackCursor {
    let mut cursor = None;
    for (place, rows) in (0..).zip(packs) {
        let place = if rows.kind().is_asked_for() { 0 } else { place };
        cursor = PackCursor::behind(cursor.as_ref(), &Pack { place, rows });
    }
    cursor.unwrap()
}

#[test]
fn the_next_pack_is_asked_for_by_the_last_row_before_it() {
    let gaps = |rows| PackRows::Gaps(vec![Gap::new(GapReason::AdapterMissing); rows]);
    let file = |file| FileEntry {
        path: path(file),
        content: Digest::of(b"content"),
        facts: Digest::of(b"facts"),
        language: Language::rust(),
        size: 7,
    };
    let part = |facts, part| FactsPart {
        facts,
        part,
        parts: 9,
        text: String::new(),
    };
    let witness = |files: &[&str]| WitnessRow {
        source: source(),
        revision: Revision::zero(),
        files: files
            .iter()
            .map(|file| CoveredEntry {
                path: path(file),
                facts: Digest::of(b"facts"),
            })
            .collect(),
    };
    let covered = |last: Option<&str>| {
        Passed::Witnesses(Some(WitnessMark {
            speaker: Speaker::Adapter(AdapterId::parse("asked").unwrap()),
            path: last.map(path),
        }))
    };
    let [a, b] = [Digest::of(b"a"), Digest::of(b"b")];
    for (kind, packs, place, passed) in [
        (PackKind::Gaps, vec![gaps(3), gaps(4)], 2, Passed::Gaps(7)),
        (
            PackKind::Files,
            vec![PackRows::Files(vec![file("src/a.rs"), file("src/b.rs")])],
            1,
            Passed::Files(Some(path("src/b.rs"))),
        ),
        (
            PackKind::Witnesses,
            vec![PackRows::Witnesses(vec![witness(&["a.rs", "b.rs"])])],
            1,
            covered(Some("b.rs")),
        ),
        (
            PackKind::Witnesses,
            vec![PackRows::Witnesses(vec![witness(&[])])],
            1,
            covered(None),
        ),
        (
            PackKind::Facts,
            vec![PackRows::Facts(vec![part(a, 8), part(b, 0)])],
            0,
            Passed::Facts(Some(PartMark { digest: b, part: 0 })),
        ),
    ] {
        let cursor = behind(packs);
        assert_eq!((cursor.place, &cursor.passed), (place, &passed));
        let text = cursor.to_string();
        assert_eq!(PackCursor::read(kind, &text), Some(cursor), "{text}");
        for other in [PackKind::Texts, PackKind::Interfaces] {
            assert_eq!(PackCursor::read(other, &text), None, "{text}");
        }
    }
    assert_eq!(PackCursor::read(PackKind::Gaps, ""), None);
    assert_eq!(PackCursor::read(PackKind::Gaps, "2.7"), None);
}

#[test]
fn what_is_said_of_one_end_is_counted_on_from_pack_to_pack() {
    let [first, second] = [Digest::of(b"first"), Digest::of(b"second")];
    let binding = |(file, local)| BindingRow {
        reference: end(file, local),
        target: BindingTarget::Here(end("src/z.rs", 0)),
        source: source(),
        revision: Revision::zero(),
    };
    let run = |(report, file, local)| ObservationRow {
        target: end(file, local),
        report,
        test: None,
        result: TestResult::Passed,
        revision: Revision::zero(),
    };
    let mark = |file, local, rows| EndMark {
        path: path(file),
        local: LocalId(local),
        rows,
    };
    let (a, b) = (("a.rs", 1), ("a.rs", 2));
    for (packs, passed) in [
        (vec![vec![a, b, b]], mark("a.rs", 2, 2)),
        (vec![vec![a, b, b], vec![b, b]], mark("a.rs", 2, 4)),
        (
            vec![vec![a, b, b], vec![b, ("b.rs", 2)]],
            mark("b.rs", 2, 1),
        ),
    ] {
        let rows = |pack: Vec<_>| PackRows::Bindings(pack.into_iter().map(binding).collect());
        let cursor = behind(packs.into_iter().map(rows));
        assert_eq!(cursor.passed, Passed::Bindings(Some(passed)));
        let text = cursor.to_string();
        assert_eq!(PackCursor::read(PackKind::Bindings, &text), Some(cursor));
    }
    let (a, b) = ((first, "a.rs", 1), (second, "a.rs", 1));
    for (packs, report, rows) in [
        (vec![vec![a, a], vec![a]], first, 3),
        (vec![vec![a, a], vec![b]], second, 1),
    ] {
        let of_pack = |pack: Vec<_>| PackRows::Observations(pack.into_iter().map(run).collect());
        let cursor = behind(packs.into_iter().map(of_pack));
        let passed = Passed::Observations(Some((report, mark("a.rs", 1, rows))));
        assert_eq!(cursor.passed, passed);
    }
}
