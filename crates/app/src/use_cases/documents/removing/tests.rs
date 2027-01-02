use yw_domain::document::DocumentAuthor;

use super::super::ChangeOutcome;
use super::super::testing::{Base, at, path, refusal};
use super::*;

async fn send(base: &Base, document: &str, from: VersionId) -> Result<DocumentChange, AppError> {
    let input = RemoveDocumentInput {
        document: at(document),
        from,
        run: None,
    };
    let remove = RemoveDocument::new(&base.env.deps);
    remove.execute(base.bob(), input).await
}

#[tokio::test]
async fn a_removal_sent_again_leaves_the_document_that_lies_there_since() {
    let base = Base::new().await;
    let id = base.begin("a.md", "One\n").await;
    let from = base.document(id).await.head;
    let done = send(&base, "a.md", from).await.unwrap();
    assert_eq!(done.outcome, ChangeOutcome::Written);
    let other = base.begin("a.md", "Another\n").await;

    let again = send(&base, "a.md", from).await.unwrap();

    assert_eq!(
        (again.outcome, again.document.id),
        (ChangeOutcome::Unchanged, id)
    );
    assert_eq!(base.document(other).await.removed_at, None);
    assert_eq!(base.versions(id).await.len(), 2);
}

#[tokio::test]
async fn a_removed_document_keeps_its_history_and_frees_its_path() {
    let base = Base::new().await;
    let id = base.begin("Notes/a.md", "One\n").await;
    let namesake = base.begin("a.md", "Two\n").await;
    let from = base.document(id).await.head;

    let done = send(&base, "Notes/a.md", from).await.unwrap();

    assert_eq!(done.document.removed_at, Some(base.env.now()));
    let left = done.left_name.unwrap();
    assert_eq!(left.leads_to.map(|place| place.id), Some(namesake));
    let versions = base.versions(id).await;
    let latest = versions.first().unwrap();
    assert_eq!(
        (&latest.cause, latest.previous, &latest.content),
        (&VersionCause::Removed, Some(from), &versions[1].content)
    );
    let event = base.told().await.pop().unwrap();
    assert_eq!(
        (event.version, event.cause),
        (latest.id, Some(VersionCause::Removed))
    );
    assert_eq!(event.authors, [DocumentAuthor::Member(base.bob().member)]);
    let written = base.write(base.bob(), "Notes/a.md", None, "Another\n");
    assert_ne!(written.await.unwrap().document.id, id);
}

#[tokio::test]
async fn a_document_that_was_changed_since_is_not_removed() {
    let base = Base::new().await;
    let id = base.begin("a.md", "One\n").await;
    let from = base.document(id).await.head;
    base.overwrite(base.alice(), "a.md", id, "Two\n").await;
    let refused = send(&base, "a.md", from).await;
    let version = base.document(id).await.head;
    let path = path("a.md");
    assert_eq!(
        refusal(refused),
        DocumentRefused::Outdated { path, version }
    );
    assert_eq!(base.document(id).await.removed_at, None);
}
