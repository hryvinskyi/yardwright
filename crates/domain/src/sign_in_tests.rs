use super::*;

const START: OffsetDateTime = OffsetDateTime::UNIX_EPOCH;

fn after(minutes: i64, seconds: i64) -> OffsetDateTime {
    START + Duration::minutes(minutes) + Duration::seconds(seconds)
}

/// The minutes at which letters went, the minute and second at which another is asked for, whether it
/// goes, and why.
type Asked = (&'static [i64], (i64, i64), bool, &'static str);

/// The pace of a mailbox that got a letter at each of these minutes.
fn written_at(minutes: &[i64]) -> MailPace {
    let mut pace = MailPace::default();
    for minute in minutes {
        pace.count(after(*minute, 0));
    }
    pace
}

#[test]
fn letters_to_one_mailbox_keep_their_distance() {
    let cases: &[Asked] = &[
        (&[], (0, 0), true, "the first letter"),
        (&[0], (0, 59), false, "the second within a minute"),
        (&[0], (1, 0), true, "the second after a minute"),
        (&[0, 1, 2, 3], (4, 0), true, "the fifth of an hour"),
        (
            &[0, 1, 2, 3, 4],
            (18, 59),
            false,
            "the sixth while the last link works",
        ),
        (
            &[0, 1, 2, 3, 4],
            (19, 0),
            true,
            "the sixth once the last link ended",
        ),
        (&[0, 50, 51, 52, 53], (54, 0), false, "five within the hour"),
        (
            &[0, 50, 51, 52, 53],
            (60, 0),
            true,
            "the first of the five is an hour old",
        ),
    ];
    for (written, (minutes, seconds), allowed, why) in cases {
        let now = after(*minutes, *seconds);
        assert_eq!(written_at(written).allows(now), *allowed, "{why}");
    }
}

#[test]
fn a_mailbox_is_forgotten_once_its_last_letter_is_an_hour_old() {
    let pace = written_at(&[0, 5]);
    assert!(!pace.is_over(after(64, 59)));
    assert!(pace.is_over(after(65, 0)));
}

#[test]
fn a_person_is_just_signed_in_for_a_quarter_of_an_hour() {
    assert!(is_recent(START, after(14, 59)));
    assert!(!is_recent(START, after(15, 0)));
}
