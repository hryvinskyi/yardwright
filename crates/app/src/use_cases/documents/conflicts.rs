//! Settling what two people made of one place of a document.

use std::collections::BTreeSet;

use yw_domain::document::{
    ConflictEnd, ConflictState, ContentDigest, Document, DocumentConflict, Editions, VersionCause,
};
use yw_domain::ids::ConflictId;
use yw_domain::run::RunKey;
use yw_notes::Span;

use super::content::{Content, Edition};
use super::desk::{Desk, Hand, MOST_TRIES, NewVersion, Told, outcome};
use super::finding::{lacks, latest_text};
use super::{ChangeOutcome, DocumentChange};
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused, Missing};
use crate::work::Work;

/// How a member settles a conflict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettleConflictInput {
    /// The conflict.
    pub conflict: ConflictId,
    /// Whether the edition that is not in the document goes into it.
    pub end: ConflictEnd,
    /// The run whose agent settles it.
    pub run: Option<RunKey>,
}

/// Settles a conflict: puts the edition that is not in the document into it, or lets it go.
pub struct SettleDocumentConflict {
    desk: Desk,
}

/// What is worked out beside the store: what the document is to hold, unless it holds that.
type WorkOut = Box<dyn FnOnce() -> Result<Option<Content>, DocumentRefused> + Send>;

impl SettleDocumentConflict {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        let desk = Desk::new(deps);
        Self { desk }
    }

    /// Settles the conflict. One that is settled in this way already stays as it is.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a conflict or a run of the
    /// caller's that does not exist; [`AppError::Document`] when it is settled in the other way, or when the
    /// edition cannot go into the document; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: SettleConflictInput,
    ) -> Result<DocumentChange, AppError> {
        let run = input.run.as_ref();
        let hand = Hand { actor, run };
        for _ in 0..MOST_TRIES {
            let mut work = self.desk.look(hand).await?;
            let (conflict, document) = conflict_of(&mut work, input.conflict).await?;
            let editions = match &conflict.state {
                ConflictState::Open(editions) => editions,
                ConflictState::Settled { end, .. } if *end == input.end => {
                    return Ok(unchanged(document));
                }
                ConflictState::Settled { end, .. } => {
                    return Err(DocumentRefused::ConflictSettled { end: *end }.into());
                }
            };
            let work_out: WorkOut = match input.end {
                ConflictEnd::Taken => to_take(&mut work, &document, &conflict, editions).await?,
                ConflictEnd::Dropped => Box::new(|| Ok(None)),
            };
            drop(work);
            let content = self.desk.aside(work_out).await??;
            let settling = Settling {
                hand,
                conflict: &conflict,
                document: &document,
                end: input.end,
            };
            if let Some(done) = self.settle(settling, content).await? {
                return Ok(done);
            }
        }
        Err(DocumentRefused::Busy.into())
    }

    /// Stores the end of a conflict; `None` when it, or the document into which its edition goes, is not any
    /// more what `content` was worked out for.
    async fn settle(
        &self,
        settling: Settling<'_>,
        content: Option<Content>,
    ) -> Result<Option<DocumentChange>, AppError> {
        let Settling {
            hand,
            conflict,
            document,
            end,
        } = settling;
        let mut work = self.desk.begin(hand).await?;
        let project = work.project_id();
        let (stored, mut now_there) = conflict_of(&mut work, conflict.id).await?;
        let is_same = match end {
            ConflictEnd::Taken => now_there == *document,
            ConflictEnd::Dropped => true,
        };
        if stored != *conflict || !is_same {
            return Ok(None);
        }
        let now = self.desk.now();
        let is_written = content.is_some();
        let cause = VersionCause::Settled {
            conflict: conflict.id,
        };
        if let Some(content) = content {
            let mut authors = conflict.authors.clone();
            if !authors.contains(&hand.author()) {
                authors.push(hand.author());
            }
            let version = NewVersion {
                path: now_there.path.clone(),
                authors,
                cause: cause.clone(),
                content,
            };
            let desk = &self.desk;
            desk.follow(&mut work, hand, &mut now_there, version, now)
                .await?;
        }
        let state = ConflictState::Settled {
            end,
            by: hand.actor.member,
            at: now,
        };
        let settled = DocumentConflict { state, ..stored };
        work.update_conflict(project, &settled).await?;
        if let ConflictState::Open(Editions::File { other }) = &conflict.state {
            let files = BTreeSet::from([other.clone()]);
            work.drop_unheld_files(project, &files).await?;
        }
        let told = Told {
            cause: is_written.then_some(cause),
            opened: Vec::new(),
            settled: vec![conflict.id],
        };
        let desk = &self.desk;
        desk.tell(&mut work, hand, &now_there, told, now).await?;
        desk.finish(work, &now_there, is_written).await?;
        Ok(Some(DocumentChange {
            outcome: outcome(is_written),
            ..unchanged(now_there)
        }))
    }
}

/// How a conflict is settled, by what was read of it.
struct Settling<'a> {
    hand: Hand<'a>,
    conflict: &'a DocumentConflict,
    document: &'a Document,
    end: ConflictEnd,
}

/// The conflict with its document.
async fn conflict_of(
    work: &mut Work,
    id: ConflictId,
) -> Result<(DocumentConflict, Document), AppError> {
    let project = work.project_id();
    let conflict = work.conflict(project, id).await?;
    let conflict = conflict.ok_or(AppError::NotFound(Missing::DocumentConflict(id)))?;
    let document = work.document(project, conflict.document).await?;
    let document = document.ok_or_else(|| lacks("the document", conflict.document))?;
    Ok((conflict, document))
}

/// Reads what it takes to put the edition into the document.
async fn to_take(
    work: &mut Work,
    document: &Document,
    conflict: &DocumentConflict,
    editions: &Editions,
) -> Result<WorkOut, AppError> {
    if document.removed_at.is_some() {
        return Err(DocumentRefused::Removed {
            path: document.path.clone(),
            version: document.head,
        }
        .into());
    }
    match editions {
        Editions::Text {
            begins,
            current,
            other,
            ..
        } => {
            let (project, against) = (work.project_id(), conflict.against);
            let text = work.version_text(project, against).await?;
            let text = text.ok_or(DocumentRefused::TextErased { version: against })?;
            let place = usize::try_from(*begins).ok();
            let place = place.and_then(|start| Some(start..start.checked_add(current.len())?));
            let place = place.filter(|place| text.get(place.clone()) == Some(current));
            let place = place.ok_or_else(|| lacks("the place of the conflict", conflict.id))?;
            let edition = Edition {
                against: text,
                place: Span::from(place),
                other: other.clone(),
            };
            let latest = latest_text(work, document).await?;
            Ok(Box::new(move || edition.put_into(&latest)))
        }
        Editions::File { other } => file_to_take(work, document, conflict, other).await,
    }
}

/// Looks whether the document still holds the file against which the other one stands.
async fn file_to_take(
    work: &mut Work,
    document: &Document,
    conflict: &DocumentConflict,
    other: &ContentDigest,
) -> Result<WorkOut, AppError> {
    let project = work.project_id();
    let against = work.version(project, conflict.against).await?;
    let against = against.ok_or_else(|| lacks("the version", conflict.against))?;
    let head = work.version(project, document.head).await?;
    let head = head.ok_or_else(|| lacks("the version", document.head))?;
    if head.content.as_ref() == Some(other) {
        return Ok(Box::new(|| Ok(None)));
    }
    if against.content.is_none() {
        let version = against.id;
        return Err(DocumentRefused::TextErased { version }.into());
    }
    if head.content != against.content {
        return Err(DocumentRefused::PlaceChanged.into());
    }
    let file = work.document_file(project, other).await?;
    let file = file.ok_or_else(|| lacks("the file of the conflict", conflict.id))?;
    Ok(Box::new(move || Ok(Some(Content::file(file)))))
}

fn unchanged(document: Document) -> DocumentChange {
    DocumentChange {
        version: document.head,
        document,
        outcome: ChangeOutcome::Unchanged,
        conflicts: Vec::new(),
        naming: None,
    }
}

#[cfg(test)]
mod tests;
