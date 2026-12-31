use crate::sample::{MARKS, read};
use crate::{merged, replaced, with_edition};

/// What becomes of `current` with the way from `base` to `other`, and the three texts of each conflict.
fn of(base: &str, current: &str, other: &str) -> (String, Vec<[String; 3]>) {
    let merged = merged(&MARKS, base, current, other);
    let conflicts = merged.conflicts.iter().map(|conflict| {
        let texts = [
            conflict.base.of(base),
            conflict.current.of(current),
            conflict.other.of(other),
        ];
        texts.map(str::to_owned)
    });
    let text = replaced(current, &merged.changes);
    read(&text);
    (text, conflicts.collect())
}

/// `text` with one thing in it changed.
fn with(text: &str, from: &str, to: &str) -> String {
    assert_eq!(text.matches(from).count(), 1, "{from}");
    text.replace(from, to)
}

const BASE: &str = "\
---
date: 2026-01-02
status: open
---
# Title

First paragraph,
in two lines.

Second paragraph.

- one
- two

Third   paragraph.
";

#[test]
fn changes_of_different_pieces_go_together() {
    for (mine, theirs) in [
        (("First", "Primary"), ("Second", "Other")),
        (("in two lines", "in two rows"), ("- one", "- 1")),
        (("- one\n", "- 1\n"), ("- two\n", "- 2\n")),
        (("# Title", "# Name"), ("First", "Primary")),
        (("2026-01-02", "2026-01-03"), ("open", "done")),
        (("status: open\n", ""), ("Second", "Other")),
        (
            ("date: 2026-01-02\n", ""),
            ("status: open\n", "status: open\ntags: [a]\n"),
        ),
        (("Second paragraph.\n\n", ""), ("- one", "- 1")),
        (
            ("First paragraph,\nin two lines.\n\n", ""),
            ("- two\n", "- two\n- three\n"),
        ),
        (
            ("Second paragraph.\n", "Second paragraph.\n\nNew one.\n"),
            ("Second", "Other"),
        ),
        (
            (
                "Second paragraph.\n",
                "Second paragraph.\n\n```\nnever closed\n",
            ),
            ("- two", "- 2"),
        ),
        (
            ("date: 2026-01-02\n", "date: 2026-01-02\n\n"),
            ("open", "done"),
        ),
        (
            ("date: 2026-01-02\n", "date: 2026-01-02\n\n"),
            ("2026-01-02", "2026-01-03"),
        ),
    ] {
        let (current, other) = (with(BASE, mine.0, mine.1), with(BASE, theirs.0, theirs.1));
        let both = with(&current, theirs.0, theirs.1);
        assert_eq!(
            of(BASE, &current, &other),
            (both.clone(), vec![]),
            "{mine:?} {theirs:?}"
        );
        assert_eq!(
            of(BASE, &other, &current),
            (both, vec![]),
            "{theirs:?} {mine:?}"
        );
    }
}

#[test]
fn one_piece_that_both_changed_stays_as_it_is_and_is_told_in_three_texts() {
    for (mine, theirs, conflict) in [
        (
            ("First", "Primary"),
            ("in two lines", "in two rows"),
            [
                "First paragraph,\nin two lines.\n",
                "Primary paragraph,\nin two lines.\n",
                "First paragraph,\nin two rows.\n",
            ],
        ),
        (
            ("Second paragraph.\n\n", ""),
            ("Second", "Other"),
            ["Second paragraph.\n", "", "Other paragraph.\n"],
        ),
        (
            ("Second paragraph.\n", "Second paragraph.\nA line.\n"),
            ("Second", "Other"),
            [
                "Second paragraph.\n",
                "Second paragraph.\nA line.\n",
                "Other paragraph.\n",
            ],
        ),
        (
            ("open", "done"),
            ("open", "held"),
            ["status: open\n", "status: done\n", "status: held\n"],
        ),
        (
            ("status: open\n", ""),
            ("open", "held"),
            ["status: open\n", "", "status: held\n"],
        ),
        (
            ("---\ndate", "---\ntags: [a]\ndate"),
            ("open\n", "open\ntags: [b]\n"),
            ["", "tags: [a]\n", "tags: [b]\n"],
        ),
        (
            ("# Title", "# Name"),
            ("# Title", "# Word"),
            ["# Title\n", "# Name\n", "# Word\n"],
        ),
        (
            ("Second paragraph.\n\n", ""),
            ("Second paragraph.\n", "Second paragraph.\n===\n"),
            ["Second paragraph.\n", "", "Second paragraph.\n===\n"],
        ),
        (
            ("Third   paragraph.", "Third one."),
            ("\nThird   paragraph.\n", ""),
            ["Third   paragraph.\n", "Third one.\n", ""],
        ),
        (("- one", "- 1"), ("- one\n", ""), ["- one\n", "- 1\n", ""]),
        (("- two\n", ""), ("- two", "- 2"), ["- two\n", "", "- 2\n"]),
        (("- one\n", ""), ("- one", "- 1"), ["- one\n", "", "- 1\n"]),
        (
            ("# Title\n\n", ""),
            ("# Title", "# Name"),
            ["# Title\n", "", "# Name\n"],
        ),
    ] {
        let (current, other) = (with(BASE, mine.0, mine.1), with(BASE, theirs.0, theirs.1));
        let conflict = conflict.map(str::to_owned);
        assert_eq!(
            of(BASE, &current, &other),
            (current.clone(), vec![conflict]),
            "{mine:?}"
        );
        // Nothing else is changed, so the text with the other edition in it is the other text. What both put in
        // comes to stand where the current text has it.
        let place = merged(&MARKS, BASE, &current, &other).conflicts[0];
        let taken = with_edition(&MARKS, &current, place.current, place.other.of(&other));
        let expected = if place.base.is_empty() {
            with(BASE, mine.0, &mine.1.replace("[a]", "[b]"))
        } else {
            other
        };
        assert_eq!(replaced(&current, &[taken]), expected, "{mine:?}");
    }
}

#[test]
fn the_same_change_of_both_is_one() {
    for (from, to) in [
        ("Second", "Other"),
        ("Second paragraph.\n\n", ""),
        ("- two\n", "- two\n- three\n"),
        ("open", "done"),
        ("status: open\n", "status: open\ntags: [a]\n"),
    ] {
        let both = with(BASE, from, to);
        assert_eq!(of(BASE, &both, &both), (both.clone(), vec![]), "{from}");
        assert_eq!(of(BASE, &both, BASE), (both.clone(), vec![]), "{from}");
        assert_eq!(of(BASE, BASE, &both), (both, vec![]), "{from}");
    }
}

#[test]
fn what_both_put_in_is_there_once_whatever_else_one_of_them_did_beside_it() {
    for (base, one, other, both) in [
        (
            "A\n\nB\n",
            "A\n\nX\n\nB\n",
            "A\n\nX\n\nB2\n",
            "A\n\nX\n\nB2\n",
        ),
        (
            "A\n\nB\n",
            "A\n\nX\n\nB\n",
            "A2\n\nX\n\nB\n",
            "A2\n\nX\n\nB\n",
        ),
        ("A\n", "A\n\nX\n", "A\n\nX\n\nY\n", "A\n\nX\n\nY\n"),
        ("A\n", "X\n\nA\n", "Y\n\nX\n\nA\n", "Y\n\nX\n\nA\n"),
        (
            "A\n\nB\n\nC\n",
            "A\n\nX\n\nB\n\nY\n\nC\n",
            "A\n\nX\n\nB2\n\nY\n\nZ\n\nC\n",
            "A\n\nX\n\nB2\n\nY\n\nZ\n\nC\n",
        ),
        (
            "A\n\nB\n\nC\n",
            "A\n\nX\n\nB\n\nY\n\nC\n",
            "A\n\nZ\n\nX\n\nB2\n\nY\n\nC\n",
            "A\n\nZ\n\nX\n\nB2\n\nY\n\nC\n",
        ),
        (
            "A\n\nB\n",
            "A\n\nX\n\nY\n\nB\n",
            "A\n\nX\n\nZ\n\nY\n\nB2\n",
            "A\n\nX\n\nZ\n\nY\n\nB2\n",
        ),
        (
            "A\n",
            "A\n\n## H\n\nX\n",
            "A\n\n## H\n\nX\n\n## I\n\nY\n",
            "A\n\n## H\n\nX\n\n## I\n\nY\n",
        ),
        (
            "A\n",
            "A\n\n## H\n\nX\n",
            "A\n\n## I\n\nY\n\n## H\n\nX\n",
            "A\n\n## I\n\nY\n\n## H\n\nX\n",
        ),
    ] {
        for (current, other) in [(one, other), (other, one)] {
            assert_eq!(
                of(base, current, other),
                (both.to_owned(), vec![]),
                "{current:?} {other:?}"
            );
        }
    }
    let each_wrote_more = of("A\n", "A\n\nX\n\nY\n", "A\n\nX\n\nZ\n");
    assert_eq!(each_wrote_more, ("A\n\nX\n\nY\n\nZ\n".to_owned(), vec![]));
    let each_ended_with_a_rule = of("A\n", "A\n\nY\n\n---\n", "A\n\nZ\n\n---\n");
    assert_eq!(
        each_ended_with_a_rule,
        ("A\n\nY\n\n---\n\nZ\n\n---\n".to_owned(), vec![])
    );
}

#[test]
fn what_each_put_beside_words_of_its_own_stays_with_them() {
    for (base, current, other, both) in [
        (
            "# Log\n",
            "# Log\n\n## Alice\n\nDone.\n",
            "# Log\n\n## Bob\n\nDone.\n",
            "# Log\n\n## Alice\n\nDone.\n\n## Bob\n\nDone.\n",
        ),
        (
            "# Log\n",
            "# Log\n\n## Alice\n\nDone.\n\nX\n",
            "# Log\n\n## Bob\n\nDone.\n\nY\n",
            "# Log\n\n## Alice\n\nDone.\n\nX\n\n## Bob\n\nDone.\n\nY\n",
        ),
        (
            "# Log\n",
            "# Log\n\n## Alice\n\nDone.\n",
            "# Log\n\nDone.\n",
            "# Log\n\nDone.\n\n## Alice\n\nDone.\n",
        ),
        (
            "A\n",
            "A\n\n## H\n\n### I\n\nX\n",
            "A\n\n### I\n\nX\n",
            "A\n\n### I\n\nX\n\n## H\n\n### I\n\nX\n",
        ),
        // Notes of Monday, and Tuesday.
        (
            "# Log\n\n## Monday\n\nA\n",
            "# Log\n\n## Monday\n\nA\n\n## Tuesday\n\nB\n",
            "# Log\n\n## Monday\n\nA\n\n### Notes\n\nC\n",
            "# Log\n\n## Monday\n\nA\n\n### Notes\n\nC\n\n## Tuesday\n\nB\n",
        ),
        (
            "A\n",
            "A\n\n### B\n\n## C\n\n### D\n",
            "A\n\n#### E\n\n### F\n\n## G\n",
            "A\n\n#### E\n\n### B\n\n### F\n\n## C\n\n### D\n\n## G\n",
        ),
        (
            "- a\n",
            "- a\n\n^one\n",
            "- a\n\nX\n\n| b |\n|---|\n\n^one\n",
            "- a\n\n^one\n\nX\n\n| b |\n|---|\n\n^one\n",
        ),
        // Below a rule the line is a paragraph and names nothing.
        (
            "A\n",
            "A\n\n---\n\n^one\n",
            "A\n\n^one\n\nX\n",
            "A\n\n^one\n\n---\n\n^one\n\nX\n",
        ),
    ] {
        assert_eq!(
            of(base, current, other),
            (both.to_owned(), vec![]),
            "{current:?} {other:?}"
        );
    }
}

#[test]
fn the_name_of_a_block_does_not_come_to_name_another_one() {
    let named = "A\n\n- a\n- b\n\n^one\n";
    let base = "A\n\n- a\n- b\n";
    for (other, both) in [
        ("A\n\n- a\n", "A\n\n- a\n\n^one\n"),
        ("A\n\n- a\n- c\n", "A\n\n- a\n- c\n\n^one\n"),
        ("A\n\n- a\n- b\n- c\n", "A\n\n- a\n- b\n- c\n\n^one\n"),
    ] {
        for (current, other) in [(named, other), (other, named)] {
            assert_eq!(
                of(base, current, other),
                (both.to_owned(), vec![]),
                "{current:?} {other:?}"
            );
        }
    }
    // What came between the items, or stood there, parts the name from the first of them.
    for (base, named, other, conflict) in [
        (
            "- a\n- b\n",
            "- a\n\nX\n\n- b\n\n^one\n",
            "- a\n\nX\n",
            ["- b\n", "- b\n\n^one\n", ""],
        ),
        (
            "- a\n\nX\n\n- b\n",
            "- a\n\nX\n\n- b\n\n^one\n",
            "- a\n",
            ["- b\n", "- b\n\n^one\n", ""],
        ),
        (
            "- a\n- b\n",
            "- a\n\nX\n\n- b\n\n^one\n",
            "- a\n",
            ["- b\n", "- b\n\n^one\n", ""],
        ),
        // Each of them took away the other item.
        (
            "X\n\n- a\n- b\n",
            "X\n\n- b\n\n^one\n",
            "X\n\n- a\n",
            ["- b\n", "- b\n\n^one\n", ""],
        ),
    ] {
        let [was, own, left] = conflict;
        for (current, other, conflict) in [
            (named, other, [was, own, left]),
            (other, named, [was, left, own]),
        ] {
            let (_, conflicts) = of(base, current, other);
            assert_eq!(
                conflicts,
                vec![conflict.map(str::to_owned)],
                "{current:?} {other:?}"
            );
        }
    }
    // A heading that one of them replaced by the name, and one that the other put above it.
    let (base, named) = ("> q\n\n# H\n", "> q\n\n^one\n\nX\n");
    let other = "> q\n\nX\n\n# H\n";
    for (current, other) in [(named, other), (other, named)] {
        let both = "> q\n\n^one\n\nX\n\nX\n".to_owned();
        assert_eq!(of(base, current, other), (both, vec![]), "{current:?}");
    }
    for (current, other, conflict) in [
        (named, "# H\n", ["> q\n\n# H\n", named, "# H\n"]),
        ("# H\n", named, ["> q\n\n# H\n", "# H\n", named]),
    ] {
        assert_eq!(
            of(base, current, other),
            (current.to_owned(), vec![conflict.map(str::to_owned)])
        );
    }
    // What stands behind the name is no part of its block.
    let (named, other) = ("- a\n\n^one\n\nX\n", "X\n");
    for (current, other, conflict) in [
        (named, other, ["- a\n", "- a\n\n^one\n", ""]),
        (other, named, ["- a\n", "", "- a\n\n^one\n"]),
    ] {
        assert_eq!(
            of("- a\n", current, other),
            (current.to_owned(), vec![conflict.map(str::to_owned)])
        );
    }
    let (base, named) = ("A\n\n- a\n", "A\n\n- a\n\n^one\n");
    for (other, left) in [
        ("A\n", ""),
        ("A\n\nX\n", "X\n"),
        ("A\n\n- z\n\nX\n", "- z\n\nX\n"),
    ] {
        for (current, other, conflict) in [
            (named, other, ["- a\n", "- a\n\n^one\n", left]),
            (other, named, ["- a\n", left, "- a\n\n^one\n"]),
        ] {
            assert_eq!(
                of(base, current, other),
                (current.to_owned(), vec![conflict.map(str::to_owned)]),
                "{current:?} {other:?}"
            );
        }
    }
}

#[test]
fn a_piece_that_would_become_another_one_beside_the_other_change_is_a_conflict() {
    for (base, current, other, conflict) in [
        (
            "A\n",
            "A\n\n- a\n",
            "A\n\n    code\n",
            ["", "- a\n", "    code\n"],
        ),
        (
            "A\n\nB\n\nC\n",
            "A\n\n- a\n\nB\n\nC\n",
            "A\n\n    code\n\nC\n",
            ["B\n", "- a\n\nB\n", "    code\n"],
        ),
        (
            "A\n",
            "A\n\n```\ncode\n",
            "A\n\nX\n",
            ["", "```\ncode\n", "X\n"],
        ),
        // What a block took in that somebody did not end is told apart from there on, not above it.
        (
            "A\n\nB\n\nC\n\nD\n",
            "A\n\n- a\n\nB\n\n```\nC\n\nD\n",
            "A\n\n    code\n\nB\n\nC\n\nD\n",
            ["B\n", "- a\n\nB\n\n```\n", "    code\n\nB\n"],
        ),
        // `B` goes on the item, and the block that both put in parts them.
        (
            "- a\nB\n",
            "- a\n```\nX\n```\n",
            "- a\n```\nX\n```\nB\n",
            ["- a\nB\n", "- a\n", "- a\n```\nX\n```\nB\n"],
        ),
    ] {
        assert_eq!(
            of(base, current, other),
            (current.to_owned(), vec![conflict.map(str::to_owned)]),
            "{current:?} {other:?}"
        );
    }
    // The other way round each stays what it is.
    assert_eq!(
        of("A\n", "A\n\n    code\n", "A\n\n- a\n"),
        ("A\n\n    code\n\n- a\n".to_owned(), vec![])
    );
}

#[test]
fn what_is_put_in_stays_what_it_is_and_under_its_heading() {
    for (base, current, other, both) in [
        (
            "Intro.\n# Old\n\nText.\n",
            "Intro.\n# Old\nNew.\n\nText.\n",
            "Intro.\n\nText.\n",
            "Intro.\n\nNew.\n\nText.\n",
        ),
        (
            "Intro.\n# Old\n\nText.\n",
            "Intro.\n\nText.\n",
            "Intro.\n# Old\nNew.\n\nText.\n",
            "Intro.\n\nNew.\n\nText.\n",
        ),
        ("A\n\nB\n", "A\n\nX\n\nB\n", "A\n", "A\n\nX\n"),
        ("A\n\nB\n", "A\n", "A\n\nX\n\nB\n", "A\n\nX\n"),
        (
            "A\n\n[a]: 1\n",
            "A\n\n[a]: 1\n\nX\n",
            "A\n\n[a]: 1\n[b]: 2\n",
            "A\n\n[a]: 1\n\nX\n\n[b]: 2\n",
        ),
        (
            "# H\n\nB\n",
            "# H\nX\n\nB\n",
            "# H\n---\n\nB\n",
            "# H\nX\n\n---\n\nB\n",
        ),
        ("a\n", "a\n\nX\n", "a\n===\n", "a\n===\n\nX\n"),
        ("a\n", "a\n\nX\n", "```\na\n```\n", "```\na\n```\n\nX\n"),
        (
            "# H\n\nA\n",
            "# H\n\nA\n\n## I\n\nB\n",
            "# H\n\nA\n\nX\n",
            "# H\n\nA\n\nX\n\n## I\n\nB\n",
        ),
        (
            "A\n\n---\n\nB\n",
            "---\n\nB\n",
            "A\n\n---\n\nB\n\n---\n",
            "\n---\n\nB\n\n---\n",
        ),
        (
            "- a\n- b\n",
            "- a\n- b\n\nX\n",
            "- a\n- b\n\n^one\n",
            "- a\n- b\n\n^one\n\nX\n",
        ),
    ] {
        assert_eq!(
            of(base, current, other),
            (both.to_owned(), vec![]),
            "{current:?} {other:?}"
        );
    }
}

#[test]
fn what_both_put_into_one_place_stands_there_twice_the_current_one_first() {
    for (base, mine, theirs, both) in [
        ("A\n", "A\n\nX\n", "A\n\nY\n", "A\n\nX\n\nY\n"),
        ("A", "A\n\nX", "A\n\nY", "A\n\nX\n\nY"),
        (
            "A\n\nB\n",
            "A\n\nX\n\nB\n",
            "A\n\nY\n\nB\n",
            "A\n\nX\n\nY\n\nB\n",
        ),
        ("# T\n", "# T\nX\n", "# T\nY\n", "# T\nX\n\nY\n"),
        ("- a\n", "- a\n- x\n", "- a\n- y\n", "- a\n- x\n- y\n"),
        ("", "X\n", "Y\n", "X\n\nY\n"),
        (
            "",
            "---\na: 1\n---\n",
            "---\nb: 2\n---\n",
            "---\na: 1\nb: 2\n---\n",
        ),
        (
            "A\n",
            "---\na: 1\n---\nA\n",
            "Y\n\nA\n",
            "---\na: 1\n---\nY\n\nA\n",
        ),
    ] {
        assert_eq!(
            of(base, mine, theirs),
            (both.to_owned(), vec![]),
            "{mine:?} {theirs:?}"
        );
    }
}

#[test]
fn a_repeated_piece_is_put_in_whole() {
    let code = |name: &str| format!("```\n{name}\n```\n");
    let base = format!("{}\n{}", code("a"), code("b"));
    let current = format!("{}\n{}", code("a"), code("changed"));
    let other = format!("{}\n{}\n{}", code("a"), code("new"), code("b"));
    let both = format!("{}\n{}\n{}", code("a"), code("new"), code("changed"));
    assert_eq!(of(&base, &current, &other), (both, vec![]));
}

#[test]
fn how_lines_end_is_no_change_and_stays_the_current_one() {
    let windows = BASE.replace('\n', "\r\n");
    let open = BASE.trim_end();
    for same in [windows.as_str(), open] {
        assert_eq!(of(BASE, BASE, same), (BASE.to_owned(), vec![]));
        assert_eq!(of(same, BASE, same), (BASE.to_owned(), vec![]));
    }
    let other = with(&with(BASE, "Second", "Other"), "open", "done");
    let becomes = other.replace('\n', "\r\n");
    assert_eq!(of(BASE, &windows, &other), (becomes, vec![]));
    let other = with(BASE, "Third", "Last");
    assert_eq!(
        of(BASE, open, &other),
        (other.trim_end().to_owned(), vec![])
    );
}

#[test]
fn metadata_that_cannot_be_read_are_one_piece() {
    let base = "---\na: [1\nb: 2\n---\nText\n";
    let (current, other) = (with(base, "[1", "[2"), with(base, "b: 2", "b: 3"));
    let (text, conflicts) = of(base, &current, &with(&other, "Text", "Words"));
    assert_eq!(text, with(&current, "Text", "Words"));
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0][2], "---\na: [1\nb: 3\n---\n");
}

/// Texts of a few lines each, drawn in an order that is the same every time.
struct Drawn(u64);

impl Drawn {
    const LINES: [&'static str; 24] = [
        "",
        "",
        "",
        "a",
        "b",
        "  c",
        "# h",
        "## i",
        "===",
        "- a",
        "- b",
        "  - c",
        "1. d",
        "> q",
        "```",
        "---",
        "a: 1",
        "| a |",
        "|---|",
        "<div>",
        "<!-- made:start a -->",
        "<!-- made:end -->",
        "[x]: y",
        "^l",
    ];

    fn next(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % below
    }

    fn lines(&mut self, most: usize) -> Vec<&'static str> {
        (0..self.next(most + 1))
            .map(|_| Self::LINES[self.next(24)])
            .collect()
    }

    /// `lines` with a few of them others.
    fn edited(&mut self, lines: &[&'static str]) -> Vec<&'static str> {
        let mut lines = lines.to_vec();
        for _ in 0..=self.next(3) {
            let at = self.next(lines.len() + 1);
            let end = (at + self.next(3)).min(lines.len());
            let new = self.lines(3);
            lines.splice(at..end, new);
        }
        lines
    }
}

/// The blocks of a text that have a number each: what they begin with, and the number.
fn numbered(text: &str) -> Vec<(&str, &str)> {
    let lines = text.lines().filter_map(|line| {
        let at = line.find(|sign: char| sign.is_ascii_digit())?;
        Some((&line[..at], &line[at..at + 2]))
    });
    lines.collect()
}

/// The number of the heading that the last one of `blocks` is under.
fn heading_of<'t>(blocks: &[(&str, &'t str)]) -> Option<&'t str> {
    let level = |begin: &str| begin.starts_with('#').then(|| begin.matches('#').count());
    let (last, above) = blocks.split_last()?;
    let own = level(last.0).unwrap_or(usize::MAX);
    let is_above = |(begin, _): &&(&str, &str)| level(begin).is_some_and(|level| level < own);
    above.iter().rfind(is_above).map(|(_, number)| *number)
}

/// The block that has the name.
fn named<'t>(text: &'t str, name: &str) -> Option<&'t str> {
    let labels = read(text).labels;
    let label = labels.iter().find(|label| label.name == name)?;
    Some(label.names.of(text))
}

/// Whether the name stands right below its block. One with nothing above it is a
/// paragraph until somebody puts something there, and a definition above it is no block.
fn is_below_its_block(text: &str, name: &str) -> bool {
    let blocks = numbered(text);
    let above = blocks.iter().take_while(|(_, number)| *number != name);
    above
        .last()
        .is_some_and(|(begin, _)| !begin.starts_with(['^', '[']))
}

#[test]
fn what_either_wrote_is_there_once_and_what_either_took_away_is_gone() {
    const FORMS: [(&str, &str); 9] = [
        ("words ", ".\n\n"),
        ("# head ", ".\n"),
        ("## head ", ".\n"),
        ("### head ", ".\n"),
        ("- item ", ".\n\n"),
        ("> quote ", ".\n\n"),
        ("```\ncode ", ".\n```\n"),
        ("[name]: file-", "\n"),
        ("^name-", "\n\n"),
    ];
    let mut drawn = Drawn(11);
    let mut merges = 0;
    for _ in 0..10_000 {
        let mut count = 0;
        let mut block = |drawn: &mut Drawn| {
            count += 1;
            let (begin, end) = FORMS[drawn.next(FORMS.len())];
            format!("{begin}{count:02}{end}")
        };
        let base: Vec<_> = (0..=drawn.next(6)).map(|_| block(&mut drawn)).collect();
        // What the first side put in, which the second one can have put in as well.
        let mut known: Vec<String> = Vec::new();
        let sides = [false, true].map(|is_second| {
            let mut side = base.clone();
            for _ in 0..=drawn.next(3) {
                let at = drawn.next(side.len() + 1);
                let end = (at + drawn.next(2)).min(side.len());
                let new = (0..drawn.next(3)).map(|_| {
                    if is_second && !known.is_empty() && drawn.next(2) == 0 {
                        return known.remove(drawn.next(known.len()));
                    }
                    block(&mut drawn)
                });
                let new: Vec<_> = new.collect();
                if !is_second {
                    known.extend(new.clone());
                }
                side.splice(at..end, new);
            }
            side
        });
        let [current, other] = sides.each_ref().map(|side| side.concat());
        let (text, conflicts) = of(&base.concat(), &current, &other);
        if !conflicts.is_empty() {
            continue;
        }
        merges += 1;
        for number in 1..=count {
            let number = format!("{number:02}");
            let has = |blocks: &[String]| blocks.iter().any(|block| block.contains(&number));
            let times = match (has(&base), sides.each_ref().map(|side| has(side))) {
                (true, [true, true]) => 1..=1,
                (true, _) | (false, [false, false]) => 0..=0,
                // Once, or by the words of each side that it belongs to.
                (false, [true, true]) => 1..=2,
                (false, _) => 1..=1,
            };
            assert!(
                times.contains(&text.matches(&number).count()),
                "{number:?} of {base:?} {current:?} {other:?}: {text:?}"
            );
        }
        let merged = numbered(&text);
        // A heading that stands for a block takes what stood below that block.
        let only_put_in = base
            .iter()
            .all(|block| sides.iter().all(|side| side.contains(block)));
        let base = base.concat();
        for (at, (begin, number)) in merged.iter().enumerate() {
            // What only one side has.
            let (side, foreign) = match [&current, &other].map(|side| side.contains(number)) {
                [true, false] => (&current, &other),
                [false, true] => (&other, &current),
                [true, true] | [false, false] => continue,
            };
            let heading = heading_of(&merged[..=at]).filter(|heading| !side.contains(heading));
            if let Some(heading) = heading.filter(|_| only_put_in) {
                let from = merged.iter().position(|(_, one)| *one == heading).unwrap();
                assert!(
                    merged[from..at].iter().any(|(_, one)| base.contains(one)),
                    "{number} came under {heading}: {base:?} {current:?} {other:?}: {text:?}"
                );
            }
            let name = format!("name-{number}");
            let is_below = *begin == "^name-" && is_below_its_block(side, number);
            if let Some(own) = named(side, &name).filter(|_| is_below) {
                let block = named(&text, &name);
                // A list with other items, or what the other side made of the block. A name at the very
                // beginning is a paragraph.
                let kind = |block: &str| {
                    block
                        .replacen("^name-", "words ", 1)
                        .get(..2)
                        .map(str::to_owned)
                };
                let is_it = |block: &str| {
                    let is_other = own.starts_with("- ") || !foreign.contains(own);
                    block == own || is_other && kind(block) == kind(own)
                };
                assert!(
                    block.is_some_and(is_it),
                    "{name} names {block:?}: {base:?} {current:?} {other:?}: {text:?}"
                );
            }
        }
    }
    assert!(merges > 1000, "{merges}");
}

#[test]
fn a_change_put_onto_the_text_that_it_was_made_of_is_that_change() {
    let mut drawn = Drawn(7);
    for _ in 0..4000 {
        let base = drawn.lines(14);
        let (current, other) = (drawn.edited(&base), drawn.edited(&base));
        let text = |lines: &[&str]| {
            lines
                .iter()
                .map(|line| format!("{line}\n"))
                .collect::<String>()
        };
        let (base, current, other) = (text(&base), text(&current), text(&other));
        assert_eq!(
            of(&base, &base, &other),
            (other.clone(), vec![]),
            "{base:?}"
        );
        assert_eq!(
            of(&base, &current, &base),
            (current.clone(), vec![]),
            "{base:?}"
        );
        assert_eq!(
            of(&base, &current, &current),
            (current.clone(), vec![]),
            "{base:?}"
        );
        of(&base, &current, &other);
    }
}
