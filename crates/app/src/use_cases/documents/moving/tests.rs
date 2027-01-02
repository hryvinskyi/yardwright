use yw_domain::document::DocumentAuthor;
use yw_domain::ids::DocumentId;

use super::super::testing::{Base, at, path, refusal};
use super::super::{ChangeOutcome, DocumentPlace, Naming};
use super::*;

/// The move that `who` asks for when they saw the version `from`.
async fn send(
    deps: &Dependencies,
    who: &Actor,
    [document, to]: [&str; 2],
    from: VersionId,
) -> Result<DocumentChange, AppError> {
    let input = MoveDocumentInput {
        document: at(document),
        to: path(to),
        from,
        run: None,
    };
    MoveDocument::new(deps).execute(who, input).await
}

#[tokio::test]
async fn a_move_sent_again_does_nothing_to_where_others_put_the_document_since() {
    let was = "a.md";
    let is = "b.md";
    for (since, is_outdated) in [
        (&[][..], false),
        // Another one lies at the old path now.
        (&["new"], false),
        (&["c.md"], true),
        (&[was], true),
        (&["c.md", is], false),
    ] {
        let base = Base::new().await;
        let id = base.begin(was, "One\n").await;
        let from = base.document(id).await.head;
        let deps = &base.env.deps;
        let done = send(deps, base.bob(), [was, is], from).await.unwrap();
        assert_eq!(done.outcome, ChangeOutcome::Written);
        base.rewrite_links().await;
        for step in since {
            if *step == "new" {
                base.begin(was, "Another\n").await;
            } else {
                base.put_at(base.alice(), id, step).await.unwrap();
                base.rewrite_links().await;
            }
        }
        let (document, versions) = (base.document(id).await, base.versions(id).await);

        let again = send(deps, base.bob(), [was, is], from).await;

        if is_outdated {
            let (path, version) = (document.path.clone(), document.head);
            let outdated = DocumentRefused::Outdated { path, version };
            assert_eq!(refusal(again), outdated, "{since:?}");
        } else {
            let again = again.unwrap();
            assert_eq!(again.outcome, ChangeOutcome::Unchanged, "{since:?}");
            assert_eq!(again.document, document, "{since:?}");
        }
        assert_eq!(base.versions(id).await, versions, "{since:?}");
    }
}

#[tokio::test]
async fn a_moved_document_keeps_its_history_and_says_where_it_lay() {
    let base = Base::new().await;
    let id = base.begin("Notes/a.md", "One\n").await;
    let from = base.document(id).await.head;
    base.overwrite(base.alice(), "Notes/a.md", id, "Two\n")
        .await;

    // What was written since is no hindrance.
    let deps = &base.env.deps;
    let moved = send(deps, base.bob(), ["Notes/a.md", "b.md"], from).await;

    let moved = moved.unwrap();
    assert_eq!(
        (moved.document.id, &moved.document.path),
        (id, &path("b.md"))
    );
    assert_eq!(base.text(id).await, "Two\n");
    let versions = base.versions(id).await;
    let told: Vec<_> = versions
        .iter()
        .map(|version| (version.cause.clone(), version.path.as_str().to_owned()))
        .collect();
    let written = |path: &str| (VersionCause::Written, path.to_owned());
    let is_moved = (VersionCause::Moved, "b.md".to_owned());
    assert_eq!(
        told,
        [is_moved, written("Notes/a.md"), written("Notes/a.md")]
    );
    let event = base.told().await.pop().unwrap();
    assert_eq!(
        (event.path, event.was),
        (path("b.md"), Some(path("Notes/a.md")))
    );
    assert_eq!(
        (event.version, event.cause, event.authors),
        (
            moved.version,
            Some(VersionCause::Moved),
            vec![DocumentAuthor::Member(base.bob().member)]
        )
    );
}

#[tokio::test]
async fn a_change_made_while_a_document_is_moved_is_not_lost() {
    let base = Base::new().await;
    let id = base.begin("a.md", "[x](x.md)\n").await;
    let from = base.document(id).await.head;
    let deps = base.meddled("a.md", 1);
    let moved = send(&deps, base.bob(), ["a.md", "Notes/a.md"], from).await;
    moved.unwrap();
    assert_eq!(base.text(id).await, "[x](../x.md)\n\nAlice, 1\n");
}

#[tokio::test]
async fn what_a_document_says_by_its_folder_leads_to_the_same_place_from_the_new_one() {
    let base = Base::new().await;
    base.begin("Guide/Near.md", "One\n").await;
    base.begin("Far.md", "One\n").await;
    let text = "[near](Near.md), [far](../Far.md), [[./Near]], [[Near]] and [self](a.md)\n\n\
        [outside](../../README.md), ![](img/view.png) and <https://example.com/Near.md>\n";
    let id = base.begin("Guide/a.md", text).await;

    base.put_at(base.alice(), id, "Archive/Old/a.md")
        .await
        .unwrap();

    let moved = "[near](../../Guide/Near.md), [far](../../Far.md), [[../../Guide/Near]], [[Near]] and [self](a.md)\n\n\
        [outside](../../../README.md), ![](../../Guide/img/view.png) and <https://example.com/Near.md>\n";
    assert_eq!(base.text(id).await, moved);
}

#[tokio::test]
async fn a_document_is_not_moved_onto_another_one_or_into_another_kind() {
    let base = Base::new().await;
    let id = base.begin("a.md", "One\n").await;
    let other = base.begin("b.md", "Two\n").await;
    let (path_of, version) = (path("b.md"), base.document(other).await.head);
    let exists = DocumentRefused::Exists {
        path: path_of,
        version,
    };
    let refused = base.put_at(base.alice(), id, "B.md").await;
    assert_eq!(refusal(refused), exists);
    let refused = base.put_at(base.alice(), id, "a.txt").await;
    let kind = DocumentRefused::KindChanged { path: path("a.md") };
    assert_eq!(refusal(refused), kind);
    base.remove(id).await;
    let refused = base.put_at(base.alice(), id, "c.md").await;
    assert_eq!(refusal(refused).code(), "document_removed");
    assert_eq!(base.versions(id).await.len(), 2);
}

#[tokio::test]
async fn a_path_that_differs_in_the_case_of_letters_only_is_the_same_place() {
    let base = Base::new().await;
    let id = base.begin("Plan.md", "One\n").await;
    base.begin("Index.md", "[[plan]]\n").await;
    let moved = base.put_at(base.alice(), id, "PLAN.md").await.unwrap();
    assert_eq!(moved.document.path.as_str(), "PLAN.md");
    let mut tx = base.env.deps.store.read().await.unwrap();
    let left = tx.rewriting_paths(base.env.project).await.unwrap();
    assert_eq!(left, []);
}

#[tokio::test]
async fn whoever_moves_a_document_learns_whom_the_new_name_and_the_old_one_mean() {
    let base = Base::new().await;
    let place = |id: DocumentId, text: &str| DocumentPlace {
        id,
        path: path(text),
    };
    let first = base.begin("A/Name.md", "One\n").await;
    let second = base.begin("B/Name.md", "Two\n").await;
    let third = base.begin("Other.md", "Three\n").await;
    let index = base.begin("Index.md", "[[Name]]\n").await;

    let moved = base.put_at(base.alice(), first, "C/Other.md").await;

    let moved = moved.unwrap();
    let (a, b) = (place(first, "C/Other.md"), place(second, "B/Name.md"));
    let c = place(third, "Other.md");
    let naming = Naming {
        others: vec![c.clone()],
        leads_to: Some(c),
        before: Vec::new(),
    };
    assert_eq!(moved.naming, Some(naming));
    // The old path means the first one still, so the name alone could be either of them.
    let left = Naming {
        others: vec![b.clone()],
        ..Naming::default()
    };
    assert_eq!(moved.left_name, Some(left));

    base.rewrite_links().await;
    assert_eq!(base.text(index).await, "[[Name]]\n");
    let back = base.put_at(base.alice(), second, "Name.md").await.unwrap();
    let naming = back.naming.unwrap();
    assert_eq!((naming.others, naming.before), (Vec::new(), vec![a]));
    assert_eq!(naming.leads_to, Some(place(second, "Name.md")));
    assert_eq!(back.left_name, None);
}

#[tokio::test]
async fn a_file_that_moves_is_not_kept_twice() {
    let base = Base::new().await;
    let id = base.begin("View.png", "a picture").await;
    base.put_at(base.alice(), id, "img/View.png").await.unwrap();
    let mut tx = base.env.deps.store.read().await.unwrap();
    let size = tx.files_size(base.env.project).await.unwrap();
    assert_eq!(size, 9);
    drop(tx);
    let versions = base.versions(id).await;
    let [moved, first] = &versions[..] else {
        panic!("two versions: {versions:?}");
    };
    assert_eq!((&moved.content, moved.size), (&first.content, first.size));
}
