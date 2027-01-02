use crate::{Replacement, Span, place_before, replaced};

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
