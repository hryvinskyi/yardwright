use super::*;

#[test]
fn an_extension_with_less_than_a_second_left_is_not_told_that_it_has_none() {
    let told = [0, 1, 1_000, 1_001].map(|left| whole_seconds(Duration::from_millis(left)));
    assert_eq!(told, [0, 1, 1, 2]);
}
