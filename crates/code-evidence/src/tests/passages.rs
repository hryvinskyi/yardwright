//! Lines that are looked for by what they say.

use crate::{Lines, Passage, passage_of, where_is};

#[test]
fn lines_are_found_again_wherever_they_moved_and_however_the_file_ends() {
    let lines = |first, last| Lines { first, last };
    let text = "a\n  b\nc\nd\n";
    let of = lines(2, 3);
    let digest = passage_of(text, of).unwrap();
    for (now, expected) in [
        (text, Passage::Here(of)),
        ("new\na\n  b\nc\nd\n", Passage::Here(lines(3, 4))),
        ("  b\nc", Passage::Here(lines(1, 2))),
        // What stands at the old place counts before the same lines elsewhere.
        ("a\n  b\nc\n  b\nc\n", Passage::Here(of)),
        ("  b\nc\nx\n  b\nc\n", Passage::Several),
        ("a\nb\nc\nd\n", Passage::Nowhere),
        ("", Passage::Nowhere),
    ] {
        assert_eq!(where_is(now, of, digest), expected, "{now:?}");
    }
    assert_eq!(passage_of(text, lines(4, 5)), None);
    assert_eq!(passage_of(text, lines(0, 1)), None);
}
