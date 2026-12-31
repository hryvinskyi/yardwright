use crate::{Replacement, changes_to, replaced};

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
