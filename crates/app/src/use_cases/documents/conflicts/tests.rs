use yw_domain::document::DocumentAuthor;
use yw_domain::ids::{DocumentId, VersionId};
use yw_notes::Edit;

use super::super::ChangeOutcome;
use super::super::testing::{Base, paragraph, refusal};
use super::*;

/// Alice and Bob made these of `begun`, and Alice was the first.
async fn two_editions(
    base: &Base,
    path: &str,
    [begun, hers, his]: [&str; 3],
) -> (DocumentId, VersionId, DocumentConflict) {
    let made = base.write(base.alice(), path, None, begun).await.unwrap();
    let from = Some(made.version);
    base.write(base.alice(), path, from, hers).await.unwrap();
    let his = base.write(base.bob(), path, from, his).await.unwrap();
    let conflict = his.conflicts.into_iter().next().unwrap();
    (made.document.id, made.version, conflict)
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

#[tokio::test]
async fn an_edition_that_is_taken_stands_in_the_place_of_the_other_one() {
    for (row, editions, since, taken) in [
        (
            "a paragraph",
            ["One\n\nTwo\n", "One, hers\n\nTwo\n", "One, his\n\nTwo\n"],
            "One, hers\n\nTwo\n\nThree\n",
            "One, his\n\nTwo\n\nThree\n",
        ),
        (
            "a paragraph that one of them removed",
            [
                "One\n\nTwo\n\nThree\n",
                "One\n\nThree\n",
                "One\n\nTwo, his\n\nThree\n",
            ],
            "One\n\nThree, later\n",
            "One\n\nTwo, his\n\nThree, later\n",
        ),
        (
            "a key of the metadata",
            [
                "---\nstate: new\nby: a\n---\nOne\n",
                "---\nstate: hers\nby: a\n---\nOne\n",
                "---\nstate: his\nby: a\n---\nOne\n",
            ],
            "---\nstate: hers\nby: a\n---\nOne\n\nTwo\n",
            "---\nstate: his\nby: a\n---\nOne\n\nTwo\n",
        ),
    ] {
        let base = Base::new().await;
        let (id, _, conflict) = two_editions(&base, "a.md", editions).await;
        let head = base.document(id).await.head;
        let since = base.write(base.alice(), "a.md", Some(head), since).await;
        let since = since.unwrap();

        let done = settle(&base, conflict.id, ConflictEnd::Taken).await;

        let done = done.unwrap_or_else(|refused| panic!("{row}: {refused}"));
        assert_eq!(done.outcome, ChangeOutcome::Written, "{row}");
        assert_eq!(base.text(id).await, taken, "{row}");
        let versions = base.versions(id).await;
        let version = versions.first().unwrap();
        assert_eq!(
            (version.id, version.previous),
            (done.version, Some(since.version))
        );
        let both = [base.bob(), base.alice()].map(|who| DocumentAuthor::Member(who.member));
        assert_eq!(version.authors, both, "{row}");
        let conflict = conflict.id;
        assert_eq!(version.cause, VersionCause::Settled { conflict }, "{row}");
        let told = base.told().await;
        let told = told.last().unwrap();
        assert_eq!(
            (told.version, &told.settled),
            (done.version, &vec![conflict])
        );

        let again = settle(&base, conflict, ConflictEnd::Taken).await.unwrap();
        assert_eq!(again.outcome, ChangeOutcome::Unchanged, "{row}");
        assert_eq!(base.versions(id).await, versions, "{row}");
        let end = ConflictEnd::Taken;
        let other = settle(&base, conflict, ConflictEnd::Dropped).await;
        assert_eq!(refusal(other), DocumentRefused::ConflictSettled { end });
    }
}

#[tokio::test]
async fn an_edition_that_is_dropped_leaves_the_document_as_it_is() {
    let base = Base::new().await;
    let editions = ["One\n", "One, hers\n", "One, his\n"];
    let (id, from, conflict) = two_editions(&base, "a.md", editions).await;
    let versions = base.versions(id).await;

    let done = settle(&base, conflict.id, ConflictEnd::Dropped)
        .await
        .unwrap();

    assert_eq!(done.outcome, ChangeOutcome::Unchanged);
    assert_eq!(base.versions(id).await, versions);
    let told = base.told().await;
    let told = told.last().unwrap();
    assert_eq!((&told.cause, &told.settled), (&None, &vec![conflict.id]));

    // The same edition that comes with another request is a conflict of its own.
    let again = base.write(base.bob(), "a.md", Some(from), "One, his\n");
    let again = again.await.unwrap();
    let states = base.conflicts(id).await.into_iter();
    let states: Vec<_> = states
        .map(|one| (one.id, matches!(one.state, ConflictState::Open(_))))
        .collect();
    assert_eq!(
        states,
        [(conflict.id, false), (again.conflicts[0].id, true)]
    );
}

#[tokio::test]
async fn an_edition_whose_place_was_changed_since_is_not_taken() {
    let base = Base::new().await;
    let editions = ["One\n", "One, hers\n", "One, his\n"];
    let (id, _, conflict) = two_editions(&base, "a.md", editions).await;
    let edits = vec![Edit::Replace {
        paragraph: paragraph("One, hers\n", 0),
        text: "One, later".to_owned(),
    }];
    base.edit(base.alice(), "a.md", edits).await.unwrap();

    let taken = settle(&base, conflict.id, ConflictEnd::Taken).await;
    assert_eq!(refusal(taken), DocumentRefused::PlaceChanged);
    assert_eq!(base.conflicts(id).await, std::slice::from_ref(&conflict));

    let version = conflict.against;
    base.erase(id, version).await;
    let taken = settle(&base, conflict.id, ConflictEnd::Taken).await;
    assert_eq!(refusal(taken), DocumentRefused::TextErased { version });
    base.remove(id).await;
    let taken = settle(&base, conflict.id, ConflictEnd::Taken).await;
    assert_eq!(refusal(taken).code(), "document_removed");
    settle(&base, conflict.id, ConflictEnd::Dropped)
        .await
        .unwrap();
}

#[tokio::test]
async fn an_edition_is_taken_into_what_others_made_of_the_text_meanwhile() {
    let base = Base::new().await;
    let editions = ["One\n\nTwo\n", "One, hers\n\nTwo\n", "One, his\n\nTwo\n"];
    let (id, _, conflict) = two_editions(&base, "a.md", editions).await;
    let settle = SettleDocumentConflict::new(&base.meddled("a.md", 1));
    let input = SettleConflictInput {
        conflict: conflict.id,
        end: ConflictEnd::Taken,
        run: None,
    };
    settle.execute(base.alice(), input).await.unwrap();
    assert_eq!(base.text(id).await, "One, his\n\nTwo\n\nAlice, 1\n");
}

#[tokio::test]
async fn a_file_is_taken_only_in_place_of_the_one_it_stood_against() {
    let editions = ["one", "hers", "his"];
    let base = Base::new().await;
    let (id, _, conflict) = two_editions(&base, "a.png", editions).await;
    settle(&base, conflict.id, ConflictEnd::Taken)
        .await
        .unwrap();
    let ConflictState::Open(Editions::File { other }) = &conflict.state else {
        panic!("a file: {conflict:?}");
    };
    let versions = base.versions(id).await;
    let held = versions.first().and_then(|version| version.content.clone());
    assert_eq!(held.as_ref(), Some(other));

    let base = Base::new().await;
    let (id, _, conflict) = two_editions(&base, "a.png", editions).await;
    let head = Some(base.document(id).await.head);
    base.write(base.alice(), "a.png", head, "later")
        .await
        .unwrap();
    let taken = settle(&base, conflict.id, ConflictEnd::Taken).await;
    assert_eq!(refusal(taken), DocumentRefused::PlaceChanged);
    settle(&base, conflict.id, ConflictEnd::Dropped)
        .await
        .unwrap();
    let mut tx = base.env.deps.store.read().await.unwrap();
    let left = tx.document_file(base.env.project, other).await.unwrap();
    assert_eq!(left, None);
}
