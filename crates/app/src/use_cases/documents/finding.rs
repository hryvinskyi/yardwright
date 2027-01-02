//! Which document a request means, and whose a name is.

use std::collections::BTreeSet;

use yw_domain::document::{ContentDigest, Document, DocumentPath, DocumentVersion, NameKey};
use yw_domain::ids::VersionId;

use super::meaning::directory_of;
use crate::error::{AppError, DocumentRefused, Missing};
use crate::ports::{StoreError, StoreResult};
use crate::records::{DocumentAt, DocumentsWithPaths};
use crate::work::Work;

/// What is wrong with a store that lacks something another record of it names.
pub(super) fn lacks(what: &str, id: impl std::fmt::Display) -> AppError {
    AppError::Store(StoreError::Corrupt {
        what: format!("{what} {id} is not stored"),
    })
}

/// Every document that has or had the name in `path`.
pub(super) async fn named(work: &mut Work, path: &DocumentPath) -> StoreResult<DocumentsWithPaths> {
    let project = work.project_id();
    let names: BTreeSet<NameKey> = BTreeSet::from([path.name_key()]);
    work.documents_named(project, &names).await
}

/// The document that is meant: by its path, also by one that it has left, or by its id.
///
/// # Errors
/// [`AppError::NotFound`] when there is none; [`DocumentRefused::Removed`] when it is removed.
pub(super) async fn found(work: &mut Work, at: &DocumentAt) -> Result<Document, AppError> {
    present(ever_found(work, at).await?)
}

/// The same, whether the document is removed or not: of several removed ones that lay at the path, the one that
/// was there last.
///
/// # Errors
/// [`AppError::NotFound`] when there is none.
pub(super) async fn ever_found(work: &mut Work, at: &DocumentAt) -> Result<Document, AppError> {
    let project = work.project_id();
    let document = match at {
        DocumentAt::Id(id) => work.document(project, *id).await?,
        DocumentAt::Path(path) => {
            let mut named = named(work, path).await?;
            let there = directory_of(&named).document_at(path);
            named.documents.retain(|document| match there {
                Some(there) => document.id == there,
                None => document.removed_at.is_some() && document.path.key() == path.key(),
            });
            named.documents.into_iter().max_by_key(|one| one.head)
        }
    };
    document.ok_or_else(|| AppError::NotFound(Missing::Document(at.clone())))
}

/// The version from which a change goes out, and its document.
///
/// # Errors
/// [`AppError::NotFound`] for a version that does not exist; [`DocumentRefused::VersionElsewhere`] when `at`
/// is another document; [`DocumentRefused::Removed`] when the document is removed.
pub(super) async fn of_version(
    work: &mut Work,
    at: &DocumentAt,
    from: VersionId,
) -> Result<(Document, DocumentVersion), AppError> {
    let (document, version) = ever_of_version(work, at, from).await?;
    Ok((present(document)?, version))
}

/// The same, whether the document is removed or not.
///
/// # Errors
/// [`AppError::NotFound`] for a version that does not exist; [`DocumentRefused::VersionElsewhere`] when `at`
/// is another document.
pub(super) async fn ever_of_version(
    work: &mut Work,
    at: &DocumentAt,
    from: VersionId,
) -> Result<(Document, DocumentVersion), AppError> {
    let project = work.project_id();
    let version = work.version(project, from).await?;
    let version = version.ok_or(AppError::NotFound(Missing::DocumentVersion(from)))?;
    let document = work.document(project, version.document).await?;
    let document = document.ok_or_else(|| lacks("the document", version.document))?;
    let is_meant = match at {
        DocumentAt::Id(id) => *id == document.id,
        DocumentAt::Path(path) => {
            let key = path.key();
            let mut former = named(work, path).await?.former.into_iter();
            [&document.path, &version.path]
                .map(DocumentPath::key)
                .contains(&key)
                || former.any(|one| one.document == document.id && one.path.key() == key)
        }
    };
    if !is_meant {
        let path = document.path;
        return Err(DocumentRefused::VersionElsewhere {
            version: from,
            path,
        }
        .into());
    }
    Ok((document, version))
}

/// The document, when it is not removed.
///
/// # Errors
/// [`DocumentRefused::Removed`] when it is.
pub(super) fn present(document: Document) -> Result<Document, AppError> {
    if document.removed_at.is_some() {
        return Err(DocumentRefused::Removed {
            path: document.path,
            version: document.head,
        }
        .into());
    }
    Ok(document)
}

/// The latest version of a document, and the digest of what it holds, which is never erased.
pub(super) async fn latest(
    work: &mut Work,
    document: &Document,
) -> Result<(DocumentVersion, ContentDigest), AppError> {
    let project = work.project_id();
    let latest = work.version(project, document.head).await?;
    let latest = latest.ok_or_else(|| lacks("the version", document.head))?;
    let digest = latest.content.clone();
    let digest = digest.ok_or_else(|| lacks("the content of the version", document.head))?;
    Ok((latest, digest))
}

/// The text of the latest version of a note.
pub(super) async fn latest_text(work: &mut Work, document: &Document) -> Result<String, AppError> {
    let project = work.project_id();
    let text = work.version_text(project, document.head).await?;
    text.ok_or_else(|| lacks("the text of the version", document.head))
}
