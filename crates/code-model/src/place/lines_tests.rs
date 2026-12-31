use super::{Encoding, LineStarts, Lines, Place, Site, Span};

/// Two lines ended by `\n`, one by `\r\n`, and a last one that nothing ends.
const TEXT: &str = "let a;\n// Ім'я 🦀 b\r\nend\nlast";

fn at(line: u32, column: u32) -> Place {
    Place { line, column }
}

#[test]
fn a_place_and_an_offset_lead_to_each_other() {
    let lines = Lines::of(TEXT.as_bytes()).unwrap();
    for (offset, place) in [
        (0, at(1, 1)),
        // The end of a line is a place on it.
        (6, at(1, 7)),
        (7, at(2, 1)),
        // Two bytes for each letter, four for the crab.
        (12, at(2, 6)),
        (18, at(2, 12)),
        (22, at(2, 16)),
        // The carriage return is where the line ends.
        (24, at(2, 18)),
        (26, at(3, 1)),
        (30, at(4, 1)),
        (34, at(4, 5)),
    ] {
        assert_eq!(lines.place(offset), Some(place), "{offset}");
        assert_eq!(lines.offset(place), Some(offset), "{place:?}");
    }
}

#[test]
fn what_is_no_place_is_refused() {
    let lines = Lines::of(TEXT.as_bytes()).unwrap();
    for (place, why) in [
        (at(1, 8), "past the end of a line"),
        (at(2, 19), "between the two characters that end a line"),
        (at(4, 6), "past the end of the text"),
        (at(2, 5), "inside a letter"),
        (at(2, 13), "inside the crab"),
        (at(5, 1), "a line that is not there"),
        (at(0, 1), "lines are counted from one"),
        (at(1, 0), "columns are counted from one"),
    ] {
        assert_eq!(lines.offset(place), None, "{why}");
    }
    for (offset, why) in [
        (35, "past the end of the text"),
        (11, "inside a letter"),
        (25, "between the two characters that end a line"),
    ] {
        assert_eq!(lines.place(offset), None, "{why}");
    }
}

#[test]
fn columns_of_other_programs_lead_to_the_same_bytes() {
    let lines = Lines::of(TEXT.as_bytes()).unwrap();
    // The second line, counted from zero: `// Ім'я 🦀 b`.
    for (encoding, column, offset, why) in [
        (Encoding::Utf8, 15, Some(22), "after the crab in bytes"),
        (Encoding::Utf16, 10, Some(22), "after the crab in units"),
        (Encoding::Utf32, 9, Some(22), "after the crab in characters"),
        (Encoding::Utf8, 4, None, "inside a letter"),
        (
            Encoding::Utf16,
            9,
            None,
            "between the two units of the crab",
        ),
        (Encoding::Utf8, 17, Some(24), "the end of the line in bytes"),
        (
            Encoding::Utf16,
            12,
            Some(24),
            "the end of the line in units",
        ),
        (
            Encoding::Utf32,
            11,
            Some(24),
            "the end of the line in characters",
        ),
        (Encoding::Utf8, 18, None, "past the end in bytes"),
        (Encoding::Utf16, 13, None, "past the end in units"),
        (Encoding::Utf32, 12, None, "past the end in characters"),
    ] {
        assert_eq!(lines.offset_in(1, column, encoding), offset, "{why}");
    }
    assert_eq!(lines.offset_in(4, 0, Encoding::Utf8), None);
}

#[test]
fn a_text_that_ends_its_last_line_has_an_empty_one_behind_it() {
    let lines = Lines::of(b"a\n").unwrap();
    assert_eq!(lines.place(2), Some(at(2, 1)));
    let nothing = Lines::of(b"").unwrap();
    assert_eq!(nothing.place(0), Some(at(1, 1)));
    assert_eq!(nothing.offset(at(1, 2)), None);
}

#[test]
fn the_kept_line_starts_answer_without_the_text() {
    let kept = serde_json::to_string(Lines::of(TEXT.as_bytes()).unwrap().starts()).unwrap();
    assert_eq!(kept, "[7,19,4,4]");
    let starts: LineStarts = serde_json::from_str(&kept).unwrap();
    assert_eq!(starts.place(22), Some(at(2, 16)));
    assert_eq!(starts.offset(at(2, 16)), Some(22));
    assert_eq!(starts.offset(at(4, 5)), Some(34));
    assert_eq!(starts.offset(at(4, 6)), None);
    assert_eq!(starts.offset(at(1, 8)), None);
    // Without the text nothing tells a column inside a letter from one before it.
    assert_eq!(starts.offset(at(2, 5)), Some(11));
}

#[test]
fn line_starts_that_no_text_has_are_refused() {
    for (kept, why) in [
        ("[]", "a text has a line"),
        ("[3,0,4]", "only the last line can be empty of its end"),
        ("[4294967295,1]", "longer than an offset can say"),
    ] {
        assert!(serde_json::from_str::<LineStarts>(kept).is_err(), "{why}");
    }
}

#[test]
fn a_site_is_told_only_of_bytes_the_text_has() {
    let lines = Lines::of(b"ab\ncd").unwrap();
    let span = Span { start: 3, end: 5 };
    assert_eq!(
        lines.site(span),
        Some(Site {
            span,
            place: at(2, 1)
        })
    );
    assert_eq!(lines.site(Span { start: 3, end: 6 }), None);
    assert_eq!(lines.site(Span { start: 4, end: 3 }), None);
}
