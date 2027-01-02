use super::super::WriteLive;
use super::*;
use crate::use_cases::documents::testing::Base;

const LATE: Duration = Duration::seconds(601);

/// All that a program has is known here, and nobody changed the document since.
const LEVEL: Found = Found {
    is_same_text: true,
    has_writer: true,
    has_all: true,
    has_confirmed: true,
    is_changed: false,
    common: Some(VersionId(7)),
};

#[test]
fn words_written_apart_for_long_are_not_mixed_with_what_others_wrote_meanwhile() {
    let changed = Found {
        is_changed: true,
        ..LEVEL
    };
    let apart = Joined::Rejoin(RejoinBase::Confirmed);
    for (row, has_unsent, away, found, expected) in [
        ("ten minutes", true, LONGEST_AWAY, changed, Joined::Opened),
        ("longer", true, LATE, changed, apart),
        ("nobody wrote", true, LATE, LEVEL, Joined::Opened),
        ("nothing unsent", false, LATE, changed, Joined::Opened),
    ] {
        assert_eq!(decided(has_unsent, away, found), expected, "{row}");
    }
}

#[test]
fn two_joint_texts_are_never_mixed() {
    let other = Found {
        is_same_text: false,
        ..LEVEL
    };
    let without_writer = Found {
        has_writer: false,
        ..LEVEL
    };
    for found in [other, without_writer] {
        let joined = [false, true].map(|unsent| decided(unsent, Duration::ZERO, found));
        let apart = Joined::Rejoin(RejoinBase::Confirmed);
        assert_eq!(joined, [Joined::Fresh, apart]);
    }
}

#[test]
fn what_this_database_has_lost_is_not_what_a_text_was_made_from() {
    let lost = Found {
        is_same_text: false,
        has_confirmed: false,
        is_changed: true,
        ..LEVEL
    };
    let same_text = Found {
        is_same_text: true,
        has_writer: false,
        ..lost
    };
    let older = Found {
        has_all: false,
        ..same_text
    };
    let nothing = Found {
        common: None,
        ..older
    };
    let version = RejoinBase::Version(VersionId(7));
    for (row, found, base) in [
        ("another text", lost, version),
        ("all is known", same_text, RejoinBase::Confirmed),
        ("some is lost", older, version),
        ("no version is left", nothing, RejoinBase::Unknown),
    ] {
        for has_unsent in [false, true] {
            let joined = decided(has_unsent, Duration::ZERO, found);
            assert_eq!(joined, Joined::Rejoin(base), "{row}, {has_unsent}");
        }
    }
}

/// What a program has that left the document just now.
async fn held(base: &Base, id: DocumentId) -> Held {
    let write = WriteLive::new(&base.env.deps);
    let live = write.open(base.env.project, id).await.unwrap();
    let state = live.state;
    let text = yw_joint_text::JointText::kept(&state.state, [], yw_joint_text::Writer::of(5));
    let text = text.unwrap();
    Held {
        lineage: state.mark.lineage,
        writer: state.mark.writer,
        known: text.known().unwrap().bytes(),
        confirmed: Confirmed {
            digest: digest_of(text.text().unwrap().as_bytes()),
            version: Some(live.document.head),
        },
        versions: BTreeSet::from([live.document.head]),
        has_unsent: false,
        away: Duration::ZERO,
    }
}

async fn joined(base: &Base, id: DocumentId, held: &Held) -> Joined {
    let write = WriteLive::new(&base.env.deps);
    let joined = write.join(base.env.project, id, held.clone()).await;
    joined.unwrap().1
}

#[tokio::test]
async fn a_program_is_told_by_what_is_kept_here_how_it_goes_on() {
    let base = Base::new().await;
    let id = base.begin("a.md", "One\n").await;
    let other = base.begin("b.md", "Elsewhere\n").await;
    let first = held(&base, id).await;
    base.overwrite(base.alice(), "a.md", id, "Two\n").await;

    assert_eq!(joined(&base, id, &first).await, Joined::Opened);
    let second = held(&base, id).await;

    let begun_anew = Held {
        lineage: 1,
        ..first.clone()
    };
    assert_eq!(joined(&base, id, &begun_anew).await, Joined::Fresh);
    // Another document says it, which is no reason to take it for known.
    let lost = Held {
        confirmed: Confirmed {
            digest: digest_of(b"Elsewhere\n"),
            version: None,
        },
        versions: BTreeSet::from([
            VersionId(1),
            base.document(id).await.head,
            base.document(other).await.head,
        ]),
        ..begun_anew.clone()
    };
    let common = RejoinBase::Version(base.document(id).await.head);
    assert_eq!(joined(&base, id, &lost).await, Joined::Rejoin(common));
    let without_writer = Held {
        writer: 77,
        confirmed: lost.confirmed.clone(),
        ..second.clone()
    };
    let same = Joined::Rejoin(RejoinBase::Confirmed);
    assert_eq!(joined(&base, id, &without_writer).await, same);
    let unreadable = Held {
        known: vec![9],
        ..without_writer
    };
    assert_eq!(joined(&base, id, &unreadable).await, Joined::Rejoin(common));
}

#[tokio::test]
async fn whoever_has_a_text_that_was_erased_takes_the_new_one_in_its_place() {
    let base = Base::new().await;
    let id = base.begin("a.md", "A secret\n").await;
    let had = held(&base, id).await;
    base.overwrite(base.alice(), "a.md", id, "Nothing\n").await;
    base.erase(id, had.confirmed.version.unwrap()).await;

    assert_eq!(joined(&base, id, &had).await, Joined::Fresh);
}

#[tokio::test]
async fn a_program_goes_on_after_yw_has_only_removed_something() {
    let base = Base::new().await;
    for (name, first, second) in [("a.md", "One two\n", "One\n"), ("b.md", "", "")] {
        let id = base.begin(name, first).await;
        held(&base, id).await;
        if second != first {
            base.overwrite(base.alice(), name, id, second).await;
        }
        let had = Held {
            has_unsent: true,
            ..held(&base, id).await
        };
        base.overwrite(base.alice(), name, id, "One three\n").await;
        assert_eq!(joined(&base, id, &had).await, Joined::Opened, "{name}");
    }
}
