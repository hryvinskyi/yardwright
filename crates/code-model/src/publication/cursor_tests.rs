use super::{FactsPart, Pack, PackCursor, PackKind, PackRows};
use crate::digest::Digest;
use crate::gaps::{Gap, GapReason};

#[test]
fn the_next_pack_is_asked_for_by_what_came_before_it() {
    let gaps = |place, rows| Pack {
        place,
        rows: PackRows::Gaps(vec![Gap::new(GapReason::AdapterMissing); rows]),
    };
    let first = PackCursor::behind(None, &gaps(0, 3)).unwrap();
    let second = PackCursor::behind(Some(&first), &gaps(1, 4)).unwrap();
    assert_eq!(second, PackCursor::List { place: 2, rows: 7 });

    let part = |facts, part| FactsPart {
        facts,
        part,
        parts: 9,
        text: String::new(),
    };
    let [a, b] = [Digest::of(b"a"), Digest::of(b"b")];
    let facts = Pack {
        place: 0,
        rows: PackRows::Facts(vec![part(a, 8), part(b, 0)]),
    };
    let third = PackCursor::behind(Some(&second), &facts).unwrap();
    assert_eq!(third, PackCursor::Asked { digest: b, part: 0 });

    for (cursor, kind) in [(second, PackKind::Gaps), (third, PackKind::Facts)] {
        assert_eq!(PackCursor::read(kind, &cursor.to_string()), Some(cursor));
    }
    for text in [
        "",
        "2",
        "2.",
        "2.7.1",
        "-1.0",
        "02.7",
        "+2.7",
        &third.to_string(),
    ] {
        assert_eq!(PackCursor::read(PackKind::Gaps, text), None, "{text}");
    }
    assert_eq!(PackCursor::read(PackKind::Facts, &second.to_string()), None);
}
