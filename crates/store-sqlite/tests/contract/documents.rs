//! The contract of a project's documents, with their versions and conflicts, run against both stores like
//! every other case of the contract.

use super::*;

use sha2::{Digest, Sha256};

use yw_app::ports::{HistoryPacking, Tx};
use yw_app::records::{
    ConflictFilter, DocumentFilter, DocumentSending, DocumentsWithPaths, LiveDue, LiveEdit,
    LiveMark, LiveState, Moved, VersionContent,
};
use yw_domain::document::{
    ConflictEnd, ConflictState, ContentDigest, Document, DocumentAuthor, DocumentConflict,
    DocumentPath, DocumentVersion, Editions, FormerPath, NameKey, VersionCause,
};
use yw_domain::ids::{ConflictId, DocumentId, VersionId};
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;

contract!(
    one_document_at_a_time_lies_at_a_path_however_it_is_written,
    documents_are_found_by_every_name_they_have_had,
    documents_are_listed_by_folder_and_the_removed_ones_apart,
    notes_come_in_the_order_of_their_latest_versions,
    a_path_that_was_left_is_kept_until_it_is_taken_back,
    a_link_that_could_not_be_rewritten_is_found_by_where_it_leads,
    a_version_follows_the_latest_one_of_its_document_alone,
    a_file_is_kept_once_for_all_that_hold_it,
    a_conflict_keeps_its_editions_until_it_is_settled,
    what_was_sent_is_kept_once_for_each_member_and_goes_with_an_erased_version,
    what_is_written_live_is_kept_in_its_order_until_it_is_gathered,
    what_was_written_live_is_due_by_its_age_its_count_and_its_length,
    a_record_of_a_document_that_names_a_missing_one_fails_the_commit,
);

pub(super) const NOTE: DocumentId = DocumentId(701);
pub(super) const OTHER: DocumentId = DocumentId(702);
const PICTURE: DocumentId = DocumentId(703);

fn path(text: &str) -> DocumentPath {
    DocumentPath::parse(text).unwrap()
}

pub(super) fn digest(content: &[u8]) -> ContentDigest {
    ContentDigest::from_bytes(Sha256::digest(content).into())
}

pub(super) fn document(id: DocumentId, at: &str, head: u64) -> Document {
    Document {
        id,
        path: path(at),
        head: VersionId(head),
        removed_at: None,
    }
}

/// A version whose number is `id`, written by Alice at that second.
pub(super) fn version(
    id: u64,
    of: &Document,
    previous: Option<u64>,
    content: &[u8],
) -> DocumentVersion {
    DocumentVersion {
        id: VersionId(id),
        document: of.id,
        previous: previous.map(VersionId),
        path: of.path.clone(),
        authors: vec![DocumentAuthor::Member(ALICE)],
        run: None,
        cause: VersionCause::Written,
        at: at(i64::try_from(id).unwrap()),
        content: Some(digest(content)),
        size: u64::try_from(content.len()).unwrap(),
        was_straightened: false,
    }
}

/// Stores a note with its first version, under the number that is its head.
pub(super) async fn put_note(tx: &mut dyn Tx, project: ProjectId, note: &Document, text: &str) {
    tx.insert_document(project, note).await.unwrap();
    let first = version(note.head.get(), note, None, text.as_bytes());
    let text = VersionContent::Text(text.to_owned());
    tx.insert_version(project, &first, text).await.unwrap();
}

fn names(paths: &[&str]) -> BTreeSet<NameKey> {
    paths.iter().map(|text| path(text).name_key()).collect()
}

fn left(document: DocumentId, at: &str, through: u64, is_rewriting: bool) -> FormerPath {
    FormerPath {
        document,
        path: path(at),
        moved_by: BOB,
        through: VersionId(through),
        is_rewriting,
    }
}

async fn one_document_at_a_time_lies_at_a_path_however_it_is_written(store: Arc<dyn Store>) {
    seed(&store).await;
    let first = document(NOTE, "Plans/Late Fees.md", 801);
    let same = document(OTHER, "plans/late fees.md", 802);
    let mut tx = store.begin().await.unwrap();
    put_note(tx.as_mut(), A, &first, "one").await;
    assert!(is_duplicate(tx.insert_document(A, &same).await));
    put_note(tx.as_mut(), B, &same, "of another project").await;

    let removed = Document {
        removed_at: Some(at(60)),
        ..first.clone()
    };
    tx.update_document(A, &removed).await.unwrap();
    put_note(tx.as_mut(), A, &same, "two").await;
    assert_eq!(tx.document_count(A).await.unwrap(), 1);
    assert!(
        is_duplicate(tx.update_document(A, &first).await),
        "it comes back only while nothing lies there"
    );
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.document(A, NOTE).await.unwrap(), Some(removed));
    assert_eq!(tx.document(A, OTHER).await.unwrap(), Some(same));
    assert_eq!(tx.document(B, NOTE).await.unwrap(), None);
}

async fn documents_are_found_by_every_name_they_have_had(store: Arc<dyn Store>) {
    seed(&store).await;
    let moved = document(NOTE, "Decisions/Fees.md", 801);
    let namesake = document(OTHER, "Archive/fees.md", 802);
    let stranger = document(PICTURE, "Fees/chart.png", 803);
    let former = [
        left(NOTE, "Late charges.md", 805, true),
        left(NOTE, "Plans/charges.md", 804, false),
    ];
    let mut tx = store.begin().await.unwrap();
    for one in [&moved, &namesake, &stranger] {
        tx.insert_document(A, one).await.unwrap();
    }
    for one in &former {
        tx.put_former_path(A, one).await.unwrap();
    }
    tx.insert_document(B, &document(NOTE, "Fees.md", 801))
        .await
        .unwrap();
    tx.commit().await.unwrap();

    let both = DocumentsWithPaths {
        documents: vec![moved.clone(), namesake],
        former: former.to_vec(),
    };
    let first = DocumentsWithPaths {
        documents: vec![moved],
        former: former.to_vec(),
    };
    let mut tx = store.read().await.unwrap();
    for (asked, expected) in [
        (names(&["FEES.md"]), &both),
        (names(&["late charges.md"]), &first),
        (names(&["charges.md", "Nothing.md"]), &first),
        (names(&["Nothing.md"]), &DocumentsWithPaths::default()),
    ] {
        let found = tx.documents_named(A, &asked).await.unwrap();
        assert_eq!(&found, expected, "{asked:?}");
    }
}

async fn documents_are_listed_by_folder_and_the_removed_ones_apart(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    let paths = [
        "Plans/a.md",
        "Plans 2/b.md",
        "plans/deep/c.md",
        "Plans.md",
        "d.md",
        "Plans/gone.md",
    ];
    for (n, at) in (0..).zip(paths) {
        let note = document(DocumentId(710 + n), at, 810 + n);
        put_note(tx.as_mut(), A, &note, at).await;
    }
    let gone = Document {
        removed_at: Some(at(60)),
        ..document(DocumentId(715), "Plans/gone.md", 815)
    };
    tx.update_document(A, &gone).await.unwrap();
    tx.commit().await.unwrap();

    let in_plans = DocumentFilter {
        folder: Some(path("Plans")),
        removed: false,
    };
    let removed = DocumentFilter {
        folder: None,
        removed: true,
    };
    let mut tx = store.read().await.unwrap();
    for (filter, after, most, expected) in [
        (
            &DocumentFilter::default(),
            None,
            9,
            vec![710, 711, 712, 713, 714],
        ),
        (&DocumentFilter::default(), Some(711), 2, vec![712, 713]),
        (&in_plans, None, 9, vec![710, 712]),
        (&removed, None, 9, vec![715]),
    ] {
        let listed = tx.documents(A, filter, after.map(DocumentId), most).await;
        let listed = listed.unwrap();
        let ids: Vec<u64> = listed.iter().map(|one| one.document.id.get()).collect();
        assert_eq!(ids, expected, "{filter:?} after {after:?}");
        for one in &listed {
            assert_eq!(one.head.id, one.document.head);
            assert_eq!(one.head.path, one.document.path);
        }
    }
    let nothing = tx.documents(B, &DocumentFilter::default(), None, 9).await;
    assert_eq!(nothing.unwrap(), []);
}

async fn notes_come_in_the_order_of_their_latest_versions(store: Arc<dyn Store>) {
    seed(&store).await;
    let late = document(DocumentId(710), "late.md", 830);
    let early = document(DocumentId(711), "early.md", 820);
    let gone = Document {
        removed_at: Some(at(60)),
        ..document(DocumentId(712), "gone.md", 825)
    };
    let mut tx = store.begin().await.unwrap();
    for one in [&late, &early, &gone] {
        tx.insert_document(A, one).await.unwrap();
    }
    let picture = document(DocumentId(713), "chart.png", 826);
    tx.insert_document(A, &picture).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    let every = [early.clone(), late.clone()];
    let found = tx.notes_after(A, VersionId(819), 9).await.unwrap();
    assert_eq!(found, every);
    let one = tx.notes_after(A, VersionId(0), 1).await.unwrap();
    assert_eq!(one, std::slice::from_ref(&early));
    let rest = tx.notes_after(A, VersionId(820), 9).await.unwrap();
    assert_eq!(rest, std::slice::from_ref(&late));
    let changed = tx.documents_after(A, VersionId(820), 9).await.unwrap();
    assert_eq!(changed, [gone.clone(), picture, late.clone()]);
    let one = tx.documents_after(A, VersionId(820), 1).await.unwrap();
    assert_eq!(one, [gone]);
    for (after, count) in [(819, 2), (820, 1), (830, 0)] {
        let counted = tx.note_count_after(A, VersionId(after)).await.unwrap();
        assert_eq!(counted, count, "after {after}");
    }
    for (document, version, count) in [(711, 830, 0), (711, 820, 1), (710, 830, 1)] {
        let counted = tx.note_count_beyond(A, DocumentId(document), VersionId(version));
        assert_eq!(counted.await.unwrap(), count, "{document} {version}");
    }
}

async fn a_path_that_was_left_is_kept_until_it_is_taken_back(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    for (id, at) in [(NOTE, "a.md"), (OTHER, "b.md")] {
        tx.insert_document(A, &document(id, at, 801)).await.unwrap();
    }
    for one in [
        left(NOTE, "Old/a.md", 803, true),
        left(NOTE, "Old/first.md", 801, true),
        left(OTHER, "Old/b.md", 802, true),
        left(OTHER, "Old/done.md", 800, false),
    ] {
        tx.put_former_path(A, &one).await.unwrap();
    }
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    let paths = |found: Vec<FormerPath>| -> Vec<String> {
        found.iter().map(|one| one.path.to_string()).collect()
    };
    let rewriting = paths(tx.rewriting_paths(A).await.unwrap());
    assert_eq!(rewriting, ["Old/first.md", "Old/b.md", "Old/a.md"]);
    assert_eq!(tx.rewriting_projects().await.unwrap(), [A]);
    let done = left(NOTE, "old/FIRST.md", 809, false);
    tx.put_former_path(A, &done).await.unwrap();
    tx.delete_former_path(A, OTHER, &path("old/B.md"))
        .await
        .unwrap();
    assert_eq!(paths(tx.rewriting_paths(A).await.unwrap()), ["Old/a.md"]);
    let found = tx.documents_named(A, &names(&["first.md"])).await.unwrap();
    assert_eq!(found.former.len(), 2);
    assert!(found.former.contains(&done), "{found:?}");
}

async fn a_link_that_could_not_be_rewritten_is_found_by_where_it_leads(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    for (id, at) in [(NOTE, "a.md"), (OTHER, "b.md"), (PICTURE, "c.md")] {
        tx.insert_document(A, &document(id, at, 801)).await.unwrap();
    }
    let old = path("Old/a.md");
    for within in [PICTURE, OTHER, OTHER] {
        tx.put_link_left(A, within, NOTE, &old).await.unwrap();
    }
    tx.put_link_left(A, OTHER, PICTURE, &old).await.unwrap();
    let to_note = tx.links_left(A, NOTE, &path("old/A.md")).await.unwrap();
    assert_eq!(to_note, [OTHER, PICTURE]);
    tx.delete_links_left(A, OTHER).await.unwrap();
    assert_eq!(tx.links_left(A, NOTE, &old).await.unwrap(), [PICTURE]);
    assert_eq!(tx.links_left(A, PICTURE, &old).await.unwrap(), []);
    assert_eq!(tx.links_left(B, NOTE, &old).await.unwrap(), []);
}

async fn a_version_follows_the_latest_one_of_its_document_alone(store: Arc<dyn Store>) {
    seed(&store).await;
    let note = document(NOTE, "a.md", 801);
    let mut tx = store.begin().await.unwrap();
    put_note(tx.as_mut(), A, &note, "one").await;
    put_note(tx.as_mut(), A, &document(OTHER, "b.md", 802), "other").await;
    let second = DocumentVersion {
        path: path("Plans/a.md"),
        authors: vec![
            DocumentAuthor::Name(DisplayName::parse("Erin").unwrap()),
            DocumentAuthor::Member(BOB),
        ],
        run: Some(RunKey::parse("r-000000000001").unwrap()),
        cause: VersionCause::WentBack { to: VersionId(801) },
        at: at(-5),
        was_straightened: true,
        ..version(803, &note, Some(801), b"two")
    };
    let text = |text: &str| VersionContent::Text(text.to_owned());
    tx.insert_version(A, &second, text("two")).await.unwrap();
    let mut refused = version(804, &note, Some(801), b"three");
    assert!(is_duplicate(
        tx.insert_version(A, &refused, text("three")).await
    ));
    refused.previous = None;
    assert!(is_duplicate(
        tx.insert_version(A, &refused, text("three")).await
    ));
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.last_version(A).await.unwrap(), Some(VersionId(803)));
    assert_eq!(tx.last_version(B).await.unwrap(), None);
    let first = version(801, &note, None, b"one");
    let history = tx.versions_of(A, NOTE, None, 9).await.unwrap();
    assert_eq!(history, [second.clone(), first.clone()]);
    let latest = tx.versions_of(A, NOTE, None, 1).await.unwrap();
    assert_eq!(latest, std::slice::from_ref(&second));
    let before = tx.versions_of(A, NOTE, Some(VersionId(803)), 9).await;
    assert_eq!(before.unwrap(), [first]);
    let read = tx.version(A, VersionId(803)).await.unwrap();
    assert_eq!(read, Some(second));
    assert_eq!(tx.version(B, VersionId(803)).await.unwrap(), None);
    assert_eq!(tx.version_text(B, VersionId(803)).await.unwrap(), None);
}

async fn a_file_is_kept_once_for_all_that_hold_it(store: Arc<dyn Store>) {
    seed(&store).await;
    let (old, new) = (b"\x89PNG old".to_vec(), b"\x89PNG newer".to_vec());
    let picture = document(PICTURE, "chart.png", 801);
    let copy = document(OTHER, "copy.png", 802);
    let mut tx = store.begin().await.unwrap();
    for one in [&picture, &copy] {
        tx.insert_document(A, one).await.unwrap();
        let first = version(one.head.get(), one, None, &old);
        let file = VersionContent::File(old.clone());
        tx.insert_version(A, &first, file).await.unwrap();
    }
    let moved = version(803, &picture, Some(801), &old);
    tx.insert_version(A, &moved, VersionContent::AsBefore)
        .await
        .unwrap();
    tx.keep_document_file(A, &digest(&new), new.clone())
        .await
        .unwrap();
    let mut conflict = conflict(901, PICTURE, (801, 803));
    conflict.state = ConflictState::Open(Editions::File {
        other: digest(&new),
    });
    tx.insert_conflict(A, &conflict).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    let size = u64::try_from(old.len() + new.len()).unwrap();
    assert_eq!(tx.files_size(A).await.unwrap(), size);
    assert_eq!(tx.files_size(B).await.unwrap(), 0);
    assert_eq!(
        tx.document_file(A, &digest(&old)).await.unwrap(),
        Some(old.clone())
    );
    assert_eq!(tx.document_file(B, &digest(&old)).await.unwrap(), None);
    assert_eq!(tx.versions_holding(A, &digest(&old)).await.unwrap(), 3);
    for (project, of, held, expected) in [
        (A, PICTURE, &old, true),
        (A, PICTURE, &new, false),
        (A, NOTE, &old, false),
        (B, PICTURE, &old, false),
    ] {
        let has_held = tx.has_held(project, of, &digest(held)).await.unwrap();
        assert_eq!(has_held, expected, "{project} {of}");
    }
    assert_eq!(tx.version_text(A, VersionId(803)).await.unwrap(), None);

    let both = BTreeSet::from([digest(&old), digest(&new)]);
    tx.drop_unheld_files(A, &both).await.unwrap();
    assert_eq!(tx.files_size(A).await.unwrap(), size, "both are held");
    let holding = tx.conflicts_holding(A, &both).await.unwrap();
    assert_eq!(holding, BTreeSet::from([conflict.id]));
    let of_old = BTreeSet::from([digest(&old)]);
    assert!(tx.conflicts_holding(A, &of_old).await.unwrap().is_empty());
    assert!(tx.conflicts_holding(B, &both).await.unwrap().is_empty());
    conflict.state = settled(ConflictEnd::Dropped);
    tx.update_conflict(A, &conflict).await.unwrap();
    assert!(tx.conflicts_holding(A, &both).await.unwrap().is_empty());
    tx.drop_unheld_files(A, &both).await.unwrap();
    assert_eq!(tx.document_file(A, &digest(&new)).await.unwrap(), None);
    let erased = BTreeSet::from([VersionId(801), VersionId(803)]);
    tx.erase_contents(A, PICTURE, &erased).await.unwrap();
    assert_eq!(tx.versions_holding(A, &digest(&old)).await.unwrap(), 2);
    tx.drop_unheld_files(A, &both).await.unwrap();
    assert!(tx.document_file(A, &digest(&old)).await.unwrap().is_some());
}

fn conflict(id: u64, of: DocumentId, (from, against): (u64, u64)) -> DocumentConflict {
    DocumentConflict {
        id: ConflictId(id),
        document: of,
        from: VersionId(from),
        against: VersionId(against),
        authors: vec![DocumentAuthor::Member(BOB)],
        run: Some(RunKey::parse("r-000000000002").unwrap()),
        at: at(50),
        state: ConflictState::Open(Editions::Text {
            begins: 12,
            common: "Due in 14 days.\n".to_owned(),
            current: "Due in 10 days.\n".to_owned(),
            other: String::new(),
        }),
    }
}

fn settled(end: ConflictEnd) -> ConflictState {
    ConflictState::Settled {
        end,
        by: ALICE,
        at: at(70),
    }
}

async fn a_conflict_keeps_its_editions_until_it_is_settled(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    put_note(tx.as_mut(), A, &document(NOTE, "a.md", 801), "one").await;
    put_note(tx.as_mut(), A, &document(OTHER, "b.md", 802), "two").await;
    let mut first = conflict(901, NOTE, (801, 801));
    let second = conflict(902, OTHER, (802, 802));
    let third = conflict(903, NOTE, (801, 801));
    for one in [&first, &second, &third] {
        tx.insert_conflict(A, one).await.unwrap();
    }
    first.state = settled(ConflictEnd::Taken);
    tx.update_conflict(A, &first).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    assert_eq!(tx.conflict(A, first.id).await.unwrap(), Some(first.clone()));
    assert_eq!(tx.conflict(B, first.id).await.unwrap(), None);
    let open = ConflictFilter::default();
    let of_note = ConflictFilter {
        document: Some(NOTE),
        settled: false,
    };
    let every = ConflictFilter {
        document: Some(NOTE),
        settled: true,
    };
    for (filter, after, most, expected) in [
        (open, None, 9, vec![&second, &third]),
        (open, None, 1, vec![&second]),
        (open, Some(second.id), 9, vec![&third]),
        (of_note, None, 9, vec![&third]),
        (every, None, 9, vec![&first, &third]),
    ] {
        let found = tx.conflicts(A, filter, after, most).await.unwrap();
        assert!(
            found.iter().eq(expected),
            "{filter:?} after {after:?}: {found:?}"
        );
    }
    assert_eq!(tx.conflicts(B, open, None, 9).await.unwrap(), []);
}

async fn what_was_sent_is_kept_once_for_each_member_and_goes_with_an_erased_version(
    store: Arc<dyn Store>,
) {
    seed(&store).await;
    let note = document(NOTE, "a.md", 801);
    let key = |text: &str| SendingKey::parse(text).unwrap();
    let sending = |by, named: &str, version| DocumentSending {
        by,
        key: key(named),
        asked: digest(named.as_bytes()),
        document: NOTE,
        version: VersionId(version),
        conflicts: vec![ConflictId(902), ConflictId(901)],
    };
    let mut tx = store.begin().await.unwrap();
    put_note(tx.as_mut(), A, &note, "one").await;
    let second = version(802, &note, Some(801), b"two");
    let text = VersionContent::Text("two".to_owned());
    tx.insert_version(A, &second, text).await.unwrap();
    let alices = sending(ALICE, "k-1", 801);
    let bobs = sending(BOB, "k-1", 802);
    for one in [&alices, &bobs] {
        tx.insert_sending(A, one).await.unwrap();
    }
    let again = sending(ALICE, "k-1", 802);
    assert!(is_duplicate(tx.insert_sending(A, &again).await));
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    assert_eq!(
        tx.sending(A, ALICE, &key("k-1")).await.unwrap(),
        Some(alices)
    );
    assert_eq!(tx.sending(A, ALICE, &key("k-2")).await.unwrap(), None);
    let erased = BTreeSet::from([VersionId(801), VersionId(802)]);
    tx.erase_contents(A, NOTE, &erased).await.unwrap();
    assert_eq!(tx.sending(A, ALICE, &key("k-1")).await.unwrap(), None);
    assert_eq!(
        tx.sending(A, BOB, &key("k-1")).await.unwrap(),
        Some(bobs),
        "the latest version is not erased"
    );
}

async fn a_record_of_a_document_that_names_a_missing_one_fails_the_commit(store: Arc<dyn Store>) {
    seed(&store).await;
    let note = document(NOTE, "a.md", 801);
    let mut tx = store.begin().await.unwrap();
    put_note(tx.as_mut(), A, &note, "one").await;
    tx.commit().await.unwrap();
    let missing = document(OTHER, "b.md", 809);
    for n in 0..8 {
        let mut tx = store.begin().await.unwrap();
        match n {
            0 => put_note(tx.as_mut(), ProjectId(9), &missing, "of no project").await,
            1 => {
                let version = version(809, &missing, None, b"two");
                let text = VersionContent::Text("two".to_owned());
                tx.insert_version(A, &version, text).await.unwrap();
            }
            2 => {
                let by_dave = FormerPath {
                    moved_by: DAVE,
                    ..left(NOTE, "old.md", 801, true)
                };
                tx.put_former_path(A, &by_dave).await.unwrap();
            }
            3 => tx
                .put_link_left(A, NOTE, OTHER, &missing.path)
                .await
                .unwrap(),
            4 => {
                let conflict = conflict(901, NOTE, (801, 809));
                tx.insert_conflict(A, &conflict).await.unwrap();
            }
            5 => {
                let state = live_state(809, b"state");
                tx.put_live_state(A, NOTE, &state).await.unwrap();
            }
            6 => {
                let state = live_state(801, b"state");
                tx.put_live_state(A, NOTE, &state).await.unwrap();
                let by_dave = LiveEdit {
                    by: DAVE,
                    ..live_edit(1, 5)
                };
                tx.insert_live_edit(A, NOTE, by_dave).await.unwrap();
            }
            _ => {
                let sending = DocumentSending {
                    by: ALICE,
                    key: SendingKey::parse("k-1").unwrap(),
                    asked: digest(b"two"),
                    document: NOTE,
                    version: VersionId(809),
                    conflicts: Vec::new(),
                };
                tx.insert_sending(A, &sending).await.unwrap();
            }
        }
        assert!(tx.commit().await.is_err(), "record {n}");
    }
}

fn live_state(through: u64, state: &[u8]) -> LiveState {
    LiveState {
        mark: LiveMark {
            lineage: 51,
            through: VersionId(through),
            gathered: 0,
            writer: 61,
        },
        state: state.to_vec(),
    }
}

fn live_edit(number: u64, second: i64) -> LiveEdit {
    LiveEdit {
        number,
        by: BOB,
        at: at(second),
        change: vec![7; 10],
    }
}

/// Stores a note that somebody has open, with these edits of it.
async fn put_live(
    tx: &mut dyn Tx,
    project: ProjectId,
    note: &Document,
    edits: impl IntoIterator<Item = LiveEdit>,
) {
    put_note(tx, project, note, "one").await;
    let state = live_state(note.head.get(), b"state");
    tx.put_live_state(project, note.id, &state).await.unwrap();
    for edit in edits {
        tx.insert_live_edit(project, note.id, edit).await.unwrap();
    }
}

async fn what_is_written_live_is_kept_in_its_order_until_it_is_gathered(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    let (note, other) = (document(NOTE, "a.md", 801), document(OTHER, "b.md", 802));
    let edits = [live_edit(2, 5), live_edit(10, 6), live_edit(3, 7)];
    put_live(tx.as_mut(), A, &note, edits).await;
    put_live(tx.as_mut(), A, &other, [live_edit(1, 5)]).await;
    let again = tx.insert_live_edit(A, NOTE, live_edit(3, 8)).await;
    assert!(matches!(again, Err(StoreError::Duplicate)), "{again:?}");
    tx.commit().await.unwrap();

    let mut tx = store.begin().await.unwrap();
    let all = [live_edit(2, 5), live_edit(3, 7), live_edit(10, 6)];
    assert_eq!(tx.live_edits(A, NOTE).await.unwrap(), all);
    assert_eq!(tx.last_live_edit(A, NOTE).await.unwrap(), Some(10));
    assert_eq!(tx.documents_written_live(A).await.unwrap(), [NOTE, OTHER]);
    assert_eq!(tx.documents_written_live(B).await.unwrap(), []);
    tx.delete_live_edits(A, NOTE, 3).await.unwrap();
    assert_eq!(tx.live_edits(A, NOTE).await.unwrap(), [live_edit(10, 6)]);
    tx.delete_live_edits(A, NOTE, 10).await.unwrap();
    assert_eq!(tx.last_live_edit(A, NOTE).await.unwrap(), None);
    assert_eq!(tx.live_edits(A, OTHER).await.unwrap(), [live_edit(1, 5)]);

    let mut later = live_state(801, b"later");
    later.mark.gathered = 10;
    later.mark.writer = 62;
    tx.put_live_state(A, NOTE, &later).await.unwrap();
    assert_eq!(tx.live_state(A, NOTE).await.unwrap().unwrap(), later);
    assert_eq!(tx.live_mark(A, NOTE).await.unwrap(), Some(later.mark));
    assert_eq!(tx.live_mark(A, PICTURE).await.unwrap(), None);
    tx.insert_live_edit(A, NOTE, live_edit(11, 9))
        .await
        .unwrap();
    tx.delete_live_state(A, NOTE).await.unwrap();
    assert_eq!(tx.live_mark(A, NOTE).await.unwrap(), None);
    assert_eq!(tx.last_live_edit(A, NOTE).await.unwrap(), None);
    assert!(tx.live_mark(A, OTHER).await.unwrap().is_some());
    assert_eq!(tx.last_live_edit(A, OTHER).await.unwrap(), Some(1));
    tx.commit().await.unwrap();
}

async fn what_was_written_live_is_due_by_its_age_its_count_and_its_length(store: Arc<dyn Store>) {
    seed(&store).await;
    let mut tx = store.begin().await.unwrap();
    let edits = [live_edit(1, 100), live_edit(2, 200)];
    let note = document(NOTE, "a.md", 801);
    put_live(tx.as_mut(), A, &note, edits.clone()).await;
    let edits = edits.map(|edit| LiveEdit { by: DAVE, ..edit });
    put_live(tx.as_mut(), B, &document(OTHER, "a.md", 802), edits).await;
    let moved = Moved {
        at: at(100),
        to: None,
    };
    tx.set_project_moved(B, Some(&moved)).await.unwrap();
    tx.commit().await.unwrap();

    let mut tx = store.read().await.unwrap();
    let not_yet = LiveDue {
        quiet_since: at(199),
        begun_by: at(99),
        more_than: 2,
        longer_than: 20,
    };
    assert_eq!(tx.live_documents_due(not_yet).await.unwrap(), []);
    for due in [
        LiveDue {
            quiet_since: at(200),
            ..not_yet
        },
        LiveDue {
            begun_by: at(100),
            ..not_yet
        },
        LiveDue {
            more_than: 1,
            ..not_yet
        },
        LiveDue {
            longer_than: 19,
            ..not_yet
        },
    ] {
        assert_eq!(
            tx.live_documents_due(due).await.unwrap(),
            [(A, NOTE)],
            "{due:?}"
        );
    }
}

/// What a note says in its `n`th version: every one differs from the last in a line, a few are written anew.
fn text_of(n: u64) -> String {
    let lines = (0..60).map(|line| {
        let since = n - (n + line * 7) % 60 % n.max(1);
        format!("Rule {line} of edition {}, as of {since}.\n", n / 45)
    });
    lines.collect()
}

/// Every version of a long history says what it said when it was written, whether it is packed or not and
/// whichever of the others are erased.
async fn every_version_reads_as_it_was_written(
    store: Arc<dyn Store>,
    packing: Arc<dyn HistoryPacking>,
) {
    seed(&store).await;
    let note = document(NOTE, "a.md", 1);
    let mut texts: BTreeMap<u64, String> = BTreeMap::new();
    let mut tx = store.begin().await.unwrap();
    put_note(tx.as_mut(), A, &note, &text_of(1)).await;
    texts.insert(1, text_of(1));
    tx.commit().await.unwrap();
    for n in 2..=130 {
        let is_move = n % 10 == 0;
        let text = if is_move {
            texts[&(n - 1)].clone()
        } else {
            text_of(n)
        };
        let content = if is_move {
            VersionContent::AsBefore
        } else {
            VersionContent::Text(text.clone())
        };
        let mut tx = store.begin().await.unwrap();
        let next = version(n, &note, Some(n - 1), text.as_bytes());
        tx.insert_version(A, &next, content).await.unwrap();
        tx.commit().await.unwrap();
        texts.insert(n, text);
        // Some versions follow before the one before them is packed.
        if n % 3 == 0 {
            packing.pack_history(A, NOTE).await.unwrap();
        }
    }
    read_all(&store, &texts).await;

    let erased: BTreeSet<u64> = [1, 20, 21, 50, 99, 100, 101, 129, 130].into();
    let mut tx = store.begin().await.unwrap();
    let versions = erased.iter().copied().map(VersionId).collect();
    tx.erase_contents(A, NOTE, &versions).await.unwrap();
    tx.commit().await.unwrap();
    texts.retain(|n, _| *n == 130 || !erased.contains(n));
    read_all(&store, &texts).await;
    packing.pack_history(A, NOTE).await.unwrap();
    read_all(&store, &texts).await;
    let mut tx = store.read().await.unwrap();
    let gone = tx.version(A, VersionId(50)).await.unwrap().unwrap();
    assert_eq!(gone.content, None);
    assert_eq!(gone.size, u64::try_from(text_of(49).len()).unwrap());
}

/// Every version reads as these texts say, and one that is not among them has none.
async fn read_all(store: &Arc<dyn Store>, texts: &BTreeMap<u64, String>) {
    let mut tx = store.read().await.unwrap();
    for n in 1..=130 {
        let read = tx.version_text(A, VersionId(n)).await.unwrap();
        assert!(read.as_ref() == texts.get(&n), "version {n}: {read:?}");
    }
}

#[tokio::test]
async fn every_version_reads_as_it_was_written_in_memory() {
    let store = Arc::new(MemoryStore::default());
    every_version_reads_as_it_was_written(store.clone(), store).await;
}

#[tokio::test]
async fn every_version_reads_as_it_was_written_in_sqlite() {
    let dir = tempfile::tempdir().unwrap();
    let store = SqliteStore::open(&dir.path().join("yw.db")).await.unwrap();
    let store = Arc::new(store);
    every_version_reads_as_it_was_written(store.clone(), store).await;
}
