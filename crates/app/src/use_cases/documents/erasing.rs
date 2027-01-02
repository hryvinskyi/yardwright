//! Erasing what earlier versions of a document held.

use std::collections::BTreeSet;

use yw_domain::document::{ContentDigest, DocumentKind};
use yw_domain::ids::{ConflictId, DocumentId, VersionId};

use super::desk::{Desk, Hand, MOST_TRIES};
use super::finding::{ever_found, ever_of_version, latest_text};
use super::statements::StillThere;
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused};
use crate::ports::StoreError;
use crate::records::{ConflictFilter, DocumentAt};
use crate::work::Work;

/// How many conflicts are read at once.
const CONFLICTS_AT_ONCE: u32 = 100;

/// Which versions of a document an admin erases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EraseDocumentTextsInput {
    /// The document.
    pub document: DocumentAt,
    /// The versions. Their places in the history stay. With none of them, only the joint text is begun anew, which
    /// frees a document whose joint text is damaged.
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

/// Erases what earlier versions of a document held. A joint text of the document is begun anew afterwards: whoever
/// has it open opens it again.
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
        actor.require_admin()?;
        for _ in 0..MOST_TRIES {
            let is_damaged = self.gather(actor, &input.document).await?;
            if let Some(done) = self.erase(actor, &input, is_damaged).await? {
                return Ok(done);
            }
        }
        Err(DocumentRefused::Busy.into())
    }

    /// Makes a version of what was written live into the document. Answers whether that cannot be read: nobody
    /// gets it back then, and it goes with what is erased.
    async fn gather(&self, actor: &Actor, at: &DocumentAt) -> Result<bool, AppError> {
        let hand = Hand { actor, run: None };
        match self.desk.gather_at(hand, at).await {
            Ok(()) => Ok(false),
            Err(AppError::Store(StoreError::Corrupt { what })) => {
                tracing::error!(document = %at, what, "what was written live could not be made a version");
                Ok(true)
            }
            Err(error) => Err(error),
        }
    }

    /// Erases them; `None` when somebody has written into the document live since that was gathered.
    async fn erase(
        &self,
        actor: &Actor,
        input: &EraseDocumentTextsInput,
        is_damaged: bool,
    ) -> Result<Option<ErasedTexts>, AppError> {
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
        let document = match of {
            Some(document) => document,
            None => ever_found(&mut work, &input.document).await?.id,
        };
        let begins_anew = is_damaged || input.versions.is_empty() || !done.erased.is_empty();
        if begins_anew {
            if !is_damaged && work.last_live_edit(project, document).await?.is_some() {
                return Ok(None);
            }
            // Whether a joint text lets go of what was deleted from it is up to its library.
            work.delete_live_state(project, document).await?;
        }
        if !done.erased.is_empty() {
            work.erase_contents(project, document, &done.erased).await?;
            work.drop_unheld_files(project, &digests).await?;
            forget_statements(&mut work, document, &done.erased).await?;
        }
        for digest in &digests {
            done.held_elsewhere += work.versions_holding(project, digest).await?;
        }
        done.conflicts = conflicts_with(&mut work, document, &input.versions).await?;
        let of_files = work.conflicts_holding(project, &digests).await?;
        done.conflicts.extend(of_files);
        if begins_anew {
            work.commit_quietly().await?;
            let versions = done.erased.len();
            tracing::info!(%project, %document, versions, admin = %actor.member, "what versions of a document held was erased");
        }
        Ok(Some(done))
    }
}

/// Erases what would tell of the texts of these versions: the checks of what the document does not say any more,
/// and the addresses that are not in it any more.
async fn forget_statements(
    work: &mut Work,
    document: DocumentId,
    versions: &BTreeSet<VersionId>,
) -> Result<(), AppError> {
    let project = work.project_id();
    let document = work.document(project, document).await?;
    let Some(document) = document.filter(|one| one.path.kind() == DocumentKind::Note) else {
        return Ok(());
    };
    let there = StillThere::in_text(&latest_text(work, &document).await?)?;
    let erase = work.erase_checks(project, document.id, versions, &there.paragraphs);
    erase.await?;
    let drop = work.drop_known_addresses(project, document.id, &there.addresses);
    drop.await?;
    Ok(())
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
