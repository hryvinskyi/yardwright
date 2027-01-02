use yrs::types::Attrs;
use yrs::{Array, Doc, GetString, Map, MapPrelim, ReadTxn, StateVector, Text, Transact, WriteTxn};

use super::*;
use crate::{JointText, Put, Writer};

/// The bytes of a change, put together by hand.
#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn numbers(mut self, numbers: impl IntoIterator<Item = u64>) -> Self {
        for mut number in numbers {
            if number == AFTER {
                self.0.push(block::STRING | block::LEFT);
                continue;
            }
            while number > 0x7f {
                self.0.push(u8::try_from(number & 0x7f).unwrap() | 0x80);
                number >>= 7;
            }
            self.0.push(u8::try_from(number).unwrap());
        }
        self
    }

    fn text(self, text: &str) -> Self {
        let mut longer = self.numbers([text.len() as u64]);
        longer.0.extend(text.as_bytes());
        longer
    }
}

const STRING: u64 = block::STRING as u64;
const DELETED: u64 = block::DELETED as u64;
/// A piece of text that stands after another one, as [`Bytes::numbers`] writes it: one byte, not a number.
const AFTER: u64 = u64::MAX;

/// A change in which the writer 7 begins the text with `words`.
fn begins(words: &str) -> Bytes {
    Bytes::default()
        .numbers([1, 1, 7, 0, STRING, 1])
        .text(NAME)
        .text(words)
}

fn read(bytes: Bytes) -> Result<usize, ChangeRefused> {
    TextChange::read(bytes.0, &Known::default()).map(|change| change.inserted())
}

#[test]
fn a_change_of_plain_text_is_taken_and_its_words_are_counted_in_bytes() {
    assert_eq!(read(begins("Привіт 👋").numbers([0])), Ok(17));
}

#[test]
fn what_is_no_change_of_plain_text_is_refused() {
    let malformed = [
        ("nothing", Bytes::default()),
        ("more at the end", begins("a").numbers([0, 0])),
        ("the end too early", begins("a")),
        (
            "more writers than bytes",
            Bytes::default().numbers([1 << 40]),
        ),
        (
            "more blocks than bytes",
            Bytes::default().numbers([1, 1 << 31, 7, 0, 0]),
        ),
        (
            "a writer that no script can count",
            Bytes(vec![
                1, 1, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x7f, 0,
            ]),
        ),
        ("no words", begins("").numbers([0])),
        (
            "a writer twice",
            Bytes::default()
                .numbers([2, 1, 7, 0, STRING, 1])
                .text(NAME)
                .text("a")
                .numbers([1, 7, 0, STRING, 1])
                .text(NAME)
                .text("b")
                .numbers([0]),
        ),
        (
            "more written than a place can say",
            Bytes::default()
                .numbers([1, 1, 7, 0, DELETED, 1])
                .text(NAME)
                .numbers([u64::from(u32::MAX), 0]),
        ),
        (
            "more removed than a place can say",
            begins("a").numbers([1, 7, 1, 1, u64::from(u32::MAX)]),
        ),
        ("nothing removed", begins("a").numbers([1, 7, 1, 0, 0])),
        (
            "a writer twice in what is removed",
            begins("ab").numbers([2, 7, 1, 0, 1, 7, 1, 1, 1]),
        ),
    ];
    for (what, bytes) in malformed {
        assert_eq!(read(bytes), Err(ChangeRefused::Malformed), "{what}");
    }
    let other_text = Bytes::default()
        .numbers([1, 1, 7, 0, STRING, 1])
        .text("title")
        .text("a")
        .numbers([0]);
    let in_a_block = Bytes::default()
        .numbers([1, 1, 7, 0, STRING, 0, 7, 0])
        .text("a")
        .numbers([0]);
    for bytes in [other_text, in_a_block, begins("a\r\nb").numbers([0])] {
        assert_eq!(read(bytes), Err(ChangeRefused::NotText));
    }
}

#[test]
fn a_change_that_stands_on_a_missing_one_is_refused() {
    let gaps = [
        (
            "its writer wrote more before",
            Bytes::default()
                .numbers([1, 1, 7, 3, STRING, 1])
                .text(NAME)
                .text("a")
                .numbers([0]),
        ),
        (
            "it stands after words that are not there",
            Bytes::default()
                .numbers([1, 1, 7, 0, AFTER, 8, 0])
                .text("a")
                .numbers([0]),
        ),
        (
            "it stands after itself",
            Bytes::default()
                .numbers([1, 1, 7, 0, AFTER, 7, 0])
                .text("a")
                .numbers([0]),
        ),
        (
            "two stand after each other",
            Bytes::default()
                .numbers([2, 1, 7, 0, AFTER, 8, 0])
                .text("a")
                .numbers([1, 8, 0, AFTER, 7, 0])
                .text("b")
                .numbers([0]),
        ),
        (
            "it removes words that are not there",
            begins("a").numbers([1, 7, 1, 0, 2]),
        ),
        (
            "it leaves a part out",
            Bytes::default().numbers([1, 1, 7, 0, u64::from(block::SKIPPED), 2, 0]),
        ),
    ];
    for (what, bytes) in gaps {
        assert_eq!(read(bytes), Err(ChangeRefused::Gap), "{what}");
    }
}

#[test]
fn what_yjs_can_hold_beside_plain_text_is_refused() {
    type Change = fn(&Doc);
    let changes: [(&str, Change); 5] = [
        ("words in bold", |doc| {
            let text = doc.get_or_insert_text(NAME);
            let bold = Attrs::from([("b".into(), true.into())]);
            text.insert_with_attributes(&mut doc.transact_mut(), 0, "a", bold);
        }),
        ("a picture", |doc| {
            let text = doc.get_or_insert_text(NAME);
            text.insert_embed(&mut doc.transact_mut(), 0, vec![1_u8]);
        }),
        ("a list", |doc| {
            let list = doc.get_or_insert_array(NAME);
            list.push_back(&mut doc.transact_mut(), 1);
        }),
        ("a value under a key", |doc| {
            let map = doc.get_or_insert_map(NAME);
            map.insert(&mut doc.transact_mut(), "key", "a");
        }),
        ("a map in a list", |doc| {
            let mut txn = doc.transact_mut();
            let list = txn.get_or_insert_array(NAME);
            list.push_back(&mut txn, MapPrelim::from([("key", 1)]));
        }),
    ];
    for (what, change) in changes {
        let doc = Doc::new();
        change(&doc);
        let bytes = doc
            .transact()
            .encode_state_as_update_v1(&StateVector::default());
        let read = TextChange::read(bytes, &Known::default());
        assert_eq!(read, Err(ChangeRefused::NotText), "{what}");
    }
}

/// People who change one text at the same time, each in a document of their own.
struct Crowd {
    here: JointText,
    people: Vec<Doc>,
    chance: fastrand::Rng,
}

impl Crowd {
    fn new(seed: u64) -> Self {
        let mut chance = fastrand::Rng::with_seed(seed);
        let here = JointText::begun("Привіт 👋 усім\n", Writer::of(chance.u64(..))).unwrap();
        let people = (0..3)
            .map(|_| Doc::with_client_id(Writer::of(chance.u64(..)).number()))
            .collect();
        Self {
            here,
            people,
            chance,
        }
    }

    /// Somebody types or removes, half of the time without having seen what the others did; answers what they
    /// send.
    fn change(&mut self) -> Vec<u8> {
        let person = self.chance.usize(..self.people.len());
        let doc = &self.people[person];
        let text = doc.get_or_insert_text(NAME);
        if self.chance.bool() {
            let mine = Known::read(&yrs::updates::encoder::Encode::encode_v1(
                &doc.transact().state_vector(),
            ));
            let news = self.here.since(&mine.unwrap()).unwrap();
            let news = yrs::updates::decoder::Decode::decode_v1(&news).unwrap();
            doc.transact_mut().apply_update(news).unwrap();
        }
        let mut txn = doc.transact_mut();
        let words = text.get_string(&txn);
        let places: Vec<usize> = (0..=words.len())
            .filter(|at| words.is_char_boundary(*at))
            .collect();
        let mut place = || places[self.chance.usize(..places.len())];
        let (one, other) = (place(), place());
        let (begins, ends) = (one.min(other), one.max(other));
        let ends = if ends - begins > 12 { begins } else { ends };
        let at = u32::try_from(begins).unwrap();
        text.remove_range(&mut txn, at, u32::try_from(ends - begins).unwrap());
        let word = ["a", "слово ", "👋", "\n\n", ""][self.chance.usize(..5)];
        text.insert(&mut txn, at, word);
        txn.encode_update_v1()
    }
}

#[test]
fn everything_that_people_type_is_taken_and_all_come_to_the_same_text() {
    for seed in 0..40 {
        let mut crowd = Crowd::new(seed);
        for _ in 0..80 {
            let sent = crowd.change();
            let change = TextChange::read(sent, &crowd.here.known().unwrap()).unwrap();
            crowd.here.put(&change).unwrap();
        }
        let state = crowd.here.state().unwrap();
        TextChange::read(state.clone(), &Known::default()).unwrap();
        for doc in &crowd.people {
            let all = yrs::updates::decoder::Decode::decode_v1(&state).unwrap();
            doc.transact_mut().apply_update(all).unwrap();
            let text = doc.get_or_insert_text(NAME);
            assert_eq!(
                text.get_string(&doc.transact()),
                crowd.here.text().unwrap(),
                "{seed}"
            );
        }
    }
}

#[test]
fn bytes_that_were_spoiled_on_the_way_are_refused_or_are_a_change_like_any_other() {
    for seed in 0..200 {
        let mut crowd = Crowd::new(seed);
        for _ in 0..20 {
            let mut sent = crowd.change();
            let known = crowd.here.known().unwrap();
            let change = TextChange::read(sent.clone(), &known).unwrap();
            for _ in 0..8 {
                let at = crowd.chance.usize(..sent.len());
                let was = std::mem::replace(&mut sent[at], crowd.chance.u8(..));
                if let Ok(spoiled) = TextChange::read(sent.clone(), &known) {
                    let state = crowd.here.state().unwrap();
                    let copy = JointText::kept(&state, [], Writer::of(1)).unwrap();
                    assert!(copy.put(&spoiled).is_ok(), "{seed}: {sent:?}");
                }
                sent[at] = was;
            }
            crowd.here.put(&change).unwrap();
        }
    }
}

#[test]
fn a_change_of_many_who_wait_for_each_other_is_read_in_time() {
    // Each of the writers stands after the next one, so they can be followed from the last one only.
    const WRITERS: u64 = 60_000;
    let mut bytes = Bytes::default().numbers([WRITERS]);
    for writer in 1..WRITERS {
        bytes = bytes
            .numbers([1, writer, 0, AFTER, writer + 1, 0])
            .text("a");
    }
    bytes = bytes
        .numbers([1, WRITERS, 0, STRING, 1])
        .text(NAME)
        .text("a")
        .numbers([0]);
    let began = std::time::Instant::now();
    assert_eq!(read(bytes), Ok(60_000));
    assert!(began.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn only_what_is_new_in_a_change_counts() {
    let here = JointText::begun("one two", Writer::of(1)).unwrap();
    let there = JointText::kept(&here.state().unwrap(), [], Writer::of(2)).unwrap();
    there
        .replace(&[Put {
            at: 3..3,
            text: " and".to_owned(),
        }])
        .unwrap();
    let change = TextChange::read(there.state().unwrap(), &here.known().unwrap()).unwrap();
    assert_eq!(change.inserted(), 4);
    assert_eq!(change.writers(), &BTreeSet::from([Writer::of(2)]));
}
