use super::*;

#[test]
fn the_middle_and_the_upper_end_are_values_of_the_nearest_rank() {
    assert_eq!(Spread::<u32>::of(Vec::new()), None);
    for (values, p50, p95, largest) in [
        (vec![7], 7, 7, 7),
        (vec![9, 4], 4, 9, 9),
        ((1..=20).rev().collect(), 10, 19, 20),
    ] {
        let count = values.len();
        let spread = Spread::of(values);
        assert_eq!(
            spread,
            Some(Spread {
                p50,
                p95,
                largest,
                values: count
            })
        );
    }
}
