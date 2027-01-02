//! A document as its project keeps it, and the paths it had before.

use std::collections::BTreeSet;

use time::OffsetDateTime;

use super::directory::{Directory, Place, Standing};
use super::path::DocumentPath;
use crate::ids::{DocumentId, MemberId, VersionId};

/// A document of a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    /// Its id, which stays when it moves.
    pub id: DocumentId,
    /// Where it lies; where it lay last, for one that is removed.
    pub path: DocumentPath,
    /// Its latest version.
    pub head: VersionId,
    /// When it was removed.
    pub removed_at: Option<OffsetDateTime>,
}

/// A path that a document has left, and how far the links that name it are rewritten.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FormerPath {
    /// The document.
    pub document: DocumentId,
    /// The path.
    pub path: DocumentPath,
    /// Who moved the document away.
    pub moved_by: MemberId,
    /// The latest version among those whose links have been looked through for the path.
    pub through: VersionId,
    /// Whether documents that were changed after `through` are still to be looked through.
    pub is_rewriting: bool,
}

impl FormerPath {
    /// The path that `document` leaves now, when `moved_by` moves it: every note is still to be looked through.
    pub fn left(document: &Document, moved_by: MemberId) -> Self {
        Self {
            document: document.id,
            path: document.path.clone(),
            moved_by,
            through: VersionId(0),
            is_rewriting: true,
        }
    }
}

impl Directory {
    /// The directory of these documents, each given with every path it has left.
    pub fn of(documents: &[Document], former: &[FormerPath]) -> Self {
        let rewriting: BTreeSet<DocumentId> = former
            .iter()
            .filter(|path| path.is_rewriting)
            .map(|path| path.document)
            .collect();
        let removed: BTreeSet<DocumentId> = documents
            .iter()
            .filter(|document| document.removed_at.is_some())
            .map(|document| document.id)
            .collect();
        let lying = documents.iter().filter_map(|document| {
            let standing = match (document.removed_at, rewriting.contains(&document.id)) {
                (None, _) => Standing::Here,
                (Some(_), true) => Standing::Last,
                (Some(_), false) => return None,
            };
            Some(Place {
                document: document.id,
                path: document.path.clone(),
                standing,
            })
        });
        let left = former.iter().filter_map(|former| {
            let standing = match (former.is_rewriting, removed.contains(&former.document)) {
                (true, _) => Standing::Leaving,
                (false, false) => Standing::Before,
                (false, true) => return None,
            };
            Some(Place {
                document: former.document,
                path: former.path.clone(),
                standing,
            })
        });
        Self::new(lying.chain(left))
    }

    /// Where those of the documents that are removed lay last. What is there now does not show in it.
    pub fn of_removed(documents: &[Document]) -> Self {
        let removed = documents
            .iter()
            .filter(|document| document.removed_at.is_some());
        Self::new(removed.map(|document| Place {
            document: document.id,
            path: document.path.clone(),
            standing: Standing::Here,
        }))
    }
}

#[cfg(test)]
#[path = "kept_tests.rs"]
mod tests;
