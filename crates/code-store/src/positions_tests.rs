use super::positions::{STEP, between};

#[test]
fn new_files_stand_between_their_neighbours_and_the_others_keep_their_ids() {
    assert_eq!(between(&[]), Some(vec![]));
    assert_eq!(between(&[None, None]), Some(vec![STEP, 2 * STEP]));
    let known = [None, Some(100), None, None, Some(103), Some(104), None];
    let ids = between(&known).unwrap();
    assert!(ids.is_sorted_by(|one, next| one < next), "{ids:?}");
    assert_eq!((ids[1], ids[4], ids[5]), (100, 103, 104));
    assert_eq!((ids[2], ids[3]), (101, 102));
}

#[test]
fn files_for_which_no_id_is_left_are_not_squeezed_in() {
    assert_eq!(between(&[Some(7), None, Some(8)]), None);
    assert_eq!(between(&[Some(7), None, None, Some(9)]), None);
    assert_eq!(between(&[None, Some(1)]), None, "zero is not used");
}
