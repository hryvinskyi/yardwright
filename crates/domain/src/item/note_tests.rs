use super::*;
use crate::testing::{ALICE, BOB};

#[test]
fn a_note_is_1_to_2000_characters() {
    assert!(NoteText::parse(&"n".repeat(2000)).is_ok());
    assert!(NoteText::parse("first\nsecond").is_ok());
    for text in ["n".repeat(2001), String::new(), "  ".to_owned()] {
        assert_eq!(
            NoteText::parse(&text).unwrap_err().code(),
            "invalid_note",
            "{} characters",
            text.len()
        );
    }
}

/// Alice's note, written by hand and kept in the project.
fn note() -> Note {
    Note {
        id: NoteId(9),
        item: ItemId(4),
        text: said("Totals are off by a cent."),
        by: ALICE,
        at: OffsetDateTime::UNIX_EPOCH,
        edited_at: None,
        publish: false,
        tracker_author: None,
    }
}

fn said(text: &str) -> NoteText {
    NoteText::parse(text).unwrap()
}

fn later() -> OffsetDateTime {
    OffsetDateTime::UNIX_EPOCH + time::Duration::minutes(5)
}

fn authored() -> AuthoredNote {
    AuthoredNote {
        item: ItemId(4),
        note: NoteId(9),
        by: ALICE,
    }
}

#[test]
fn an_author_changes_and_deletes_a_note_written_by_hand() {
    let mut note = note();
    assert!(note.may_change(ALICE, NoteOrigin::ByHand));
    assert_eq!(
        note.remove(ALICE, NoteOrigin::ByHand),
        Ok(EventKind::NoteRemoved(authored()))
    );
    let changed = note.change(
        ALICE,
        NoteOrigin::ByHand,
        None,
        said("Off by two."),
        later(),
    );
    assert_eq!(changed, Ok(Some(EventKind::NoteChanged(authored()))));
    assert_eq!(note.text, said("Off by two."));
    assert_eq!(note.edited_at, Some(later()));
    assert_eq!(note.at, OffsetDateTime::UNIX_EPOCH);
}

#[test]
fn a_note_of_another_member_and_one_that_others_read_elsewhere_stay_as_they_are() {
    let published = Note {
        publish: true,
        ..note()
    };
    let cases = [
        (
            "another's",
            note(),
            BOB,
            NoteOrigin::ByHand,
            NoteRefused::NotYours,
        ),
        (
            "posted on the issue",
            published,
            ALICE,
            NoteOrigin::ByHand,
            StaysBecause::Published.into(),
        ),
        (
            "read from the tracker",
            note(),
            ALICE,
            NoteOrigin::FromTracker,
            StaysBecause::FromTracker.into(),
        ),
        (
            "recorded by a program",
            note(),
            ALICE,
            NoteOrigin::ByKey,
            StaysBecause::Recorded.into(),
        ),
    ];
    for (case, mut note, by, origin, refused) in cases {
        let before = note.clone();
        assert!(!note.may_change(by, origin), "{case}");
        assert_eq!(note.remove(by, origin), Err(refused), "{case}");
        let changed = note.change(by, origin, None, said("Off by two."), later());
        assert_eq!(changed, Err(refused), "{case}");
        assert_eq!(note, before, "{case}");
    }
}

#[test]
fn a_change_made_from_a_text_the_note_no_longer_says_is_refused_unless_it_says_the_new_one() {
    let read = said("Totals are off by a cent.");
    let mut changed = Note {
        text: said("Off by two."),
        ..note()
    };
    let before = changed.clone();
    let mut change = |text: &str| {
        let text = said(text);
        changed.change(ALICE, NoteOrigin::ByHand, Some(&read), text, later())
    };
    assert_eq!(change("Off by three."), Err(NoteRefused::EditedMeanwhile));
    assert_eq!(change("Off by two."), Ok(None));
    assert_eq!(changed, before);

    let mut unchanged = note();
    let made = unchanged.change(
        ALICE,
        NoteOrigin::ByHand,
        Some(&read),
        said("Off."),
        later(),
    );
    assert!(matches!(made, Ok(Some(_))), "{made:?}");
}
