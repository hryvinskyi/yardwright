//! Erasing what earlier versions of a document held.

use std::collections::BTreeSet;

use yw_domain::document::ContentDigest;
use yw_domain::ids::{ConflictId, DocumentId, VersionId};

use super::desk::Desk;
use super::finding::ever_of_version;
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused};
use crate::records::{ConflictFilter, DocumentAt};
use crate::work::Work;

/// How many conflicts are read at once.
const CONFLICTS_AT_ONCE: u32 = 100;

/// Which versions of a document an admin erases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EraseDocumentTextsInput {
    /// The document.
    pub document: DocumentAt,
    /// The versions. Their places in the history stay.
    pub versions: BTreeSet<VersionId>,
}

/// What was erased, and where the same is kept still. A snapshot of the database keeps it as well until its time
/// is over.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ErasedTexts {
    /// The versions that held something and hold nothing any more.
    pub erased: BTreeSet<VersionId>,
    /// How many other versions in the project hold the same as one of those erased now did.
    pub held_elsewhere: u64,
    /// The open conflicts that were made from one of them or against it, and those of any document whose file one
    /// of them held until now: of an erasure sent again only the first.
    pub conflicts: BTreeSet<ConflictId>,
}

/// Erases what earlier versions of a document held.
pub struct EraseDocumentTexts {
    desk: Desk,
}

impl EraseDocumentTexts {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        let desk = Desk::new(deps);
        Self { desk }
    }

    /// Erases them all, or none. What is erased already stays so.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for whoever is no admin; [`AppError::NotFound`] for a version that does not
    /// exist; [`DocumentRefused::VersionElsewhere`] for one of another document; [`DocumentRefused::Latest`]
    /// for the latest one; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: EraseDocumentTextsInput,
    ) -> Result<ErasedTexts, AppError> {
        let mut work = self.desk.begin_administering(actor).await?;
        let project = work.project_id();
        let mut of = None;
        let mut done = ErasedTexts::default();
        let mut digests: BTreeSet<ContentDigest> = BTreeSet::new();
        for id in &input.versions {
            let (document, version) = ever_of_version(&mut work, &input.document, *id).await?;
            if document.head == *id {
                return Err(DocumentRefused::Latest { version: *id }.into());
            }
            of = Some(document.id);
            if let Some(digest) = version.content {
                done.erased.insert(*id);
                digests.insert(digest);
            }
        }
        let Some(document) = of else {
            return Ok(done);
        };
        if !done.erased.is_empty() {
            work.erase_contents(project, document, &done.erased).await?;
            work.drop_unheld_files(project, &digests).await?;
        }
        for digest in &digests {
            done.held_elsewhere += work.versions_holding(project, digest).await?;
        }
        done.conflicts = conflicts_with(&mut work, document, &input.versions).await?;
        let of_files = work.conflicts_holding(project, &digests).await?;
        done.conflicts.extend(of_files);
        if !done.erased.is_empty() {
            work.commit_quietly().await?;
            let versions = done.erased.len();
            tracing::info!(%project, %document, versions, admin = %actor.member, "what versions of a document held was erased");
        }
        Ok(done)
    }
}

/// The open conflicts of the document that were made from one of these versions.
async fn conflicts_with(
    work: &mut Work,
    document: DocumentId,
    versions: &BTreeSet<VersionId>,
) -> Result<BTreeSet<ConflictId>, AppError> {
    let project = work.project_id();
    let filter = ConflictFilter {
        document: Some(document),
        settled: false,
    };
    let mut found = BTreeSet::new();
    let mut after = None;
    loop {
        let some = work.conflicts(project, filter, after, CONFLICTS_AT_ONCE);
        let some = some.await?;
        let Some(last) = some.last() else {
            return Ok(found);
        };
        after = Some(last.id);
        let of_these = some
            .iter()
            .filter(|one| versions.contains(&one.from) || versions.contains(&one.against));
        found.extend(of_these.map(|one| one.id));
    }
}

#[cfg(test)]
mod tests;
