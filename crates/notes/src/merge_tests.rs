use crate::sample::{MARKS, read};
use crate::{merged, replaced};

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
    ] {
        let (current, other) = (with(BASE, mine.0, mine.1), with(BASE, theirs.0, theirs.1));
        let conflict = conflict.map(str::to_owned);
        assert_eq!(
            of(BASE, &current, &other),
            (current, vec![conflict]),
            "{mine:?}"
        );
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

#[test]
fn what_either_wrote_is_there_once_and_what_either_took_away_is_gone() {
    const FORMS: [(&str, &str); 6] = [
        ("words ", "\n\n"),
        ("# head ", "\n"),
        ("- item ", "\n"),
        ("> quote ", "\n\n"),
        ("```\ncode ", "\n```\n"),
        ("[name]: file-", "\n"),
    ];
    let mut drawn = Drawn(11);
    let mut merges = 0;
    for _ in 0..4000 {
        let mut count = 0;
        let mut block = |drawn: &mut Drawn| {
            count += 1;
            let (begin, end) = FORMS[drawn.next(6)];
            format!("{begin}{count:02}.{end}")
        };
        let base: Vec<_> = (0..=drawn.next(6)).map(|_| block(&mut drawn)).collect();
        let sides = [(), ()].map(|()| {
            let mut side = base.clone();
            for _ in 0..=drawn.next(3) {
                let at = drawn.next(side.len() + 1);
                let end = (at + drawn.next(2)).min(side.len());
                let new: Vec<_> = (0..drawn.next(3)).map(|_| block(&mut drawn)).collect();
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
            let number = format!("{number:02}.\n");
            let has = |blocks: &[String]| blocks.iter().any(|block| block.contains(&number));
            let stays = if has(&base) {
                sides.iter().all(|side| has(side))
            } else {
                sides.iter().any(|side| has(side))
            };
            assert_eq!(
                text.matches(&number).count(),
                usize::from(stays),
                "{number:?} of {base:?} {current:?} {other:?}: {text:?}"
            );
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
