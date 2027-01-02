use yw_domain::document::{ConflictEnd, ConflictState, DocumentAuthor, DocumentConflict, Editions};
use yw_domain::ids::{ConflictId, DocumentId};

use super::super::ChangeOutcome;
use super::super::conflicts::{SettleConflictInput, SettleDocumentConflict};
use super::super::restoring::{RestoreDocument, RestoreDocumentInput};
use super::super::testing::{Base, refusal};
use super::*;

const SPEC: &str = "One\n\nTwo\n\nThree\n";

fn input(base: &Base, id: DocumentId, from: MadeFrom) -> RejoinDocumentInput {
    RejoinDocumentInput {
        document: DocumentAt::Id(id),
        from,
        key: base.new_key(),
        accepts_loss: false,
        run: None,
    }
}

/// Bob comes back with this.
async fn sent(
    base: &Base,
    input: &RejoinDocumentInput,
    text: &str,
) -> Result<DocumentChange, AppError> {
    let rejoin = RejoinDocument::new(&base.env.deps);
    let text = text.to_owned();
    rejoin.execute(base.bob(), input.clone(), text).await
}

fn of_spec() -> MadeFrom {
    MadeFrom::Text(SPEC.to_owned())
}

async fn settle(
    base: &Base,
    conflict: ConflictId,
    end: ConflictEnd,
) -> Result<DocumentChange, AppError> {
    let run = None;
    let input = SettleConflictInput { conflict, end, run };
    let settle = SettleDocumentConflict::new(&base.env.deps);
    settle.execute(base.alice(), input).await
}

async fn bring_back(base: &Base, id: DocumentId) {
    let input = RestoreDocumentInput {
        document: DocumentAt::Id(id),
        from: base.document(id).await.head,
        version: None,
        to: None,
        run: None,
    };
    let restore = RestoreDocument::new(&base.env.deps);
    restore.execute(base.alice(), input).await.unwrap();
}

/// A note that alice removed while bob wrote into it, and the conflict that came of that.
async fn removed(base: &Base) -> (DocumentId, DocumentConflict) {
    let id = base.begin("a.md", SPEC).await;
    base.remove(id).await;
    let text = SPEC.replace("Two", "Two, his");
    let done = sent(base, &input(base, id, of_spec()), &text).await;
    (id, done.unwrap().conflicts.remove(0))
}

#[tokio::test]
async fn what_was_written_apart_goes_in_by_paragraphs_and_only_once() {
    let base = Base::new().await;
    let id = base.begin("a.md", SPEC).await;
    let first = base.document(id).await.head;
    let hers = SPEC.replace("One", "One, hers");
    base.overwrite(base.alice(), "a.md", id, &hers).await;
    let his = "One, his\r\n\r\nTwo\r\n\r\nThree, his\r\n";

    for from in [of_spec(), MadeFrom::Version(first)] {
        let input = input(&base, id, from);
        let done = sent(&base, &input, his).await.unwrap();
        assert_eq!(base.text(id).await, hers.replace("Three", "Three, his"));
        let ConflictState::Open(Editions::Text { current, other, .. }) = &done.conflicts[0].state
        else {
            panic!("{done:?}");
        };
        assert_eq!([current.trim(), other.trim()], ["One, hers", "One, his"]);

        let versions = base.versions(id).await.len();
        let again = sent(&base, &input, his).await.unwrap();
        assert_eq!(
            (again.outcome, again.version, again.conflicts),
            (ChangeOutcome::Existing, done.version, done.conflicts)
        );
        assert_eq!(base.versions(id).await.len(), versions);
    }
}

#[tokio::test]
async fn a_text_of_which_nothing_is_known_waits_beside_the_one_that_is_there() {
    let base = Base::new().await;
    let id = base.begin("a.md", SPEC).await;
    let first = base.document(id).await.head;
    base.overwrite(base.alice(), "a.md", id, "Hers\n").await;
    base.erase(id, first).await;

    for from in [MadeFrom::Unknown, MadeFrom::Version(first)] {
        let same = sent(&base, &input(&base, id, from.clone()), "Hers\n").await;
        assert_eq!(same.unwrap().conflicts, []);
        let done = sent(&base, &input(&base, id, from), "His\n").await.unwrap();
        assert_eq!(base.text(id).await, "Hers\n");
        let whole = Editions::Text {
            begins: 0,
            common: String::new(),
            current: "Hers\n".to_owned(),
            other: "His\n".to_owned(),
        };
        assert_eq!(done.conflicts[0].state, ConflictState::Open(whole));
    }
    let conflict = base.conflicts(id).await.remove(0).id;
    settle(&base, conflict, ConflictEnd::Taken).await.unwrap();
    assert_eq!(base.text(id).await, "His\n");
}

#[tokio::test]
async fn what_was_written_into_a_removed_note_is_kept_and_brings_it_back() {
    let base = Base::new().await;
    let (id, conflict) = removed(&base).await;
    assert!(base.document(id).await.removed_at.is_some());
    let nothing_new = sent(&base, &input(&base, id, of_spec()), SPEC).await;
    assert_eq!(nothing_new.unwrap().conflicts, []);
    let other = base.begin("a.md", "Another\n").await;

    let taken = settle(&base, conflict.id, ConflictEnd::Taken).await;
    assert_eq!(refusal(taken).code(), "document_exists");
    assert_eq!(base.conflicts(id).await, std::slice::from_ref(&conflict));
    base.remove(other).await;
    let done = settle(&base, conflict.id, ConflictEnd::Taken).await;

    assert_eq!(done.unwrap().document.removed_at, None);
    assert_eq!(base.text(id).await, SPEC.replace("Two", "Two, his"));
    let latest = base.versions(id).await.remove(0);
    let both = [base.bob(), base.alice()].map(|who| DocumentAuthor::Member(who.member));
    let of = conflict.id;
    assert_eq!(latest.authors, both);
    assert_eq!(latest.cause, VersionCause::Settled { conflict: of });
    assert_eq!(base.told().await.pop().unwrap().settled, [of]);
    let end = base.conflicts(id).await.remove(0).state;
    assert!(matches!(
        end,
        ConflictState::Settled {
            end: ConflictEnd::Taken,
            ..
        }
    ));
}

#[tokio::test]
async fn what_was_written_into_a_note_that_is_back_goes_onto_what_it_says() {
    for (hers, expected) in [
        ("Three, hers", Some("One\n\nTwo, his\n\nThree, hers\n")),
        ("Two, hers", None),
    ] {
        let base = Base::new().await;
        let (id, conflict) = removed(&base).await;
        bring_back(&base, id).await;
        let (word, _) = hers.split_once(',').unwrap();
        let text = SPEC.replace(word, hers);
        base.overwrite(base.alice(), "a.md", id, &text).await;

        let taken = settle(&base, conflict.id, ConflictEnd::Taken).await;

        match expected {
            Some(expected) => {
                taken.unwrap();
                assert_eq!(base.text(id).await, expected);
            }
            None => assert_eq!(refusal(taken), DocumentRefused::PlaceChanged),
        }
    }
}

#[tokio::test]
async fn a_removed_note_does_not_come_back_longer_than_a_note_may_be() {
    let base = Base::new().await;
    let id = base.begin("a.md", SPEC).await;
    base.remove(id).await;
    let long = SPEC.replace("Two", &"Two ".repeat(300_000));
    // What the sender says it was made from can be as long, and is no measure.
    let from = MadeFrom::Text(format!("{long}\n\nFour\n"));
    let kept = sent(&base, &input(&base, id, from), &long).await;
    let conflict = kept.unwrap().conflicts.remove(0);

    let taken = settle(&base, conflict.id, ConflictEnd::Taken).await;

    assert_eq!(refusal(taken).code(), "document_too_large");
    assert_eq!(base.conflicts(id).await, [conflict]);
}

#[tokio::test]
async fn a_lost_answer_is_given_again_once_the_document_is_removed() {
    let base = Base::new().await;
    let id = base.begin("a.md", SPEC).await;
    let input = input(&base, id, of_spec());
    let his = SPEC.replace("Two", "Two, his");
    let done = sent(&base, &input, &his).await.unwrap();
    base.remove(id).await;

    let again = sent(&base, &input, &his).await.unwrap();

    assert_eq!(
        (again.outcome, again.version),
        (ChangeOutcome::Existing, done.version)
    );
    assert_eq!(base.conflicts(id).await, []);
}

#[tokio::test]
async fn a_file_takes_no_text_of_somebody_who_was_away() {
    let base = Base::new().await;
    let file = base.write(base.alice(), "a.png", None, "x").await.unwrap();
    let refused = sent(&base, &input(&base, file.document.id, of_spec()), "y").await;
    assert_eq!(refusal(refused).code(), "not_a_note");
}

#[tokio::test]
async fn what_a_document_has_no_room_for_waits_beside_it() {
    let base = Base::new().await;
    let long = |words: &str| format!("One\n\n{words}\n\n{}\n", "x".repeat(1024 * 1024 - 300));
    let text = long("Two");
    let id = base.begin("a.md", &text).await;
    let hers = text.replace("One", &"Hers ".repeat(50));
    base.overwrite(base.alice(), "a.md", id, &hers).await;
    let his = text.replace("Two", &"His ".repeat(60));

    let from = MadeFrom::Text(text.clone());
    let done = sent(&base, &input(&base, id, from), &his).await.unwrap();
    assert_eq!(base.text(id).await, hers);
    let ConflictState::Open(Editions::Text { current, other, .. }) = &done.conflicts[0].state
    else {
        panic!("{:?}", done.conflicts);
    };
    assert_eq!((current, other), (&hers, &his));
}
