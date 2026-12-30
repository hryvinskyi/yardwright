use super::{Held, Moment, Pointer, PointerMoved, outlived};
use crate::snapshot::Revision;

fn pointer(generation: u64, moved: u64) -> Pointer {
    Pointer {
        generation,
        moved,
        revision: Revision::zero(),
    }
}

#[test]
fn a_pointer_moves_only_from_where_it_was_expected() {
    let other = Pointer {
        revision: Revision::parse(&"b".repeat(40)).unwrap(),
        ..pointer(2, 5)
    };
    for (what, now, expected, moves) in [
        ("the first publication", None, None, Some(1)),
        (
            "nobody was faster",
            Some(pointer(2, 5)),
            Some(pointer(2, 5)),
            Some(6),
        ),
        (
            "somebody was faster",
            Some(pointer(3, 6)),
            Some(pointer(2, 5)),
            None,
        ),
        (
            "it went away and came back",
            Some(pointer(2, 7)),
            Some(pointer(2, 5)),
            None,
        ),
        ("another revision", Some(other), Some(pointer(2, 5)), None),
        ("somebody was first", Some(pointer(1, 1)), None, None),
        ("there is no target", None, Some(pointer(1, 1)), None),
    ] {
        let moved = Pointer::follow(now.as_ref(), expected.as_ref(), 9, &Revision::zero());
        let expected = match moves {
            Some(moved) => Ok(pointer(9, moved)),
            None => Err(PointerMoved { now }),
        };
        assert_eq!(moved, expected, "{what}");
    }
}

#[test]
fn a_generation_outlives_the_newest_ones_only_while_something_holds_it() {
    let now = Moment(100);
    let held = |number, until: Option<i64>| Held {
        number,
        leased_until: until.map(Moment),
    };
    // The lease of the first is over at this moment, that of the second is not.
    let all = [
        held(1, Some(100)),
        held(2, Some(101)),
        held(3, None),
        held(4, None),
        held(5, None),
    ];
    for (what, pointer, keep, gone) in [
        ("the newest one is named", Some(5), 2, vec![1, 3]),
        ("an older one is named", Some(3), 1, vec![1, 4]),
        ("none is to be kept", Some(5), 0, vec![1, 3, 4]),
        ("the target goes", None, 0, vec![1, 3, 4, 5]),
        ("more than there are", Some(5), 9, vec![]),
    ] {
        assert_eq!(outlived(&all, pointer, keep, now), gone, "{what}");
    }
}
