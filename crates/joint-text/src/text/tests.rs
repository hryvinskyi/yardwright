use super::*;
use crate::Known;

fn put(at: Range<usize>, text: &str) -> Put {
    Put {
        at,
        text: text.to_owned(),
    }
}

fn begun(text: &str) -> JointText {
    JointText::begun(text, Writer::of(1)).unwrap()
}

fn copy(of: &JointText, writer: u64) -> JointText {
    JointText::kept(&of.state().unwrap(), [], Writer::of(writer)).unwrap()
}

#[test]
fn pieces_are_replaced_by_their_places_in_bytes() {
    let joint = begun("Привіт, світе 👋!");
    let length = joint.length().unwrap();
    joint
        .replace(&[put(0..12, "Вітаю"), put(length - 1..length, "?")])
        .unwrap();
    assert_eq!(joint.text().unwrap(), "Вітаю, світе 👋?");
    assert_eq!(joint.length().unwrap(), joint.text().unwrap().len());
}

#[test]
fn a_state_and_what_came_after_it_give_the_text_back() {
    let joint = begun("one\n");
    let state = joint.state().unwrap();
    let after = [
        joint.replace(&[put(4..4, "two\n")]).unwrap().unwrap(),
        joint.replace(&[put(0..3, "ONE")]).unwrap().unwrap(),
    ];
    let after = after.iter().map(Vec::as_slice);
    let back = JointText::kept(&state, after, Writer::of(2)).unwrap();
    assert_eq!(back.text().unwrap(), "ONE\ntwo\n");
}

#[test]
fn two_who_change_one_line_at_the_same_time_lose_nothing() {
    let (alice, bob) = {
        let joint = begun("red green");
        (copy(&joint, 2), copy(&joint, 3))
    };
    let of_alice = alice.replace(&[put(0..3, "blue")]).unwrap().unwrap();
    let of_bob = bob.replace(&[put(9..9, " white")]).unwrap().unwrap();
    alice.put_all([of_bob.as_slice()]).unwrap();
    bob.put_all([of_alice.as_slice()]).unwrap();
    assert_eq!(alice.text().unwrap(), "blue green white");
    assert_eq!(bob.text().unwrap(), alice.text().unwrap());
}

#[test]
fn what_is_there_already_is_told_as_nothing_new() {
    let here = begun("one");
    let there = copy(&here, 2);
    let typed = there.replace(&[put(3..3, " two")]).unwrap().unwrap();
    let removed = there.replace(&[put(0..3, "")]).unwrap().unwrap();
    for change in [&typed, &removed] {
        assert!(here.put_all([change.as_slice()]).unwrap().is_some());
        assert_eq!(here.put_all([change.as_slice()]).unwrap(), None);
    }
}

#[test]
fn somebody_who_was_away_gets_what_they_miss() {
    let here = begun("one");
    let there = copy(&here, 2);
    here.replace(&[put(3..3, " two")]).unwrap();
    let known = Known::read(&there.known().unwrap().bytes()).unwrap();
    there
        .put_all([here.since(&known).unwrap().as_slice()])
        .unwrap();
    assert_eq!(there.text().unwrap(), "one two");
}

#[test]
fn words_that_were_removed_are_in_no_state() {
    let joint = begun("a secret word");
    joint.replace(&[put(2..9, "")]).unwrap();
    let state = joint.state().unwrap();
    assert!(!state.windows(6).any(|piece| piece == b"secret"));
}

#[test]
fn damage_is_an_answer_and_not_the_end_of_the_program() {
    let joint = begun("one");
    assert_eq!(joint.replace(&[put(2..9, "")]), Err(Damaged));
    let typed = copy(&joint, 2);
    typed.replace(&[put(3..3, " two")]).unwrap();
    let on_it = typed.replace(&[put(7..7, " three")]).unwrap().unwrap();
    for bytes in [&[1, 2, 3][..], &on_it] {
        assert!(JointText::kept(bytes, [], Writer::of(3)).is_err());
    }
    for bytes in [&[1, 1][..], &[1, 1, 1, 1], &[0xff, 0xff, 0xff, 0x7f, 1, 1]] {
        assert_eq!(Known::read(bytes), Err(Damaged));
    }
}

#[test]
fn it_is_told_who_knows_all_that_another_knows() {
    let here = begun("one");
    let first = here.known().unwrap();
    let there = JointText::kept(&here.state().unwrap(), [], Writer::of(2)).unwrap();
    there.replace(&[put(3..3, " two")]).unwrap();
    let second = there.known().unwrap();

    assert!(second.covers(&first) && first.covers(&first));
    assert!(!first.covers(&second));
    assert!(second.has(Writer::of(2)) && !first.has(Writer::of(2)));
}
