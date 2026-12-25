//! The contract of the notes written on items and of the reactions to them, run against both stores
//! like every other case of the contract.

use super::*;

use yw_app::records::{GivenReaction, SourceKey, StoredNote};
use yw_domain::ids::NoteId;
use yw_domain::item::{Note, NoteText, Reaction};

contract!(
    notes_are_read_newest_first_and_a_note_key_is_held_once_in_a_project,
    a_note_says_what_it_was_changed_to_and_is_found_in_its_own_project_alone,
    a_deleted_note_takes_its_reactions_and_leaves_every_other_note,
    a_reaction_is_given_once_by_each_member_and_read_with_its_item_in_the_order_given,
    a_reaction_to_a_missing_note_fails_the_commit,
);

fn key(text: &str) -> SourceKey {
    SourceKey::parse(text).unwrap()
}

fn note(id: u64, item: ItemId, by: MemberId, written: i64, publish: bool) -> Note {
    Note {
        id: NoteId(id),
        item,
        text: NoteText::parse("Totals are off by a cent.").unwrap(),
        by,
        at: at(written),
        edited_at: None,
        publish,
        tracker_author: None,
    }
}

fn unkeyed(note: &Note) -> StoredNote {
    StoredNote {
        note: note.clone(),
        source_key: None,
    }
}

fn reaction(note: u64, by: MemberId, reaction: Reaction, given: i64) -> GivenReaction {
    GivenReaction {
        note: NoteId(note),
        by,
        reaction,
        at: at(given),
    }
}

async fn notes_are_read_newest_first_and_a_note_key_is_held_once_in_a_project(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let oldest = note(81, FIRST, ALICE, 30, true);
    let earlier_id = note(82, FIRST, BOB, 40, false);
    let later_id = note(83, FIRST, ALICE, 40, false);
    let other = note(84, SECOND, BOB, 50, false);
    let mut tx = store.begin().await.unwrap();
    tx.insert_note(A, &oldest, Some(&key("mail-1")))
        .await
        .unwrap();
    for written in [&earlier_id, &later_id, &other] {
        tx.insert_note(A, written, None).await.unwrap();
    }
    assert!(is_duplicate(
        tx.insert_note(A, &note(85, SECOND, BOB, 60, false), Some(&key("mail-1")))
            .await
    ));
    assert!(is_duplicate(tx.insert_note(A, &oldest, None).await));
    tx.insert_note(B, &note(86, GADGET, DAVE, 60, false), Some(&key("mail-1")))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.notes_of(A, FIRST).await.unwrap(),
        [
            unkeyed(&later_id),
            unkeyed(&earlier_id),
            StoredNote {
                note: oldest.clone(),
                source_key: Some(key("mail-1")),
            },
        ],
        "newest first, and of two written at once the later id first"
    );
    assert_eq!(tx.notes_of(A, SECOND).await.unwrap(), [unkeyed(&other)]);
    assert_eq!(
        tx.note_by_source_key(A, &key("mail-1")).await.unwrap(),
        Some(oldest)
    );
    assert_eq!(
        tx.note_by_source_key(A, &key("mail-2")).await.unwrap(),
        None
    );
}

async fn a_note_says_what_it_was_changed_to_and_is_found_in_its_own_project_alone(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let written = note(81, FIRST, ALICE, 30, false);
    let changed = Note {
        text: NoteText::parse("Totals are off by two cents.").unwrap(),
        edited_at: Some(at(45)),
        ..written.clone()
    };
    let mut tx = store.begin().await.unwrap();
    tx.insert_note(A, &written, Some(&key("mail-1")))
        .await
        .unwrap();
    tx.insert_note(A, &note(82, FIRST, ALICE, 31, false), None)
        .await
        .unwrap();
    tx.save_note(A, &changed).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    let expected = StoredNote {
        note: changed,
        source_key: Some(key("mail-1")),
    };
    assert_eq!(tx.note(A, NoteId(81)).await.unwrap(), Some(expected));
    assert_eq!(
        tx.note(A, NoteId(82)).await.unwrap(),
        Some(unkeyed(&note(82, FIRST, ALICE, 31, false)))
    );
    assert_eq!(tx.note(B, NoteId(81)).await.unwrap(), None);
    assert_eq!(tx.note(A, NoteId(83)).await.unwrap(), None);
}

async fn a_deleted_note_takes_its_reactions_and_leaves_every_other_note(store: Arc<dyn Store>) {
    seed(&store).await;
    let kept = note(82, FIRST, BOB, 40, false);
    let mut tx = store.begin().await.unwrap();
    for written in [&note(81, FIRST, ALICE, 30, false), &kept] {
        tx.insert_note(A, written, None).await.unwrap();
        let given = reaction(written.id.get(), BOB, Reaction::Agree, 50);
        assert!(tx.react(A, &given).await.unwrap());
    }
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    tx.delete_note(A, NoteId(81)).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(tx.notes_of(A, FIRST).await.unwrap(), [unkeyed(&kept)]);
    assert_eq!(
        tx.reactions_of(A, FIRST).await.unwrap(),
        [reaction(82, BOB, Reaction::Agree, 50)]
    );
}

async fn a_reaction_is_given_once_by_each_member_and_read_with_its_item_in_the_order_given(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let first = reaction(81, BOB, Reaction::Agree, 50);
    let second = reaction(81, ALICE, Reaction::Agree, 51);
    let other_kind = reaction(81, BOB, Reaction::Done, 52);
    let elsewhere = reaction(84, BOB, Reaction::Agree, 53);
    let mut tx = store.begin().await.unwrap();
    for (id, item) in [(81, FIRST), (84, SECOND)] {
        tx.insert_note(A, &note(id, item, ALICE, 30, false), None)
            .await
            .unwrap();
    }
    for given in [&other_kind, &second, &first, &elsewhere] {
        assert!(tx.react(A, given).await.unwrap());
    }
    let again = reaction(81, BOB, Reaction::Agree, 60);
    assert!(!tx.react(A, &again).await.unwrap(), "given before");
    assert_eq!(
        tx.reactions_of(A, FIRST).await.unwrap(),
        [first, second, other_kind],
        "each with the time it was first given"
    );

    assert!(tx.take_reaction_back(A, &again).await.unwrap());
    assert!(!tx.take_reaction_back(A, &again).await.unwrap());
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.reactions_of(A, FIRST).await.unwrap(),
        [second, other_kind]
    );
    assert_eq!(tx.reactions_of(A, SECOND).await.unwrap(), [elsewhere]);
}

async fn a_reaction_to_a_missing_note_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    tx.react(A, &reaction(81, BOB, Reaction::Agree, 50))
        .await
        .unwrap();
    assert!(tx.commit().await.is_err());
}
