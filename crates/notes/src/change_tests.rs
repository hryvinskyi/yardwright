use crate::{Replacement, Span, changes_to, place_before, replaced};

#[test]
fn what_makes_one_text_another_leaves_the_lines_that_both_have() {
    for (from, to, changes) in [
        ("a\nb\nc\n", "a\nb\nc\n", vec![]),
        ("a\nb\nc\n", "a\nx\nc\n", vec![(2, 4, "x\n")]),
        (
            "a\nb\nc\n",
            "x\nb\ny\nz\n",
            vec![(0, 2, "x\n"), (4, 6, "y\nz\n")],
        ),
        ("a\nc\n", "a\nb\nc\n", vec![(2, 2, "b\n")]),
        ("a\nb\nc\n", "a\nc\n", vec![(2, 4, "")]),
        // The end of a line is of it, and the last one can have none.
        ("a\nb", "a\nb\n", vec![(2, 3, "b\n")]),
        ("a\r\nb\n", "a\nb\n", vec![(0, 3, "a\n")]),
        ("", "a", vec![(0, 0, "a")]),
        ("a\n", "", vec![(0, 2, "")]),
    ] {
        let made = changes_to(from, to);
        let told: Vec<_> = made
            .iter()
            .map(|Replacement { at, text }| (at.start, at.end, text.as_str()))
            .collect();
        assert_eq!(told, changes, "{from:?} {to:?}");
        assert_eq!(replaced(from, &made), to);
    }
}

#[test]
fn a_place_in_a_changed_text_is_known_in_the_one_before() {
    let text = "one two three";
    let changes = [(4, 7, "2"), (8, 8, "and "), (8, 13, "THREE!")];
    let changes = changes.map(|(from, to, new)| Replacement {
        at: Span::from(from..to),
        text: new.to_owned(),
    });
    assert_eq!(replaced(text, &changes), "one 2 and THREE!");
    for (new, old) in [
        // What no change touched, before, between and behind them.
        (0..3, 0..3),
        (5..6, 7..8),
        // What a change brought stands for what it took, and what stands around it stays outside.
        (4..5, 4..7),
        (3..6, 3..8),
        (10..16, 8..13),
        (0..16, 0..13),
    ] {
        let found = place_before(&changes, Span::from(new.clone()));
        assert_eq!(found, Span::from(old), "{new:?}");
    }
    assert_eq!(place_before(&[], Span::from(2..4)), Span::from(2..4));
}
