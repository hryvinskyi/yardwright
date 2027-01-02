//! Documents into which several people write at the same time.
//!
//! What they write is kept edit by edit behind a state, whose text is that of one version. It becomes a version
//! once they pause, or when somebody else is to change or to read the document. The state catches up with
//! versions that came in another way when somebody needs it.

mod catching_up;
mod gathering;
mod joining;
mod looking;
mod renewing;
mod tickets;

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use time::OffsetDateTime;

use yw_domain::document::Document;
use yw_domain::ids::{DocumentId, ProjectId};

use super::desk::Desk;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused};
use crate::records::{LiveEdit, LiveState};
use crate::use_cases::SignedIn;
use crate::work::Work;

pub use gathering::GatherLiveDocuments;
pub use joining::{Confirmed, Held, Joined, RejoinBase};
pub use looking::{LiveLook, LivePerson};
pub use tickets::LiveTickets;

/// A document that can be written live, as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveDocument {
    /// The document. Its latest version has the text of the state.
    pub document: Document,
    /// The state.
    pub state: LiveState,
    /// What was written since, in its order.
    pub edits: Vec<LiveEdit>,
}

/// Something that somebody wrote into an open document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveWriting {
    /// The document.
    pub document: DocumentId,
    /// The lineage of the text that they have open.
    pub lineage: u64,
    /// Who wrote it.
    pub by: SignedIn,
    /// The change.
    pub change: Vec<u8>,
}

/// Why something that was written live is not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LiveRefused {
    /// Whoever wrote it is not signed in any more, or may not write.
    SignedOut,
    /// The project has no knowledge base any more.
    Off,
    /// The project takes no changes any more.
    ProjectClosed,
    /// The document is removed.
    Removed,
    /// The joint text was begun anew since they opened it.
    BegunAnew,
}

/// Keeps what people write into the documents that they have open.
pub struct WriteLive {
    desk: Desk,
}

impl WriteLive {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        let desk = Desk::new(deps);
        Self { desk }
    }

    /// The document, ready to be written into.
    ///
    /// # Errors
    /// [`AppError::NotFound`] for one that does not exist; [`AppError::Document`] for a file and for a removed
    /// one; [`AppError::Store`] when the store fails.
    pub async fn open(
        &self,
        project: ProjectId,
        document: DocumentId,
    ) -> Result<LiveDocument, AppError> {
        self.desk.catch_up(project, document).await
    }

    /// Opens the document for a program that has it from before, and says how that goes on.
    ///
    /// # Errors
    /// As [`Self::open`].
    pub async fn join(
        &self,
        project: ProjectId,
        document: DocumentId,
        held: Held,
    ) -> Result<(LiveDocument, Joined), AppError> {
        let live = self.open(project, document).await?;
        let joined = self.desk.joined(project, &live, held).await?;
        Ok((live, joined))
    }

    /// Keeps these, each or not by itself, and answers that in their order. So none of them may stand on one of
    /// somebody else that is not kept yet.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails: nothing is kept then.
    pub async fn execute(
        &self,
        project: ProjectId,
        written: Vec<LiveWriting>,
    ) -> Result<Vec<Result<(), LiveRefused>>, AppError> {
        let mut work = match self.desk.begin_unattended(project).await {
            Ok(work) => work,
            Err(error) => {
                let refused = refused_all(error)?;
                return Ok(vec![Err(refused); written.len()]);
            }
        };
        let now = self.desk.now();
        let mut judged = Judged::default();
        let mut answers = Vec::with_capacity(written.len());
        for writing in written {
            answers.push(judged.keep(&mut work, writing, now).await?);
        }
        if answers.iter().any(Result::is_ok) {
            work.commit_quietly().await?;
        }
        Ok(answers)
    }
}

/// Why nothing can be kept in a project.
fn refused_all(error: AppError) -> Result<LiveRefused, AppError> {
    if let AppError::Document(refused) = &error
        && **refused == DocumentRefused::Off
    {
        return Ok(LiveRefused::Off);
    }
    if matches!(
        error,
        AppError::ProjectMoved { .. } | AppError::ProjectEnds { .. }
    ) {
        return Ok(LiveRefused::ProjectClosed);
    }
    Err(error)
}

/// What was found of the writers and the documents of one portion.
#[derive(Default)]
struct Judged {
    writers: Vec<(SignedIn, bool)>,
    /// The lineage of each document and the number of its next edit, or why nothing can be written into it.
    documents: BTreeMap<DocumentId, Result<(u64, u64), LiveRefused>>,
}

impl Judged {
    async fn keep(
        &mut self,
        work: &mut Work,
        writing: LiveWriting,
        now: OffsetDateTime,
    ) -> Result<Result<(), LiveRefused>, AppError> {
        if !self.may_write(work, &writing.by, now).await? {
            return Ok(Err(LiveRefused::SignedOut));
        }
        let project = work.project_id();
        let id = writing.document;
        if let Entry::Vacant(place) = self.documents.entry(id) {
            place.insert(next_edit(work, id).await?);
        }
        let next = match self.documents.get_mut(&id) {
            Some(Ok((lineage, next))) if *lineage == writing.lineage => next,
            Some(Ok(_)) | None => return Ok(Err(LiveRefused::BegunAnew)),
            Some(Err(refused)) => return Ok(Err(*refused)),
        };
        let edit = LiveEdit {
            number: *next,
            by: writing.by.actor.member,
            at: now,
            change: writing.change,
        };
        work.insert_live_edit(project, id, edit).await?;
        *next += 1;
        Ok(Ok(()))
    }

    async fn may_write(
        &mut self,
        work: &mut Work,
        by: &SignedIn,
        now: OffsetDateTime,
    ) -> Result<bool, AppError> {
        if let Some((_, may)) = self.writers.iter().find(|(one, _)| one == by) {
            return Ok(*may);
        }
        let may = by.is_still(work, now).await?;
        self.writers.push((by.clone(), may));
        Ok(may)
    }
}

/// The lineage of the joint text and the number of the next edit of it.
async fn next_edit(
    work: &mut Work,
    id: DocumentId,
) -> Result<Result<(u64, u64), LiveRefused>, AppError> {
    let project = work.project_id();
    let document = work.document(project, id).await?;
    if document.is_none_or(|document| document.removed_at.is_some()) {
        return Ok(Err(LiveRefused::Removed));
    }
    let Some(mark) = work.live_mark(project, id).await? else {
        return Ok(Err(LiveRefused::BegunAnew));
    };
    let last = work.last_live_edit(project, id).await?;
    let next = last.unwrap_or(mark.gathered).saturating_add(1);
    Ok(Ok((mark.lineage, next)))
}

#[cfg(test)]
mod tests;
