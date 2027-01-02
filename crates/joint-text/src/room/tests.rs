use super::*;
use crate::{MOST_PRESENCE, Put};

const ALICE: GuestId = GuestId(1);
const BOB: GuestId = GuestId(2);

/// Somebody who has the text open, with a text of their own.
struct Person {
    guest: GuestId,
    text: JointText,
}

impl Person {
    fn writer(&self) -> Writer {
        Writer::of(self.guest.0 * 100)
    }

    fn arrival(&self) -> Arrival {
        Arrival {
            guest: self.guest,
            person: PersonId(self.guest.0),
            writer: self.writer(),
            known: self.text.known().unwrap(),
        }
    }

    fn types(&self, at: usize, words: &str) -> Message {
        let put = Put {
            at: at..at,
            text: words.to_owned(),
        };
        Message::Change(self.text.replace(&[put]).unwrap().unwrap())
    }

    /// Reads what the room sends them.
    fn hears(&self, out: &[Out]) {
        for (to, message) in sent(out) {
            if let (true, Message::Missing(change) | Message::Change(change)) =
                (to == self.guest, message)
            {
                self.text.put_all([change.as_slice()]).unwrap();
            }
        }
    }

    fn says(&self) -> String {
        self.text.text().unwrap()
    }
}

fn sent(out: &[Out]) -> Vec<(GuestId, &Message)> {
    out.iter()
        .filter_map(|out| match out {
            Out::Send(guest, message) => Some((*guest, message)),
            Out::Kept(..) | Out::Leaves(..) | Out::People => None,
        })
        .collect()
}

fn left(out: &[Out]) -> Vec<(GuestId, Left)> {
    out.iter()
        .filter_map(|out| match out {
            Out::Leaves(guest, why) => Some((*guest, *why)),
            Out::Send(..) | Out::Kept(..) | Out::People => None,
        })
        .collect()
}

/// A room with the text `words`, in which these people are.
fn room<const N: usize>(words: &str, guests: [GuestId; N]) -> (Room, [Person; N]) {
    let mut room = Room::new(JointText::begun(words, Writer::of(7)).unwrap()).unwrap();
    let people = guests.map(|guest| {
        let state = room.text().state().unwrap();
        let writer = Writer::of(guest.0 * 100);
        let text = JointText::kept(&state, [], writer).unwrap();
        let person = Person { guest, text };
        room.arrive(person.arrival()).unwrap();
        // The first thing that they bring counts as one.
        let out = room.take(guest, Message::Missing(vec![0, 0])).unwrap();
        assert_eq!(out, [Out::Kept(guest, 1)]);
        person
    });
    (room, people)
}

#[test]
fn others_see_a_change_when_it_is_stored_and_its_author_hears_that_it_is() {
    let (mut room, [alice, bob]) = room("one", [ALICE, BOB]);
    assert_eq!(room.take(ALICE, alice.types(3, " two")).unwrap(), []);
    assert_eq!(room.take(ALICE, alice.types(7, " three")).unwrap(), []);
    assert_eq!(room.to_save().unwrap().len(), 2);
    assert_eq!(room.take(BOB, bob.types(0, "zero ")).unwrap(), []);
    assert_eq!(room.to_save(), None, "one thing is stored at a time");

    let out = room.saved().unwrap();
    bob.hears(&out);
    assert_eq!(bob.says(), "zero one two three");
    assert!(out.contains(&Out::Kept(ALICE, 3)));
    assert!(!sent(&out).iter().any(|(to, _)| *to == ALICE));

    assert_eq!(room.to_save().unwrap().len(), 1);
    alice.hears(&room.saved().unwrap());
    assert_eq!(alice.says(), bob.says());
}

#[test]
fn a_change_that_brings_nothing_new_is_counted_after_those_before_it() {
    let (mut room, [alice]) = room("one", [ALICE]);
    let typed = alice.types(3, " two");
    room.take(ALICE, typed.clone()).unwrap();
    assert_eq!(room.take(ALICE, typed.clone()).unwrap(), []);
    room.to_save().unwrap();
    assert_eq!(room.saved().unwrap(), [Out::Kept(ALICE, 3)]);
    let again = room.take(ALICE, typed).unwrap();
    assert_eq!(again, [Out::Kept(ALICE, 4)]);
}

#[test]
fn who_arrives_gets_only_what_is_stored_and_gives_what_is_missing_here() {
    let (mut room, [alice]) = room("one", [ALICE]);
    let state = room.text().state().unwrap();
    let text = JointText::kept(&state, [], Writer::of(200)).unwrap();
    let bob = Person { guest: BOB, text };
    let offline = bob.types(0, "zero ");
    room.take(ALICE, alice.types(3, " two")).unwrap();
    assert_eq!(room.arrive(bob.arrival()).unwrap(), []);
    room.to_save().unwrap();

    let out = room.saved().unwrap();
    bob.hears(&out);
    assert_eq!(bob.says(), "zero one two");
    let asks = |(to, message): &(GuestId, &Message)| {
        *to == BOB && matches!(message, Message::AskMissing(_))
    };
    assert!(sent(&out).iter().any(asks));
    let Message::Change(offline) = offline else {
        unreachable!()
    };
    room.take(BOB, Message::Missing(offline)).unwrap();
    room.to_save().unwrap();
    alice.hears(&room.saved().unwrap());
    assert_eq!(alice.says(), "zero one two");
}

#[test]
fn a_change_that_may_not_be_stored_is_forgotten_and_those_of_others_are_not() {
    let (mut room, [alice, bob]) = room("one", [ALICE, BOB]);
    let stored = JointText::kept(&room.text().state().unwrap(), [], Writer::of(8)).unwrap();
    room.take(ALICE, alice.types(3, " two")).unwrap();
    room.take(BOB, bob.types(0, "zero ")).unwrap();
    for unsaved in room.to_save().unwrap() {
        if unsaved.guest == BOB {
            stored.put_all([unsaved.change.as_slice()]).unwrap();
        }
    }
    room.take(ALICE, alice.types(0, "more ")).unwrap();
    room.take(BOB, bob.types(0, "- ")).unwrap();

    let out = room.refused(&BTreeSet::from([ALICE]), stored).unwrap();
    assert_eq!(left(&out), [(ALICE, Left::MayNotWrite)]);
    assert!(out.contains(&Out::Kept(BOB, 2)));
    assert_eq!(room.text().text().unwrap(), "- zero one");
    assert_eq!(room.to_save().unwrap().len(), 1);
}

#[test]
fn what_somebody_else_stored_reaches_everybody_once() {
    let (mut room, [alice, bob]) = room("one", [ALICE, BOB]);
    let state = room.text().state().unwrap();
    let agent = JointText::kept(&state, [], Writer::of(9)).unwrap();
    let put = Put {
        at: 3..3,
        text: " two".to_owned(),
    };
    agent.replace(&[put]).unwrap();
    let state = agent.state().unwrap();
    let out = room.catch_up([state.as_slice()]).unwrap();
    for person in [&alice, &bob] {
        person.hears(&out);
        assert_eq!(person.says(), "one two");
    }
    assert_eq!(room.catch_up([state.as_slice()]).unwrap(), []);
}

#[test]
fn whoever_sends_what_is_not_taken_leaves_and_the_others_stay() {
    let long = "a".repeat(MOST_TEXT);
    type Sends = fn(&Person, &Person) -> Message;
    let cases: [(&str, Sends, Left); 6] = [
        (
            "no change",
            |_, _| Message::Change(vec![9]),
            Left::Refused(ChangeRefused::Malformed),
        ),
        (
            "no list of what is known",
            |_, _| Message::AskMissing(vec![9]),
            Left::Malformed,
        ),
        (
            "no place in the text",
            |_, _| Message::Presence(vec![9]),
            Left::Malformed,
        ),
        (
            "what another one wrote",
            |_, bob| bob.types(0, "b"),
            Left::WriterTaken,
        ),
        (
            "what another one wrote, as missing here",
            |_, bob| match bob.types(0, "b") {
                Message::Change(change) => Message::Missing(change),
                other => other,
            },
            Left::WriterTaken,
        ),
        (
            "one byte too much",
            |alice, _| alice.types(0, "a"),
            Left::TooLong,
        ),
    ];
    for (what, sends, why) in cases {
        let (mut room, [alice, bob]) = room(&long, [ALICE, BOB]);
        let out = room.take(ALICE, sends(&alice, &bob)).unwrap();
        assert_eq!(left(&out), [(ALICE, why)], "{what}");
        assert_eq!(room.people().count(), 1, "{what}");
        assert_eq!(room.take(ALICE, Message::AskPresence).unwrap(), []);
        assert_eq!(room.text().length().unwrap(), MOST_TEXT, "{what}");
    }
}

#[test]
fn a_text_that_grew_too_long_can_be_made_shorter() {
    let (mut room, [alice]) = room(&"a".repeat(MOST_TEXT + 9), [ALICE]);
    let cut = Put {
        at: 0..20,
        text: String::new(),
    };
    let change = alice.text.replace(&[cut]).unwrap().unwrap();
    assert_eq!(room.take(ALICE, Message::Change(change)).unwrap(), []);
    assert!(room.to_save().is_some());
}

/// What only an exchange may bring of another one.
fn as_missing(message: Message) -> Message {
    match message {
        Message::Change(change) => Message::Missing(change),
        other => other,
    }
}

#[test]
fn what_somebody_wrote_who_was_never_here_comes_with_an_exchange_only() {
    let (_, [_, bob]) = room("one", [ALICE, BOB]);
    let of_bob = bob.types(3, " two");
    for (message, text) in [(as_missing(of_bob.clone()), "one two"), (of_bob, "one")] {
        let (mut room, [_]) = self::room("one", [ALICE]);
        let out = room.take(ALICE, message).unwrap();
        let is_taken = text != "one";
        assert_eq!(left(&out).is_empty(), is_taken);
        assert_eq!(room.text().text().unwrap(), text);
    }
}

#[test]
fn in_one_room_a_number_stays_the_persons_who_opened_the_text_under_it() {
    let (mut room, [_, bob]) = room("one", [ALICE, BOB]);
    room.leave(BOB);
    let forged = {
        let (_, [_, other]) = self::room("one", [ALICE, BOB]);
        as_missing(other.types(3, " forged"))
    };
    let out = room.take(ALICE, forged).unwrap();
    assert_eq!(left(&out), [(ALICE, Left::WriterTaken)]);
    let other = Arrival {
        guest: GuestId(6),
        person: PersonId(44),
        ..bob.arrival()
    };
    let out = room.arrive(other).unwrap();
    assert_eq!(left(&out), [(GuestId(6), Left::WriterTaken)]);

    let typed = as_missing(bob.types(3, " two"));
    room.arrive(bob.arrival()).unwrap();
    assert_eq!(room.take(BOB, typed).unwrap(), []);
    assert_eq!(room.text().text().unwrap(), "one two");
}

#[test]
fn nothing_is_built_upon_what_somebody_else_sent_and_is_not_stored() {
    for is_stored in [false, true] {
        let (mut room, [alice, bob]) = room("one", [ALICE, BOB]);
        let typed = alice.types(3, " two");
        room.take(ALICE, typed.clone()).unwrap();
        if is_stored {
            room.to_save().unwrap();
            room.saved().unwrap();
        }
        bob.hears(&[Out::Send(BOB, typed)]);
        let out = room.take(BOB, bob.types(7, " three")).unwrap();
        let gap = (BOB, Left::Refused(ChangeRefused::Gap));
        let expected: &[_] = if is_stored { &[] } else { &[gap] };
        assert_eq!(left(&out), expected);
    }
}

#[test]
fn whoever_asks_what_they_are_missing_gets_what_is_stored() {
    let (mut room, [alice, bob]) = room("one", [ALICE, BOB]);
    let stored = JointText::kept(&room.text().state().unwrap(), [], Writer::of(8)).unwrap();
    room.take(ALICE, alice.types(3, " two")).unwrap();
    let ask = Message::AskMissing(bob.text.known().unwrap().bytes());
    assert_eq!(room.take(BOB, ask).unwrap(), []);
    room.to_save().unwrap();
    bob.hears(&room.refused(&BTreeSet::from([ALICE]), stored).unwrap());
    assert_eq!(bob.says(), "one");
}

#[test]
fn what_two_removed_stays_removed_when_one_of_them_may_not_write() {
    let (mut room, [alice, bob]) = room("one two", [ALICE, BOB]);
    let stored = JointText::kept(&room.text().state().unwrap(), [], Writer::of(8)).unwrap();
    let [by_alice, by_bob] = [&alice, &bob].map(|person| {
        let cut = Put {
            at: 3..7,
            text: String::new(),
        };
        Message::Change(person.text.replace(&[cut]).unwrap().unwrap())
    });
    room.take(ALICE, by_alice).unwrap();
    assert_eq!(room.take(BOB, by_bob).unwrap(), [], "nothing is stored yet");
    for unsaved in room.to_save().unwrap() {
        if unsaved.guest == BOB {
            stored.put_all([unsaved.change.as_slice()]).unwrap();
        }
    }
    let out = room.refused(&BTreeSet::from([ALICE]), stored).unwrap();
    assert!(out.contains(&Out::Kept(BOB, 2)));
    assert_eq!(room.text().text().unwrap(), "one");
}

#[test]
fn whoever_arrives_comes_in_though_another_one_writes_all_the_time() {
    let (mut room, [alice]) = room("", [ALICE]);
    let state = room.text().state().unwrap();
    let text = JointText::kept(&state, [], Writer::of(200)).unwrap();
    let bob = Person { guest: BOB, text };
    room.take(ALICE, alice.types(0, "a")).unwrap();
    room.to_save().unwrap();
    room.take(ALICE, alice.types(1, "b")).unwrap();
    room.arrive(bob.arrival()).unwrap();
    for typed in ["c", "d"] {
        let at = alice.text.length().unwrap();
        room.take(ALICE, alice.types(at, typed)).unwrap();
        bob.hears(&room.saved().unwrap());
        room.to_save().unwrap();
    }
    assert_eq!(bob.says(), "ab");
    let out = room.saved().unwrap();
    bob.hears(&out);
    assert_eq!(bob.says(), "abcd", "what was held back is not lost");
    assert!(out.contains(&Out::Kept(ALICE, 5)));
}

#[test]
fn what_was_held_back_for_somebody_who_left_is_overtaken_by_nothing() {
    let (mut room, [alice]) = room("", [ALICE]);
    let state = room.text().state().unwrap();
    let text = JointText::kept(&state, [], Writer::of(200)).unwrap();
    let bob = Person { guest: BOB, text };
    room.take(ALICE, alice.types(0, "a")).unwrap();
    room.to_save().unwrap();
    room.arrive(bob.arrival()).unwrap();
    room.take(ALICE, alice.types(1, "b")).unwrap();
    room.leave(BOB);
    assert_eq!(room.take(ALICE, alice.types(2, "c")).unwrap(), []);
    assert_eq!(room.saved().unwrap(), [Out::Kept(ALICE, 2)]);
    room.to_save().unwrap();
    assert_eq!(room.saved().unwrap(), [Out::Kept(ALICE, 4)]);
    assert_eq!(room.text().text().unwrap(), "abc");
}

#[test]
fn a_change_counts_from_the_first_thing_that_somebody_brings() {
    let (mut room, [_]) = room("one", [ALICE]);
    let state = room.text().state().unwrap();
    let text = JointText::kept(&state, [], Writer::of(200)).unwrap();
    let bob = Person { guest: BOB, text };
    room.arrive(bob.arrival()).unwrap();
    assert_eq!(room.take(BOB, bob.types(3, " two")).unwrap(), []);
    assert!(room.has_stored_all());
    let known = room.text().known().unwrap();
    let all = Message::Missing(bob.text.since(&known).unwrap());
    room.take(BOB, all).unwrap();
    room.to_save().unwrap();
    assert!(room.saved().unwrap().contains(&Out::Kept(BOB, 1)));
    assert_eq!(room.text().text().unwrap(), "one two");
}

#[test]
fn too_much_that_is_not_stored_sends_its_author_away() {
    for sends in [|change| change, as_missing] {
        sent_away_after_too_much(sends);
    }
}

fn sent_away_after_too_much(sends: fn(Message) -> Message) {
    let (mut room, [alice]) = room("", [ALICE]);
    let half = "a".repeat(MOST_TEXT / 2);
    let mut out = Vec::new();
    for _ in 0..8 {
        out = room.take(ALICE, sends(alice.types(0, &half))).unwrap();
        let length = alice.text.length().unwrap();
        let cut = Put {
            at: 0..length,
            text: String::new(),
        };
        let cut = alice.text.replace(&[cut]).unwrap().unwrap();
        if out.is_empty() {
            out = room.take(ALICE, sends(Message::Change(cut))).unwrap();
        }
    }
    assert!(out.is_empty(), "nobody is there any more");
    let waiting: usize = room
        .to_save()
        .unwrap()
        .iter()
        .map(|one| one.change.len())
        .sum();
    assert!(waiting > MOST_UNSAVED && waiting < MOST_UNSAVED + MOST_TEXT);
}

#[test]
fn one_number_is_held_by_one_person_and_by_their_last_opening() {
    let (mut room, [alice]) = room("one", [ALICE]);
    let again = Arrival {
        guest: GuestId(5),
        ..alice.arrival()
    };
    let out = room.arrive(again).unwrap();
    assert_eq!(left(&out), [(ALICE, Left::Replaced)]);
    let other = Arrival {
        guest: GuestId(6),
        person: PersonId(44),
        ..alice.arrival()
    };
    let out = room.arrive(other).unwrap();
    assert_eq!(left(&out), [(GuestId(6), Left::WriterTaken)]);
    assert_eq!(
        room.people().collect::<Vec<_>>(),
        [(GuestId(5), alice.writer())]
    );
}

/// What the program of `writer` says of where they are.
fn presence(writer: Writer, clock: u32, said: &str) -> Message {
    let bytes = crate::wire::Writing::default()
        .number(1)
        .number(writer.number())
        .number(u64::from(clock))
        .piece(said.as_bytes());
    Message::Presence(bytes.bytes())
}

#[test]
fn where_somebody_is_reaches_the_others_at_once_and_ends_when_they_go() {
    let (mut room, [alice, _]) = room("one", [ALICE, BOB]);
    let here = presence(alice.writer(), 3, r#"{"cursor":1}"#);
    let out = room.take(ALICE, here.clone()).unwrap();
    assert_eq!(out, [Out::Send(BOB, here.clone())]);
    let earlier = presence(alice.writer(), 2, "{}");
    assert_eq!(room.take(ALICE, earlier).unwrap(), []);
    assert_eq!(
        room.take(BOB, Message::AskPresence).unwrap(),
        [Out::Send(BOB, here)]
    );
    let gone = presence(alice.writer(), 4, "null");
    assert_eq!(room.leave(ALICE), [Out::Send(BOB, gone), Out::People]);
}

#[test]
fn a_program_tells_of_its_own_person_only_in_words_that_others_can_read() {
    let long = format!("\"{}\"", "a".repeat(MOST_PRESENCE));
    for (writer, clock, said) in [
        (BOB.0 * 100, 1, "{}"),
        (ALICE.0 * 100, 1, "{"),
        (ALICE.0 * 100, u32::MAX, "{}"),
        (ALICE.0 * 100, 1, long.as_str()),
    ] {
        let (mut room, _) = room("one", [ALICE, BOB]);
        let out = room
            .take(ALICE, presence(Writer::of(writer), clock, said))
            .unwrap();
        assert_eq!(left(&out), [(ALICE, Left::Malformed)], "{clock} {writer}");
    }
}

#[test]
fn a_room_is_empty_when_all_are_gone_and_everything_is_stored() {
    let (mut room, [alice]) = room("one", [ALICE]);
    room.take(ALICE, alice.types(0, "a")).unwrap();
    room.leave(ALICE);
    assert!(!room.is_empty());
    room.to_save().unwrap();
    assert!(!room.is_empty());
    room.saved().unwrap();
    assert!(room.is_empty());
}

#[test]
fn a_part_of_the_longest_text_is_replaced_by_one_that_is_no_longer() {
    let long = "x".repeat(MOST_TEXT);
    for (with, is_taken) in [("yyy", true), ("y", true), ("yyyy", false)] {
        let (mut room, [alice]) = room(&long, [ALICE]);
        let put = Put {
            at: 5..8,
            text: with.to_owned(),
        };
        let change = alice.text.replace(&[put]).unwrap().unwrap();
        let out = room.take(ALICE, Message::Change(change)).unwrap();
        let why: &[(GuestId, Left)] = if is_taken {
            &[]
        } else {
            &[(ALICE, Left::TooLong)]
        };
        assert_eq!(left(&out), why, "{with}");
        let length = MOST_TEXT - 3 + with.len();
        let length = if is_taken { length } else { MOST_TEXT };
        assert_eq!(room.text().length().unwrap(), length, "{with}");
    }
}
