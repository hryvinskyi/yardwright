use super::{Fate, Packed, Place, Unreadable, compared};

const MOST: usize = 1 << 20;

/// Numbers that look drawn at random and are the same on every run.
struct Drawn(u64);

impl Drawn {
    fn next(&mut self, below: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % below
    }
}

#[test]
fn an_earlier_text_comes_back_from_the_later_one() {
    let long = "a line of words\n".repeat(500);
    for (earlier, later) in [
        ("", ""),
        ("", "one\ntwo\n"),
        ("one\ntwo\n", ""),
        ("one\ntwo\n", "one\ntwo\n"),
        ("one\ntwo\nthree\n", "one\n2\nthree\n"),
        ("one\ntwo", "one\ntwo\n"),
        ("one\r\ntwo\r\n", "one\ntwo\n"),
        ("same\nsame\nsame\n", "same\nsame\n"),
        ("ключ — 值 🙂\nдва\n", "ключ — 值\nдва\n"),
        ("nothing\nin common\n", &long),
        (&long, "nothing\nin common\n"),
    ] {
        let packed = Packed::from_bytes(Packed::earlier(earlier, later).into_bytes());
        assert_eq!(
            packed.unpacked(Some(later), MOST).as_deref(),
            Ok(earlier),
            "{later:?}"
        );
        let whole = Packed::whole(earlier);
        assert!(whole.is_whole());
        assert_eq!(whole.unpacked(None, MOST).as_deref(), Ok(earlier));
    }
}

#[test]
fn every_text_of_a_long_history_comes_back() {
    let mut drawn = Drawn(7);
    let mut texts = vec![vec!["first\n".to_owned()]];
    for version in 0..300 {
        let mut lines = texts.last().unwrap().clone();
        for change in 0..=drawn.next(3) {
            let at = drawn.next(lines.len() + 1);
            if drawn.next(3) == 0 && at < lines.len() {
                lines.remove(at);
            } else {
                let name = ["again", "яблуко", "x"][drawn.next(3)];
                lines.insert(at, format!("{name} {}\n", (version + change) % 40));
            }
        }
        texts.push(lines);
    }
    let texts: Vec<_> = texts.iter().map(|lines| lines.concat()).collect();
    let mut later = texts.last().unwrap().clone();
    for text in texts.iter().rev().skip(1) {
        let packed = Packed::earlier(text, &later);
        later = packed.unpacked(Some(&later), MOST).unwrap();
        assert_eq!(&later, text);
    }
}

#[test]
fn a_small_change_of_a_long_text_takes_few_bytes_and_another_text_no_more_than_itself() {
    let lines: Vec<_> = (0..5000)
        .map(|number| format!("line {number} says {}\n", number * 7919))
        .collect();
    let later = lines.concat();
    let mut changed = lines.clone();
    changed[2500] = "what stood here before\n".to_owned();
    assert!(
        Packed::earlier(&changed.concat(), &later)
            .into_bytes()
            .len()
            < 60
    );

    let other = lines.concat().replace("line", "row");
    let packed = Packed::earlier(&other, &later);
    assert!(packed.into_bytes().len() <= Packed::whole(&other).into_bytes().len());
}

#[test]
fn a_difference_is_not_read_without_the_later_text_or_with_one_that_is_too_short() {
    let later = "one\ntwo\nthree\nfour\n".repeat(20);
    let packed = Packed::earlier(&later.replacen("three\n", "3\n", 19), &later);
    assert!(!packed.is_whole());
    assert_eq!(packed.unpacked(None, MOST), Err(Unreadable::NoLaterText));
    assert_eq!(
        packed.unpacked(Some("one\n"), MOST),
        Err(Unreadable::Damaged)
    );
}

#[test]
fn a_text_longer_than_allowed_is_not_unpacked() {
    let text = "a\n".repeat(600);
    let later = format!("{text}b\n");
    for packed in [Packed::whole(&text), Packed::earlier(&text, &later)] {
        assert_eq!(packed.unpacked(Some(&later), 1200).as_deref(), Ok(&*text));
        assert_eq!(
            packed.unpacked(Some(&later), 1199),
            Err(Unreadable::TooLong)
        );
    }
}

#[test]
fn damaged_bytes_are_told_and_end_nothing() {
    let later = "one\ntwo\nthree\n".repeat(30);
    let earlier = later.replacen("two\n", "2, or ключ\n", 7);
    let mut drawn = Drawn(3);
    let kept = [Packed::whole(&earlier), Packed::earlier(&earlier, &later)];
    for packed in kept.map(Packed::into_bytes) {
        for length in 0..packed.len() {
            let _ = Packed::from_bytes(packed[..length].to_vec()).unpacked(Some(&later), MOST);
        }
        for _ in 0..3000 {
            let mut broken = packed.clone();
            let at = drawn.next(broken.len());
            broken[at] = u8::try_from(drawn.next(256)).unwrap();
            if let Ok(text) = Packed::from_bytes(broken).unpacked(Some(&later), MOST) {
                assert!(text.len() <= MOST);
            }
        }
    }
    assert_eq!(
        Packed::from_bytes(Vec::new()).unpacked(None, MOST),
        Err(Unreadable::Damaged)
    );
    assert_eq!(
        Packed::from_bytes(vec![9, 1]).unpacked(None, MOST),
        Err(Unreadable::Damaged)
    );
}

#[test]
fn a_person_is_shown_each_place_that_changed_with_the_lines_around_it_and_where_it_is() {
    let earlier = "a\nb\nc\nd\ne\nf\ng\nh\n";
    let later = "a\nb\nC\nd\ne\nf\ng\nh\ni";
    assert_eq!(
        compared(earlier, later, 1),
        [
            Place {
                earlier: 2,
                later: 2,
                lines: vec![
                    (Fate::Kept, "b"),
                    (Fate::Removed, "c"),
                    (Fate::Added, "C"),
                    (Fate::Kept, "d"),
                ],
            },
            Place {
                earlier: 8,
                later: 8,
                lines: vec![(Fate::Kept, "h"), (Fate::Added, "i")],
            },
        ]
    );
    assert_eq!(compared(earlier, earlier, 1), []);
}
