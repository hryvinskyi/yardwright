use yw_domain::document::ConflictState;

use super::super::testing::{Base, refusal};
use super::*;

async fn erase(
    base: &Base,
    who: &Actor,
    document: DocumentId,
    versions: &[VersionId],
) -> Result<ErasedTexts, AppError> {
    let input = EraseDocumentTextsInput {
        document: DocumentAt::Id(document),
        versions: versions.iter().copied().collect(),
    };
    let erase = EraseDocumentTexts::new(&base.env.deps);
    erase.execute(who, input).await
}

#[tokio::test]
async fn an_admin_erases_a_text_and_learns_where_it_is_kept_still() {
    let base = Base::new().await;
    let id = base.begin("a.md", "One\n").await;
    let first = base.document(id).await.head;
    base.overwrite(base.alice(), "a.md", id, "One, hers\n")
        .await;
    let second = base.document(id).await.head;
    let his = base.write(base.bob(), "a.md", Some(first), "One, his\n");
    let conflict = his.await.unwrap().conflicts.remove(0);
    base.overwrite(base.alice(), "a.md", id, "Two\n").await;
    base.begin("b.md", "One\n").await;
    let versions = base.versions(id).await.len();

    let refused = erase(&base, base.bob(), id, &[first]).await;
    assert!(matches!(refused, Err(AppError::Forbidden)), "{refused:?}");

    let done = erase(&base, base.alice(), id, &[first]).await.unwrap();

    let expected = ErasedTexts {
        erased: BTreeSet::from([first]),
        held_elsewhere: 1,
        conflicts: vec![conflict.id],
    };
    assert_eq!(done, expected);
    let project = base.env.project;
    let mut tx = base.env.deps.store.read().await.unwrap();
    assert_eq!(tx.version_text(project, first).await.unwrap(), None);
    let next = tx.version_text(project, second).await.unwrap();
    assert_eq!(next.as_deref(), Some("One, hers\n"));
    drop(tx);
    assert_eq!(base.versions(id).await.len(), versions);
    let open = base.conflicts(id).await.remove(0);
    assert!(matches!(open.state, ConflictState::Open(_)));

    let again = erase(&base, base.alice(), id, &[first]).await.unwrap();
    assert_eq!(
        (again.erased, again.conflicts),
        (BTreeSet::new(), done.conflicts)
    );
}

#[tokio::test]
async fn an_erased_file_is_gone_unless_another_version_holds_it() {
    let base = Base::new().await;
    let id = base.begin("a.png", "one").await;
    let first = base.versions(id).await.remove(0);
    base.put_at(base.alice(), id, "b.png").await.unwrap();
    let moved = base.document(id).await.head;
    base.overwrite(base.alice(), "b.png", id, "two").await;
    let digest = first.content.unwrap();
    let file = async || {
        let mut tx = base.env.deps.store.read().await.unwrap();
        tx.document_file(base.env.project, &digest).await.unwrap()
    };

    let done = erase(&base, base.alice(), id, &[first.id]).await.unwrap();
    assert_eq!(done.held_elsewhere, 1);
    assert!(file().await.is_some());

    let done = erase(&base, base.alice(), id, &[moved]).await.unwrap();
    assert_eq!(done.held_elsewhere, 0);
    assert_eq!(file().await, None);
}

#[tokio::test]
async fn the_latest_version_and_those_of_others_are_not_erased_nor_what_is_named_beside_them() {
    let base = Base::new().await;
    let id = base.begin("a.md", "One\n").await;
    let first = base.document(id).await.head;
    base.overwrite(base.alice(), "a.md", id, "Two\n").await;
    let latest = base.document(id).await.head;
    let other = base.begin("b.md", "Other\n").await;
    let of_other = base.document(other).await.head;
    for (version, code) in [(latest, "version_latest"), (of_other, "version_elsewhere")] {
        let refused = erase(&base, base.alice(), id, &[first, version]).await;
        assert_eq!(refusal(refused).code(), code);
    }
    let unknown = erase(&base, base.alice(), id, &[first, VersionId(u64::MAX)]).await;
    assert!(matches!(unknown, Err(AppError::NotFound(_))), "{unknown:?}");
    let mut tx = base.env.deps.store.read().await.unwrap();
    let text = tx.version_text(base.env.project, first).await.unwrap();
    assert_eq!(text.as_deref(), Some("One\n"));
}
