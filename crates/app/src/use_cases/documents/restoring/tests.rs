use super::super::ChangeOutcome;
use super::super::testing::{Base, path, refusal};
use super::*;

/// Brings the document back from its latest version.
fn asked(id: DocumentId, from: VersionId) -> RestoreDocumentInput {
    RestoreDocumentInput {
        document: DocumentAt::Id(id),
        from,
        version: None,
        to: None,
        run: None,
    }
}

async fn restore(base: &Base, input: RestoreDocumentInput) -> Result<RestoredDocument, AppError> {
    let restore = RestoreDocument::new(&base.env.deps);
    restore.execute(base.bob(), input).await
}

#[tokio::test]
async fn what_was_brought_back_already_is_not_brought_back_again() {
    for (row, is_removed, goes_back) in [
        ("a removed document", true, false),
        ("a removed document with an earlier text", true, true),
        ("an earlier text", false, true),
    ] {
        let base = Base::new().await;
        // The link is written in another way once it is back, so its text alone does not tell.
        let id = base.begin("Notes/a.md", "[x](x.md)\n").await;
        let first = base.document(id).await.head;
        base.put_at(base.alice(), id, "a.md").await.unwrap();
        base.overwrite(base.alice(), "a.md", id, "Two\n").await;
        if is_removed {
            base.remove(id).await;
        }
        let input = RestoreDocumentInput {
            version: goes_back.then_some(first),
            ..asked(id, base.document(id).await.head)
        };
        let done = restore(&base, input.clone()).await.unwrap().change;
        assert_eq!(done.outcome, ChangeOutcome::Written, "{row}");
        let text = if goes_back {
            "[x](Notes/x.md)\n"
        } else {
            "Two\n"
        };
        assert_eq!(base.text(id).await, text, "{row}");

        let again = restore(&base, input.clone()).await.unwrap().change;
        assert_eq!(again.outcome, ChangeOutcome::Unchanged, "{row}");
        assert_eq!(again.version, done.version, "{row}");

        base.overwrite(base.alice(), "a.md", id, "Three\n").await;
        if goes_back {
            let version = base.document(id).await.head;
            let path = path("a.md");
            let outdated = DocumentRefused::Outdated { path, version };
            assert_eq!(refusal(restore(&base, input).await), outdated, "{row}");
        }
        assert_eq!(base.text(id).await, "Three\n", "{row}");
    }
}

#[tokio::test]
async fn a_document_whose_path_was_taken_comes_back_at_another_one() {
    let base = Base::new().await;
    let id = base.begin("a.md", "One\n").await;
    base.remove(id).await;
    let other = base.begin("a.md", "Another\n").await;
    let index = base.begin("Index.md", "[[a]]\n").await;
    let from = base.document(id).await.head;

    let refused = restore(&base, asked(id, from)).await;
    let there = base.document(other).await;
    let (path_of, version) = (there.path, there.head);
    let exists = DocumentRefused::Exists {
        path: path_of,
        version,
    };
    assert_eq!(refusal(refused), exists);

    let input = RestoreDocumentInput {
        to: Some(path("b.md")),
        ..asked(id, from)
    };
    let back = restore(&base, input).await.unwrap().change;

    assert_eq!((back.document.id, back.document.path), (id, path("b.md")));
    assert_eq!(back.document.removed_at, None);
    let versions = base.versions(id).await;
    let causes: Vec<_> = versions.iter().map(|version| &version.cause).collect();
    let (restored, removed) = (VersionCause::Restored, VersionCause::Removed);
    assert_eq!(causes, [&restored, &removed, &VersionCause::Written]);
    // The links lead to the document that took the path.
    base.rewrite_links().await;
    assert_eq!(base.text(index).await, "[[a]]\n");
}

#[tokio::test]
async fn links_follow_a_document_that_comes_back_at_another_path_when_nobody_took_the_first() {
    let base = Base::new().await;
    let id = base.begin("a.md", "One\n").await;
    let index = base.begin("Index.md", "[[a]]\n").await;
    base.remove(id).await;
    let input = RestoreDocumentInput {
        to: Some(path("b.md")),
        ..asked(id, base.document(id).await.head)
    };
    restore(&base, input).await.unwrap();
    base.rewrite_links().await;
    assert_eq!(base.text(index).await, "[[b]]\n");
}

#[tokio::test]
async fn links_that_lead_to_another_document_than_when_the_text_was_written_are_named() {
    let base = Base::new().await;
    let gone = base.begin("Gone.md", "One\n").await;
    let kept = base.begin("Kept.md", "One\n").await;
    let moved = base.begin("Moved.md", "One\n").await;
    let text = "[[Gone]], [[Kept]], [[Moved]], [[Later]] and [[Notes]]\n";
    let id = base.begin("Notes.md", text).await;
    let first = base.document(id).await.head;
    base.overwrite(base.alice(), "Notes.md", id, "Nothing\n")
        .await;
    base.remove(gone).await;
    let taken = base.begin("Gone.md", "Another\n").await;
    let later = base.begin("Later.md", "One\n").await;
    base.put_at(base.alice(), moved, "Is.md").await.unwrap();
    base.rewrite_links().await;

    let input = RestoreDocumentInput {
        version: Some(first),
        ..asked(id, base.document(id).await.head)
    };
    let back = restore(&base, input).await.unwrap();

    let named: Vec<_> = back.led_elsewhere.iter().map(|place| place.id).collect();
    assert_eq!(named, [taken, later], "and not {kept} or {moved}");
    let text = "[[Gone]], [[Kept]], [[Is]], [[Later]] and [[Notes]]\n";
    assert_eq!(base.text(id).await, text);
}

#[tokio::test]
async fn a_file_gets_back_what_it_held_once() {
    let base = Base::new().await;
    let id = base.begin("a.png", "one").await;
    let first = base.versions(id).await.remove(0);
    base.overwrite(base.alice(), "a.png", id, "two").await;
    let input = RestoreDocumentInput {
        version: Some(first.id),
        ..asked(id, base.document(id).await.head)
    };
    restore(&base, input).await.unwrap();
    let latest = base.versions(id).await.remove(0);
    let went_back = VersionCause::WentBack { to: first.id };
    assert_eq!((latest.content, latest.cause), (first.content, went_back));
}

#[tokio::test]
async fn what_cannot_come_back_is_refused() {
    let base = Base::new().await;
    let id = base.begin("a.md", "One\n").await;
    let first = base.document(id).await.head;
    base.overwrite(base.alice(), "a.md", id, "Two\n").await;
    let other = base.begin("b.md", "Other\n").await;
    let of_other = base.document(other).await.head;
    let from = base.document(id).await.head;
    let went_back = |version| RestoreDocumentInput {
        version: Some(version),
        ..asked(id, from)
    };
    let to = |text: &str| Some(path(text));

    let not_removed = DocumentRefused::NotRemoved { path: path("a.md") };
    let input = RestoreDocumentInput {
        to: to("c.md"),
        ..asked(id, from)
    };
    assert_eq!(refusal(restore(&base, input).await), not_removed);
    let input = RestoreDocumentInput {
        to: to("c.md"),
        ..went_back(first)
    };
    assert_eq!(refusal(restore(&base, input).await), not_removed);

    let elsewhere = DocumentRefused::VersionElsewhere {
        version: of_other,
        path: path("b.md"),
    };
    let refused = restore(&base, went_back(of_other)).await;
    assert_eq!(refusal(refused), elsewhere);

    base.erase(id, first).await;
    let erased = DocumentRefused::TextErased { version: first };
    let refused = restore(&base, went_back(first)).await;
    assert_eq!(refusal(refused), erased);

    base.remove(id).await;
    let input = RestoreDocumentInput {
        to: to("a.txt"),
        ..asked(id, base.document(id).await.head)
    };
    let refused = refusal(restore(&base, input).await);
    assert_eq!(refused.code(), "kind_changed");
}
