use crate::ports::Vector;
use crate::ranking::{Close, fuse};

#[test]
fn a_score_is_one_over_sixty_plus_the_rank_summed_over_the_lists_that_hold_the_entry() {
    let fused = fuse(&[&['a', 'b', 'c'], &['d', 'e', 'c']]);

    let expected = [
        ('c', 2.0 / 63.0),
        ('a', 1.0 / 61.0),
        ('d', 1.0 / 61.0),
        ('b', 1.0 / 62.0),
        ('e', 1.0 / 62.0),
    ];
    assert_eq!(fused.len(), expected.len());
    for ((id, score), (want_id, want_score)) in fused.iter().zip(expected) {
        assert_eq!(*id, want_id);
        assert!(
            (score - want_score).abs() < 1e-12,
            "{id}: {score} != {want_score}"
        );
    }
}

#[test]
fn a_vector_below_the_least_cosine_is_dropped_and_one_at_it_is_kept() {
    let query = Vector::new(vec![1.0, 0.0, 0.0, 0.0, 0.0]).unwrap();
    let mut close = Close::to(&query);
    // The second lies at 11 / 20 exactly, its length 20 (121 + 225 + 25 + 25 + 4 = 400).
    for (id, numbers) in [
        ('a', [11.0, 15.0, 5.0, 5.0, 2.01]),
        ('b', [11.0, 15.0, 5.0, 5.0, 2.0]),
        ('c', [2.0, 0.1, 0.0, 0.0, 0.0]),
        ('d', [0.0, 1.0, 0.0, 0.0, 0.0]),
    ] {
        close.compare(id, &numbers);
    }

    assert_eq!(close.ranked(), ['c', 'b']);
}
