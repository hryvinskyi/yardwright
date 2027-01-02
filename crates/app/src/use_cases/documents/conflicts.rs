//! Settling what two people made of one place of a document.

use std::collections::BTreeSet;

use yw_domain::document::{
    ConflictEnd, ConflictState, ContentDigest, Document, DocumentConflict, DocumentPath,
    DocumentVersion, Editions, VersionCause,
};
use yw_domain::ids::ConflictId;
use yw_domain::run::RunKey;
use yw_notes::Span;

use super::DocumentChange;
use super::content::{Content, Edition, Since};
use super::desk::{Desk, Hand, MOST_TRIES, NewVersion, Told, outcome, require_kept};
use super::finding::{lacks, latest, latest_text};
use super::meaning::Meant;
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused, Missing};
use crate::records::DocumentAt;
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
        if input.end == ConflictEnd::Taken {
            let mut work = self.desk.look(hand).await?;
            let (_, document) = conflict_of(&mut work, input.conflict).await?;
            drop(work);
            let at = DocumentAt::Id(document.id);
            self.desk.gather_at(hand, &at).await?;
        }
        for _ in 0..MOST_TRIES {
            let mut work = self.desk.look(hand).await?;
            let (conflict, document) = conflict_of(&mut work, input.conflict).await?;
            let editions = match &conflict.state {
                ConflictState::Open(editions) => editions,
                ConflictState::Settled { end, .. } if *end == input.end => {
                    return Ok(DocumentChange::none(document));
                }
                ConflictState::Settled { end, .. } => {
                    return Err(DocumentRefused::ConflictSettled { end: *end }.into());
                }
            };
            let (content, meant) = match input.end {
                ConflictEnd::Taken => {
                    self.take(work, hand, &document, &conflict, editions)
                        .await?
                }
                ConflictEnd::Dropped => {
                    drop(work);
                    (None, None)
                }
            };
            let settling = Settling {
                hand,
                conflict: &conflict,
                document: &document,
                meant,
                end: input.end,
            };
            if let Some(done) = self.settle(settling, content).await? {
                return Ok(done);
            }
        }
        Err(DocumentRefused::Busy.into())
    }

    /// What the document is to hold with the edition in it, unless it holds that. Answers with it what the links
    /// in the texts were found to mean, when that had a part in it.
    async fn take(
        &self,
        mut work: Work,
        hand: Hand<'_>,
        document: &Document,
        conflict: &DocumentConflict,
        editions: &Editions,
    ) -> Result<(Option<Content>, Option<Meant>), AppError> {
        if document.removed_at.is_some() {
            return Err(DocumentRefused::Removed {
                path: document.path.clone(),
                version: document.head,
            }
            .into());
        }
        let project = work.project_id();
        let against = work.version(project, conflict.against).await?;
        let against = against.ok_or_else(|| lacks("the version", conflict.against))?;
        let (begins, current, other) = match editions {
            Editions::File { other } => {
                let file = file_to_take(&mut work, document, &against, other).await?;
                return Ok((file, None));
            }
            Editions::Text {
                begins,
                current,
                other,
                ..
            } => (*begins, current, other),
        };
        let version = against.id;
        let text = work.version_text(project, version).await?;
        let text = text.ok_or(DocumentRefused::TextErased { version })?;
        let place = usize::try_from(begins).ok();
        let place = place.and_then(|start| Some(start..start.checked_add(current.len())?));
        let place = place.filter(|place| text.get(place.clone()) == Some(current));
        let place = place.ok_or_else(|| lacks("the place of the conflict", conflict.id))?;
        let latest = latest_text(&mut work, document).await?;
        drop(work);
        let texts = vec![text.clone(), latest.clone(), other.clone()];
        let paths = [&against.path, &document.path];
        let meant = self.desk.meant(hand, texts, &paths).await?;
        let since = Since::new(latest, paths.map(DocumentPath::clone), meant.directory());
        let edition = Edition {
            against: text,
            place: Span::from(place),
            other: other.clone(),
        };
        let content = self.desk.aside(move || edition.put_into(&since)).await??;
        Ok((content, Some(meant)))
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
            meant,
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
        if let Some(meant) = meant
            && !meant.still_holds(&mut work).await?
        {
            return Ok(None);
        }
        let now = self.desk.now();
        let is_written = content.is_some();
        let cause = VersionCause::Settled {
            conflict: conflict.id,
        };
        if let Some(content) = content {
            require_kept(&mut work, conflict.against).await?;
            let mut authors = conflict.authors.clone();
            if !authors.contains(&hand.author()) {
                authors.push(hand.author());
            }
            let version = NewVersion {
                authors,
                ..hand.version(now_there.path.clone(), cause.clone(), content)
            };
            let desk = &self.desk;
            desk.follow(&mut work, &mut now_there, version, now).await?;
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
            settled: vec![conflict.id],
            ..hand.told(is_written.then_some(cause))
        };
        let desk = &self.desk;
        desk.tell(&mut work, &now_there, told, now).await?;
        desk.finish(work, &now_there, is_written).await?;
        Ok(Some(DocumentChange {
            outcome: outcome(is_written),
            ..DocumentChange::none(now_there)
        }))
    }
}

/// How a conflict is settled, by what was read of it.
struct Settling<'a> {
    hand: Hand<'a>,
    conflict: &'a DocumentConflict,
    document: &'a Document,
    /// What the links in the document were found to mean, when that had a part in what it is to hold.
    meant: Option<Meant>,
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

/// The file of a conflict, when the document still holds the one against which it stands; `None` when the document
/// holds it already.
async fn file_to_take(
    work: &mut Work,
    document: &Document,
    against: &DocumentVersion,
    other: &ContentDigest,
) -> Result<Option<Content>, AppError> {
    let (_, held) = latest(work, document).await?;
    if held == *other {
        return Ok(None);
    }
    match &against.content {
        None => {
            let version = against.id;
            Err(DocumentRefused::TextErased { version }.into())
        }
        Some(against) if *against != held => Err(DocumentRefused::PlaceChanged.into()),
        Some(_) => {
            let project = work.project_id();
            let file = work.document_file(project, other).await?;
            let file = file.ok_or_else(|| lacks("the file of the conflict", other.as_str()))?;
            Ok(Some(Content::file(file)))
        }
    }
}

#[cfg(test)]
mod tests;
