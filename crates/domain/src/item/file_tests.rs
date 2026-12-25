use super::*;
use crate::item::NoteText;
use crate::testing::{ALICE, BOB, CAROL};

/// A file bob sent.
fn bobs(place: FilePlace) -> AttachedFile {
    AttachedFile {
        id: FileId(21),
        item: ItemId(4),
        place,
        name: FileName::parse("totals.png").unwrap(),
        kind: FileKind::Png,
        size: 640,
        by: BOB,
        at: OffsetDateTime::UNIX_EPOCH,
    }
}

#[test]
fn a_file_name_is_one_visible_name_and_never_a_path() {
    let longest = "я".repeat(100);
    let kept = [
        "totals.png",
        "звіт за березень.pdf",
        ".env.example",
        "a..b",
        &longest,
    ];
    for name in kept {
        assert_eq!(FileName::parse(name).unwrap().as_str(), name);
    }
    assert_eq!(FileName::parse("  log.txt\n").unwrap().as_str(), "log.txt");
    let too_long = format!("{longest}a");
    let refused = [
        "",
        "  ",
        ".",
        "..",
        "../log.txt",
        "logs\\log.txt",
        "log\u{0}.txt",
        "gpj.\u{202e}exe",
        "log\u{2028}.txt",
        &too_long,
    ];
    for name in refused {
        assert_eq!(FileName::parse(name), Err(ItemError::FileName), "{name:?}");
    }
}

#[test]
fn the_key_of_a_sending_is_1_to_64_lowercase_letters_digits_or_dashes() {
    assert!(SendingKey::parse(&"a1-".repeat(21)).is_ok());
    let spelled = SendingKey::from_bytes([0xa1; 32]);
    assert_eq!(SendingKey::parse(&"a1".repeat(32)), Ok(spelled));
    for key in ["", "A1", "a b", &"a".repeat(65)] {
        assert_eq!(
            SendingKey::parse(key),
            Err(ItemError::SendingKey),
            "{key:?}"
        );
    }
}

#[test]
fn a_file_is_what_its_content_says_it_is() {
    let cases: [(&str, &[u8], FileKind); 13] = [
        ("png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", FileKind::Png),
        ("jpeg", b"\xff\xd8\xff\xe0\0\x10JFIF", FileKind::Jpeg),
        ("an older gif", b"GIF87a\x01\0\x01\0", FileKind::Gif),
        ("gif", b"GIF89a\x01\0\x01\0", FileKind::Gif),
        ("webp", b"RIFF\x24\0\0\0WEBPVP8 ", FileKind::Webp),
        (
            "sound in the same container",
            b"RIFF\x24\0\0\0WAVEfmt ",
            FileKind::Other,
        ),
        ("a cut signature", b"\x89PNG\r\n", FileKind::Other),
        (
            "a page",
            b"<!doctype html><script>alert(1)</script>",
            FileKind::Text,
        ),
        ("a drawing", b"<svg onload=\"alert(1)\"/>", FileKind::Text),
        (
            "a text that names a format",
            b"GIF is a format",
            FileKind::Text,
        ),
        ("text beyond ASCII", "Звіт".as_bytes(), FileKind::Text),
        ("text with a NUL", b"a\0b", FileKind::Other),
        ("no UTF-8", b"\xc3\x28", FileKind::Other),
    ];
    for (case, content, kind) in cases {
        assert_eq!(FileKind::of(content), kind, "{case}");
    }
}

#[test]
fn only_pictures_are_served_as_something_a_browser_shows() {
    let served: Vec<(&str, &str, bool)> = FileKind::ALL
        .into_iter()
        .map(|kind| (kind.as_str(), kind.media_type(), kind.is_picture()))
        .collect();
    assert_eq!(
        served,
        [
            ("png", "image/png", true),
            ("jpeg", "image/jpeg", true),
            ("gif", "image/gif", true),
            ("webp", "image/webp", true),
            ("text", "text/plain; charset=utf-8", false),
            ("other", "application/octet-stream", false),
        ]
    );
    for kind in FileKind::ALL {
        assert_eq!(FileKind::parse(kind.as_str()), Ok(kind));
        assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str());
    }
    assert_eq!(FileKind::parse("svg"), Err(ItemError::FileKind));
}

#[test]
fn a_file_is_removed_by_whoever_attached_it_or_an_admin_and_a_draft_by_its_author() {
    let told_of = |by| {
        Ok(Some(EventKind::FileRemoved(HandledFile {
            item: ItemId(4),
            file: FileId(21),
            by,
            name: FileName::parse("totals.png").unwrap(),
        })))
    };
    let on_note = FilePlace::Note(NoteId(9));
    let cases = [
        ("bob, his own", FilePlace::Item, BOB, false, told_of(BOB)),
        ("bob, his own of a note", on_note, BOB, false, told_of(BOB)),
        ("an admin", FilePlace::Item, ALICE, true, told_of(ALICE)),
        ("an admin, of a note", on_note, ALICE, true, told_of(ALICE)),
        (
            "carol",
            FilePlace::Item,
            CAROL,
            false,
            Err(FileRefused::NotYours),
        ),
        ("bob, his draft", FilePlace::Draft, BOB, false, Ok(None)),
        (
            "an admin, a draft",
            FilePlace::Draft,
            ALICE,
            true,
            Err(FileRefused::NotYours),
        ),
    ];
    for (case, place, by, is_admin, expected) in cases {
        let file = bobs(place);
        assert_eq!(file.may_remove(by, is_admin), expected.is_ok(), "{case}");
        assert_eq!(file.remove(by, is_admin), expected, "{case}");
    }
}

#[test]
fn a_file_is_let_in_while_there_is_room_for_it() {
    let room = |beside, used| FileRoom {
        beside,
        used,
        limit: 1000,
    };
    let none = FileRoom {
        limit: 0,
        ..room(0, 0)
    };
    let most = AttachedFile::MOST_BYTES;
    let roomy = FileRoom {
        limit: most + 1,
        ..room(0, 0)
    };
    let too_many = |limit| Err(FileRefused::TooMany { limit });
    let full = |limit, used| Err(FileRefused::Full { limit, used });
    let cases = [
        (
            "nothing in it",
            room(0, 0),
            false,
            0,
            Err(FileRefused::Empty),
        ),
        ("as large as may be", roomy, false, most, Ok(())),
        (
            "one byte larger",
            roomy,
            false,
            most + 1,
            Err(FileRefused::TooLarge),
        ),
        ("the last on the item", room(49, 0), false, 1, Ok(())),
        ("one more", room(50, 0), false, 1, too_many(50)),
        ("the last draft", room(19, 0), true, 1, Ok(())),
        ("one more draft", room(20, 0), true, 1, too_many(20)),
        ("exactly the room left", room(0, 900), false, 100, Ok(())),
        ("one byte over", room(0, 900), false, 101, full(1000, 900)),
        (
            "a project over its limit",
            room(0, 1200),
            false,
            1,
            full(1000, 1200),
        ),
        ("a server that takes none", none, false, 1, full(0, 0)),
    ];
    for (case, room, draft, size, expected) in cases {
        assert_eq!(room.admit(draft, size), expected, "{case}");
    }
}

#[test]
fn a_refusal_says_in_sizes_a_person_reads_what_there_is_room_for() {
    let full = |limit, used| FileRefused::Full { limit, used }.to_string();
    assert_eq!(
        FileRefused::TooLarge.to_string(),
        "a file holds at most 10 MB"
    );
    assert_eq!(
        full(GB, 1023 * MB + 600 * KB),
        "the project's files hold 1023.5 MB of the 1 GB they may, and this one does not fit; remove some, or ask the server's operator for more room"
    );
    assert_eq!(
        full(0, 0),
        "this server takes no files; its operator can allow them"
    );
    let sizes = [
        (1, "1 byte"),
        (1023, "1023 bytes"),
        (1024, "1 KB"),
        (1024 * 1024 - 1, "1023 KB"),
        (1_572_864, "1.5 MB"),
    ];
    for (bytes, words) in sizes {
        assert_eq!(FileSize(bytes).to_string(), words);
    }
}

#[test]
fn a_note_takes_ten_files_and_one_named_twice_counts_once() {
    let ten = || (1..=10).map(FileId);
    let files = NoteFiles::of(ten().chain([FileId(10), FileId(1)])).unwrap();
    assert_eq!(files.iter().count(), 10);
    let eleven = NoteFiles::of(ten().chain([FileId(11)]));
    assert_eq!(eleven, Err(FileRefused::TooManyOnNote));
}

#[test]
fn a_note_takes_its_authors_drafts_and_a_refusal_names_every_other_file() {
    let note = Note {
        id: NoteId(9),
        item: ItemId(4),
        text: NoteText::parse("See the logs.").unwrap(),
        publish: false,
        by: BOB,
        at: OffsetDateTime::UNIX_EPOCH,
        edited_at: None,
        tracker_author: None,
    };
    let file = |id, place| AttachedFile {
        id: FileId(id),
        ..bobs(place)
    };
    let found = [
        file(1, FilePlace::Draft),
        file(2, FilePlace::Draft),
        file(3, FilePlace::Item),
        file(4, FilePlace::Note(NoteId(8))),
        AttachedFile {
            by: ALICE,
            ..file(5, FilePlace::Draft)
        },
        AttachedFile {
            item: ItemId(5),
            ..file(6, FilePlace::Draft)
        },
    ];
    let named = |ids: &[u64]| NoteFiles::of(ids.iter().copied().map(FileId)).unwrap();
    assert_eq!(named(&[1, 2]).go_with(&note, &found), Ok(()));
    let refused = named(&[1, 3, 4, 5, 6, 7]).go_with(&note, &found);
    let files = [3, 4, 5, 6, 7].map(FileId).to_vec();
    assert_eq!(refused, Err(FileRefused::Gone { files }));

    let words = |ids: &[u64]| {
        let files = ids.iter().copied().map(FileId).collect();
        FileRefused::Gone { files }.to_string()
    };
    assert_eq!(
        words(&[5]),
        "file 5 is not waiting to be sent with this comment; attach it again"
    );
    assert_eq!(
        words(&[5, 6, 7]),
        "files 5, 6 and 7 are not waiting to be sent with this comment; attach them again"
    );
}
