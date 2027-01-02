//! Which documents links can mean, read before links are rewritten.

use std::collections::BTreeSet;

use yw_domain::document::{Directory, Document, DocumentPath, FormerPath, NameKey};
use yw_domain::ids::MemberId;

use super::desk::{Desk, Hand};
use super::links::names;
use crate::error::AppError;
use crate::ports::StoreResult;
use crate::records::DocumentsWithPaths;
use crate::work::Work;

/// Every document that some links can mean, and every other one that has the name of one of them.
#[derive(Debug, Clone)]
pub(super) struct Meant {
    names: BTreeSet<NameKey>,
    named: DocumentsWithPaths,
}

impl Meant {
    /// Reads them by the names that the links say.
    pub(super) async fn read(work: &mut Work, mut names: BTreeSet<NameKey>) -> StoreResult<Self> {
        let project = work.project_id();
        let said = work.documents_named(project, &names).await?;
        // A link gets the name that its document has now, and that has to mean the document alone.
        let present = said.documents.iter();
        names.extend(present.map(|document| document.path.name_key()));
        let named = work.documents_named(project, &names).await?;
        Ok(Self { names, named })
    }

    /// Whether they lie, and once lay, where they did when they were read.
    pub(super) async fn still_holds(&self, work: &mut Work) -> StoreResult<bool> {
        let project = work.project_id();
        let now = work.documents_named(project, &self.names).await?;
        Ok(directory_of(&now) == self.directory())
    }

    pub(super) fn directory(&self) -> Directory {
        directory_of(&self.named)
    }

    /// Every path that they have left.
    pub(super) fn former(&self) -> &[FormerPath] {
        &self.named.former
    }

    /// Where they lie once `document` lies at its path and has left the path `left`.
    pub(super) fn with(&self, document: &Document, left: Option<FormerPath>) -> Directory {
        directory_of(&arrived(self.named.clone(), document, left))
    }

    /// The path that `document`, which is one of them, leaves when `moved_by` puts it at `to`; `None` when that
    /// is the same path, or when links that say it lead to another one since, which took it while the document
    /// was removed.
    pub(super) fn left_behind(
        &self,
        document: &Document,
        to: &DocumentPath,
        moved_by: MemberId,
    ) -> Option<FormerPath> {
        let key = document.path.key();
        let mut others = self.named.documents.iter();
        let is_taken = others.any(|other| {
            other.id != document.id && other.removed_at.is_none() && other.path.key() == key
        });
        let mut former = self.named.former.iter();
        let was_taken =
            former.any(|former| former.document != document.id && former.path.key() == key);
        let is_left = key != to.key() && !is_taken && !was_taken;
        is_left.then(|| FormerPath::left(document, moved_by))
    }
}

impl Desk {
    /// What the links of `texts` can mean in a document at any of these paths, with what has, or had, the names
    /// in the paths.
    pub(super) async fn meant(
        &self,
        hand: Hand<'_>,
        texts: Vec<String>,
        paths: &[&DocumentPath],
    ) -> Result<Meant, AppError> {
        let paths: Vec<DocumentPath> = paths.iter().copied().cloned().collect();
        let names = self.aside(move || {
            let said = texts.iter().flat_map(|text| names(text, &paths));
            let own = paths.iter().map(DocumentPath::name_key);
            said.chain(own).collect::<BTreeSet<NameKey>>()
        });
        let names = names.await?;
        let mut work = self.look(hand).await?;
        Ok(Meant::read(&mut work, names).await?)
    }
}

pub(super) fn directory_of(named: &DocumentsWithPaths) -> Directory {
    Directory::of(&named.documents, &named.former)
}

/// `named` once `document` lies at its path and has left the path `left`. Nobody else has its path any more,
/// not even as a former one.
pub(super) fn arrived(
    mut named: DocumentsWithPaths,
    document: &Document,
    left: Option<FormerPath>,
) -> DocumentsWithPaths {
    named.documents.retain(|other| other.id != document.id);
    named.documents.push(document.clone());
    let key = document.path.key();
    named.former.retain(|former| former.path.key() != key);
    if let Some(left) = left {
        named.former.retain(|former| {
            former.document != left.document || former.path.key() != left.path.key()
        });
        named.former.push(left);
    }
    named
}
