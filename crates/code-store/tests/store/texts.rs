//! The texts that are published with a snapshot.

use yw_code_model::digest::Digest;
use yw_code_model::publication::{
    ArchiveError, MOST_PART_BYTES, Moment, PackCursor, PackKind, PackRows, SnapshotArchive,
    SnapshotReads, SnapshotRef, Target, TextPart,
};

use crate::support::{Archive, Checkout, Machine, branch, main_branch, path};

/// Publishes a snapshot with its texts.
fn publish(archive: &Archive, target: &Target, machine: &Machine) -> SnapshotRef {
    let mut new = machine.announce(target.clone(), None);
    new.manifest.texts = true;
    let id = archive.prepare("alice", machine, &new);
    archive.store.publish(&id, Moment(0)).unwrap();
    archive.named(target)
}

#[test]
fn a_file_is_read_as_it_was_written_whatever_its_encoding_is() {
    // Of two parts in Latin-1, where each letter is a byte.
    let accented = "café\n".repeat(MOST_PART_BYTES / 4);
    let mut checkout = Checkout::of(&[("src/a.rs", "café"), ("src/old.rs", &accented)]);
    checkout.latin.insert("src/old.rs".to_owned());
    let machine = Machine::with(checkout);
    let expected = ["src/a.rs", "src/old.rs"].map(|file| machine.checkout.bytes(file));
    assert!(std::str::from_utf8(&expected[1]).is_err());
    let archive = Archive::new();
    let snapshot = publish(&archive, &main_branch(), &machine);

    let text = |file| archive.store.text(&snapshot, &path(file)).unwrap();
    let read = ["src/a.rs", "src/old.rs"].map(|file| text(file).unwrap_or_default());
    assert!(read == expected, "the files are others");
    assert_eq!(text("src/absent.rs"), None);

    // They travel on as they came.
    let mut parts = Vec::new();
    let mut after: Option<PackCursor> = None;
    loop {
        let text = after.as_ref().map(PackCursor::to_string);
        let store = &archive.store;
        let pack = store.export(&snapshot, PackKind::Texts, text.as_deref());
        let Some(pack) = pack.unwrap() else { break };
        after = PackCursor::behind(after.as_ref(), &pack);
        let PackRows::Texts(rows) = pack.rows else {
            panic!("no texts")
        };
        parts.extend(rows);
        assert!(parts.len() < 9, "it is sent for ever");
    }
    for expected in expected {
        let digest = Digest::of(&expected);
        let of_file = parts.iter().filter(|part| part.content == digest);
        let joined = TextPart::join(&of_file.cloned().collect::<Vec<_>>());
        assert!(joined == Ok((digest, expected)), "another file");
    }
}

#[test]
fn a_snapshot_without_texts_has_none_even_where_another_brought_them() {
    let archive = Archive::new();
    let machine = Machine::at('a', &[("src/a.rs", "fn send")]);
    let open = publish(&archive, &branch("open"), &machine);
    archive.publish(&main_branch(), &machine);
    let closed = archive.named(&main_branch());

    let file = path("src/a.rs");
    let text = |snapshot| archive.store.text(snapshot, &file);
    assert_eq!(text(&open).unwrap().unwrap(), b"fn send");
    assert_eq!(text(&closed).unwrap(), None);
    let absent = SnapshotRef {
        snapshot: Digest::of(b"absent"),
        ..closed.clone()
    };
    let none = text(&absent);
    assert!(matches!(none, Err(ArchiveError::NoSnapshot)), "{none:?}");
}
