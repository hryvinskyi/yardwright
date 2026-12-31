use crate::Pair::{self, Added, Changed, Gone, Moved, Same};
use crate::paired;
use crate::sample::read;

/// The pairs of the paragraphs `old` and `new`, each a text of its own.
fn pairs(old: &[&str], new: &[&str]) -> Vec<Pair> {
    let (old, new) = (old.join("\n\n"), new.join("\n\n"));
    paired((&old, &read(&old)), (&new, &read(&new)))
}

#[test]
fn a_paragraph_is_known_again_where_it_stood_where_it_went_and_after_it_was_corrected() {
    let [first, second, third] = [
        "The queue holds ten tasks at most.",
        "A task ends after five minutes.",
        "Nobody else sees them.",
    ];
    let corrected = "A task ends after twenty minutes.";
    let new = "Something that was never said before.";
    for (now, pairs_now) in [
        (
            vec![first, second, third],
            vec![
                Same { old: 0, new: 0 },
                Same { old: 1, new: 1 },
                Same { old: 2, new: 2 },
            ],
        ),
        (
            vec![first, corrected, third],
            vec![
                Same { old: 0, new: 0 },
                Changed { old: 1, new: 1 },
                Same { old: 2, new: 2 },
            ],
        ),
        (
            vec![second, third, first],
            vec![
                Same { old: 1, new: 0 },
                Same { old: 2, new: 1 },
                Moved { old: 0, new: 2 },
            ],
        ),
        (
            vec![first, new, corrected, third],
            vec![
                Same { old: 0, new: 0 },
                Added(1),
                Changed { old: 1, new: 2 },
                Same { old: 2, new: 3 },
            ],
        ),
        (
            vec![first, new],
            vec![Same { old: 0, new: 0 }, Added(1), Gone(1), Gone(2)],
        ),
    ] {
        assert_eq!(pairs(&[first, second, third], &now), pairs_now, "{now:?}");
    }
}

#[test]
fn paragraphs_that_say_the_same_keep_their_order() {
    let old = ["None.", "Words of the first.", "None."];
    let same = pairs(&old, &old);
    assert_eq!(same, [0, 1, 2].map(|at| Same { old: at, new: at }));
    let fewer = pairs(&old, &["None.", "None."]);
    assert_eq!(
        fewer,
        [Same { old: 0, new: 0 }, Same { old: 2, new: 1 }, Gone(1)]
    );
}

#[test]
fn of_paragraphs_that_say_the_same_the_headings_above_tell_which_is_which() {
    let old = ["# A", "None.", "# B", "None."];
    for (new, pairs_now) in [
        (vec!["# B", "None."], vec![Same { old: 1, new: 0 }, Gone(0)]),
        (
            vec!["# Another", "None.", "# B", "None."],
            vec![Same { old: 0, new: 0 }, Same { old: 1, new: 1 }],
        ),
        (
            vec!["# B", "None.", "# C", "None.", "# A", "None."],
            vec![Same { old: 1, new: 0 }, Added(1), Moved { old: 0, new: 2 }],
        ),
    ] {
        assert_eq!(pairs(&old, &new), pairs_now, "{new:?}");
    }
}
