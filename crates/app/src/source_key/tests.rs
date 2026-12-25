use super::*;

#[test]
fn a_key_is_one_to_two_hundred_characters_of_one_line_with_nothing_around_it() {
    let longest = "k".repeat(SourceKey::LONGEST);
    for (text, valid) in [
        ("row-17", true),
        (longest.as_str(), true),
        (&"k".repeat(SourceKey::LONGEST + 1), false),
        ("", false),
        (" row-17", false),
        ("row\n17", false),
    ] {
        assert_eq!(SourceKey::parse(text).is_ok(), valid, "{text:?}");
    }
}

#[test]
fn a_key_tells_what_a_member_sent_from_what_a_script_or_the_tracker_wrote() {
    let longest = SendingKey::parse(&"a".repeat(64)).unwrap();
    let last = u64::MAX;
    let sent = SourceKey::of_sending(MemberId(last), ItemId(last), &longest);
    let new = SourceKey::of_new_item(MemberId(last), &longest);
    assert_ne!(sent, new);
    for (key, origin) in [
        (sent, NoteOrigin::ByHand),
        (new, NoteOrigin::ByHand),
        (SourceKey::of_tracker_comment(7), NoteOrigin::FromTracker),
        (
            SourceKey::of_board_value(ItemId(7), "module"),
            NoteOrigin::FromTracker,
        ),
        (SourceKey("row-17".to_owned()), NoteOrigin::ByKey),
    ] {
        assert_eq!(key.origin(), origin, "{key}");
        assert_eq!(SourceKey::parse(key.as_str()), Ok(key.clone()), "{key}");
    }
}
