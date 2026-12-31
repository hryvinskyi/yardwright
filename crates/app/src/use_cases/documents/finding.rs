//! Which document a request means, and whose a name is.

use std::collections::BTreeSet;

use yw_domain::document::{
    Directory, Document, DocumentPath, DocumentVersion, Leads, LinkForm, PathTaken, Target,
};
use yw_domain::ids::{DocumentId, VersionId};

use super::{DocumentPlace, Naming};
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
async fn named(work: &mut Work, path: &DocumentPath) -> StoreResult<DocumentsWithPaths> {
    let project = work.project_id();
    let names = BTreeSet::from([path.name_key()]);
    work.documents_named(project, &names).await
}

/// The document that is meant: by its path, also by one that it has left, or by its id.
///
/// # Errors
/// [`AppError::NotFound`] when there is none; [`DocumentRefused::Removed`] when it is removed.
pub(super) async fn found(work: &mut Work, at: &DocumentAt) -> Result<Document, AppError> {
    let project = work.project_id();
    let document = match at {
        DocumentAt::Id(id) => work.document(project, *id).await?,
        DocumentAt::Path(path) => {
            let mut named = named(work, path).await?;
            let there = Directory::of(&named.documents, &named.former).document_at(path);
            named.documents.retain(|document| match there {
                Some(there) => document.id == there,
                None => document.removed_at.is_some() && document.path.key() == path.key(),
            });
            named.documents.into_iter().max_by_key(|one| one.head)
        }
    };
    present(document.ok_or_else(|| AppError::NotFound(Missing::Document(at.clone())))?)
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
    Ok((present(document)?, version))
}

fn present(document: Document) -> Result<Document, AppError> {
    if document.removed_at.is_some() {
        return Err(DocumentRefused::Removed {
            path: document.path,
            version: document.head,
        }
        .into());
    }
    Ok(document)
}

/// The text of the latest version of a note.
pub(super) async fn latest_text(work: &mut Work, document: &Document) -> Result<String, AppError> {
    let project = work.project_id();
    let text = work.version_text(project, document.head).await?;
    text.ok_or_else(|| lacks("the text of the version", document.head))
}

/// Whether a new document may lie at a path.
pub(super) enum Free {
    /// It may; this is what has or had the name.
    Yes(DocumentsWithPaths),
    /// This one lies there.
    No(Document),
}

/// Looks whether a new document may lie at `path`.
///
/// # Errors
/// [`DocumentRefused::BeingRewritten`] while links that name it mean another document.
pub(super) async fn free(work: &mut Work, path: &DocumentPath) -> Result<Free, AppError> {
    let project = work.project_id();
    let named = named(work, path).await?;
    let taken = Directory::of(&named.documents, &named.former).admits(path, None);
    let of = |id: DocumentId| {
        let mut documents = named.documents.iter();
        let found = documents.find(|document| document.id == id).cloned();
        found.ok_or_else(|| lacks("the document", id))
    };
    match taken {
        Ok(_) => Ok(Free::Yes(named)),
        Err(PathTaken::By(id)) => Ok(Free::No(of(id)?)),
        Err(PathTaken::BeingRewritten(id)) => {
            let lies = of(id)?.path;
            let leaving = named.former.iter();
            let through = leaving
                .filter(|former| former.document == id && former.is_rewriting)
                .map(|former| former.through)
                .min();
            let left = match through {
                Some(through) => work.note_count_after(project, through).await?,
                None => 0,
            };
            let asked = path.clone();
            Err(DocumentRefused::BeingRewritten {
                asked,
                path: lies,
                left,
            }
            .into())
        }
    }
}

/// Whose the name of `document` is, which lies among those that have or had it.
pub(super) fn naming(mut named: DocumentsWithPaths, document: &Document) -> Naming {
    let before = Directory::of(&named.documents, &named.former).admits(&document.path, None);
    named.documents.retain(|other| other.id != document.id);
    named.documents.push(document.clone());
    let directory = Directory::of(&named.documents, &named.former);
    let place = |id: DocumentId| {
        let path = directory.path_of(id)?.clone();
        Some(DocumentPlace { id, path })
    };
    let title = Target {
        text: document.path.title(),
        form: LinkForm::Wiki,
    };
    let leads_to = match directory.leads(title, &document.path) {
        Leads::To(id) => place(id),
        Leads::Among(_) | Leads::Nowhere => None,
    };
    let others = directory.namesakes(&document.path, document.id);
    let others = others.into_iter().filter_map(place).collect();
    let before = before.unwrap_or_default();
    Naming {
        others,
        leads_to,
        before: before.into_iter().filter_map(place).collect(),
    }
}
