//! The contract of the files attached to items and to their notes, run against both stores like every
//! other case of the contract.

use super::*;

use yw_app::ports::Tx;
use yw_domain::ids::{FileId, NoteId};
use yw_domain::item::{AttachedFile, FileKind, FileName, FilePlace, Note, NoteText, SendingKey};

contract!(
    a_file_is_read_with_what_it_holds_in_its_own_project_alone,
    the_files_of_an_item_are_read_in_the_order_attached_and_a_draft_by_its_author_alone,
    one_sending_is_stored_once_for_each_member,
    a_draft_is_put_on_a_note_once_and_goes_with_it,
    a_removed_file_is_gone_with_what_it_held_and_no_longer_counts,
    old_drafts_are_deleted_oldest_first_and_no_more_than_asked,
    a_file_of_a_missing_item_or_note_fails_the_commit,
);

const NOTE: NoteId = NoteId(81);

fn file(id: u64, item: ItemId, place: FilePlace, by: MemberId, sent: i64) -> AttachedFile {
    AttachedFile {
        id: FileId(id),
        item,
        place,
        name: FileName::parse(&format!("log {id}.txt")).unwrap(),
        kind: FileKind::Text,
        size: id,
        by,
        at: at(sent),
    }
}

fn key(text: &str) -> SendingKey {
    SendingKey::parse(text).unwrap()
}

/// Stores each file under a key of its own, holding its id as text.
async fn insert(tx: &mut dyn Tx, project: ProjectId, files: &[&AttachedFile]) {
    for file in files {
        let (sent, held) = (key(&format!("k{}", file.id)), content(file.id));
        tx.insert_file(project, file, &sent, held).await.unwrap();
    }
}

fn content(id: FileId) -> Vec<u8> {
    format!("line of {id}\0").into_bytes()
}

async fn insert_note(tx: &mut dyn Tx) {
    let note = Note {
        id: NOTE,
        item: FIRST,
        text: NoteText::parse("See the log.").unwrap(),
        by: ALICE,
        at: at(30),
        edited_at: None,
        publish: false,
        tracker_author: None,
    };
    tx.insert_note(A, &note, None).await.unwrap();
}

async fn a_file_is_read_with_what_it_holds_in_its_own_project_alone(store: Arc<dyn Store>) {
    seed(&store).await;
    let here = file(91, FIRST, FilePlace::Item, ALICE, 40);
    let picture = AttachedFile {
        name: FileName::parse("звіт.png").unwrap(),
        kind: FileKind::Png,
        size: 10 * 1024 * 1024,
        ..file(91, GADGET, FilePlace::Item, DAVE, 41)
    };
    let mut tx = store.begin().await.unwrap();
    insert(tx.as_mut(), A, &[&here]).await;
    tx.insert_file(B, &picture, &key("k91"), vec![0, 0xff])
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(tx.file(A, FileId(91)).await.unwrap(), Some(here));
    assert_eq!(tx.file(B, FileId(91)).await.unwrap(), Some(picture));
    assert_eq!(tx.file(A, FileId(92)).await.unwrap(), None);
    let held = tx.file_content(A, FileId(91)).await.unwrap();
    assert_eq!(held, Some(content(FileId(91))));
    let held = tx.file_content(B, FileId(91)).await.unwrap();
    assert_eq!(held, Some(vec![0, 0xff]));
    assert_eq!(tx.file_content(A, FileId(92)).await.unwrap(), None);
    assert_eq!(tx.files_size(A).await.unwrap(), 91);
}

async fn the_files_of_an_item_are_read_in_the_order_attached_and_a_draft_by_its_author_alone(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let later = file(91, FIRST, FilePlace::Item, ALICE, 50);
    let on_note = file(92, FIRST, FilePlace::Note(NOTE), ALICE, 40);
    let same_time = file(93, FIRST, FilePlace::Item, BOB, 40);
    let draft = file(94, FIRST, FilePlace::Draft, BOB, 30);
    let elsewhere = file(95, SECOND, FilePlace::Draft, BOB, 30);
    let mut tx = store.begin().await.unwrap();
    insert_note(tx.as_mut()).await;
    insert(
        tx.as_mut(),
        A,
        &[&later, &on_note, &same_time, &draft, &elsewhere],
    )
    .await;
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.files_of(A, FIRST).await.unwrap(),
        [on_note, same_time, later]
    );
    assert_eq!(tx.files_of(A, SECOND).await.unwrap(), []);
    assert_eq!(tx.drafts_of(A, FIRST, BOB).await.unwrap(), [draft]);
    assert_eq!(tx.drafts_of(A, FIRST, ALICE).await.unwrap(), []);
    let all = 91 + 92 + 93 + 94 + 95;
    assert_eq!(tx.files_size(A).await.unwrap(), all, "drafts take room too");
}

async fn one_sending_is_stored_once_for_each_member(store: Arc<dyn Store>) {
    seed(&store).await;
    let first = file(91, FIRST, FilePlace::Item, ALICE, 40);
    let mut tx = store.begin().await.unwrap();
    let sent = key("one-sending");
    let held = || b"totals".to_vec();
    tx.insert_file(A, &first, &sent, held()).await.unwrap();
    let again = file(92, SECOND, FilePlace::Draft, ALICE, 41);
    assert!(is_duplicate(tx.insert_file(A, &again, &sent, held()).await));
    let others = file(93, FIRST, FilePlace::Item, BOB, 42);
    tx.insert_file(A, &others, &sent, held()).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    let of = |found: Option<AttachedFile>| found.map(|file| file.id);
    assert_eq!(
        of(tx.file_by_key(A, ALICE, &sent).await.unwrap()),
        Some(FileId(91))
    );
    assert_eq!(
        of(tx.file_by_key(A, BOB, &sent).await.unwrap()),
        Some(FileId(93))
    );
    assert_eq!(
        of(tx.file_by_key(A, ALICE, &key("another")).await.unwrap()),
        None
    );
    assert_eq!(of(tx.file_by_key(B, DAVE, &sent).await.unwrap()), None);
}

async fn a_draft_is_put_on_a_note_once_and_goes_with_it(store: Arc<dyn Store>) {
    seed(&store).await;
    let draft = file(91, FIRST, FilePlace::Draft, ALICE, 40);
    let beside = file(92, FIRST, FilePlace::Item, ALICE, 41);
    let mut tx = store.begin().await.unwrap();
    insert_note(tx.as_mut()).await;
    insert(tx.as_mut(), A, &[&draft, &beside]).await;
    tx.put_on_note(A, FileId(91), NOTE).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    let on_note = AttachedFile {
        place: FilePlace::Note(NOTE),
        ..draft
    };
    assert_eq!(
        tx.files_of(A, FIRST).await.unwrap(),
        [on_note, beside.clone()]
    );
    for taken in [91, 92, 93] {
        let refused = tx.put_on_note(A, FileId(taken), NOTE).await;
        assert!(refused.is_err(), "{taken} is no draft");
    }
    tx.delete_note(A, NOTE).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(tx.files_of(A, FIRST).await.unwrap(), [beside]);
    assert_eq!(tx.file_content(A, FileId(91)).await.unwrap(), None);
    assert!(tx.file_content(A, FileId(92)).await.unwrap().is_some());
}

async fn a_removed_file_is_gone_with_what_it_held_and_no_longer_counts(store: Arc<dyn Store>) {
    seed(&store).await;
    let removed = file(91, FIRST, FilePlace::Item, ALICE, 40);
    let kept = file(92, FIRST, FilePlace::Item, ALICE, 41);
    let mut tx = store.begin().await.unwrap();
    insert(tx.as_mut(), A, &[&removed, &kept]).await;
    assert!(tx.delete_file(A, FileId(91)).await.unwrap());
    assert!(!tx.delete_file(A, FileId(91)).await.unwrap());
    assert!(!tx.delete_file(B, FileId(92)).await.unwrap());
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(tx.files_of(A, FIRST).await.unwrap(), [kept]);
    assert_eq!(tx.file_content(A, FileId(91)).await.unwrap(), None);
    assert_eq!(tx.files_size(A).await.unwrap(), 92);
}

async fn old_drafts_are_deleted_oldest_first_and_no_more_than_asked(store: Arc<dyn Store>) {
    seed(&store).await;
    let drafts = [
        file(91, FIRST, FilePlace::Draft, ALICE, 42),
        file(92, SECOND, FilePlace::Draft, BOB, 41),
        file(93, FIRST, FilePlace::Draft, ALICE, 43),
        file(94, FIRST, FilePlace::Draft, ALICE, 50),
    ];
    let attached = file(95, FIRST, FilePlace::Item, ALICE, 40);
    let mut tx = store.begin().await.unwrap();
    insert(tx.as_mut(), A, &drafts.each_ref()).await;
    insert(tx.as_mut(), A, &[&attached]).await;
    assert_eq!(tx.delete_old_drafts(A, at(50), 2).await.unwrap(), 2);
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    let waiting = tx.drafts_of(A, FIRST, ALICE).await.unwrap();
    assert_eq!(waiting, [drafts[2].clone(), drafts[3].clone()]);
    assert_eq!(tx.drafts_of(A, SECOND, BOB).await.unwrap(), []);
    assert_eq!(tx.file_content(A, FileId(92)).await.unwrap(), None);
    assert_eq!(tx.delete_old_drafts(A, at(50), 2).await.unwrap(), 1);
    assert_eq!(tx.delete_old_drafts(A, at(50), 2).await.unwrap(), 0);
    assert_eq!(tx.files_of(A, FIRST).await.unwrap(), [attached]);
}

async fn a_file_of_a_missing_item_or_note_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let nowhere = file(91, GADGET, FilePlace::Item, ALICE, 40);
    let unwritten = file(92, FIRST, FilePlace::Note(NOTE), ALICE, 40);
    for lost in [nowhere, unwritten] {
        let mut tx = store.begin().await.unwrap();
        insert(tx.as_mut(), A, &[&lost]).await;
        assert!(tx.commit().await.is_err(), "{lost:?}");
    }
}
