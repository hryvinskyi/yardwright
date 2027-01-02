//! Taking in the text of a program that was away too long to go on with the joint one.

use yw_domain::document::{Document, DocumentKind, DocumentPath, VersionCause, straightened};
use yw_domain::ids::VersionId;
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;

use super::DocumentChange;
use super::content::{Content, of_removed, unmerged};
use super::desk::{Desk, Hand, MOST_TRIES};
use super::finding::{ever_found, ever_of_version, latest_text};
use super::merging::Whole;
use super::sending::{Asked, Request};
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused};
use crate::records::DocumentAt;
use crate::work::Work;

/// What a text was made from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MadeFrom {
    /// This text, of which its sender knows that the document said it.
    Text(String),
    /// The text of this version.
    Version(VersionId),
    /// Nothing that both sides know.
    Unknown,
}

/// What a program sends that was away.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejoinDocumentInput {
    /// The document, which may be removed since.
    pub document: DocumentAt,
    /// What its text was made from.
    pub from: MadeFrom,
    /// The key of this sending: the same one sent again does nothing.
    pub key: SendingKey,
    /// Whether most of the text may go.
    pub accepts_loss: bool,
    /// The run whose agent sends it.
    pub run: Option<RunKey>,
}

/// Puts the text of a program that was away onto what the document says now. What cannot go into it waits in a
/// conflict, so nothing is lost.
pub struct RejoinDocument {
    desk: Desk,
}

impl RejoinDocument {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        let desk = Desk::new(deps);
        Self { desk }
    }

    /// Takes the text in.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a document, a version or a run
    /// of the caller's that does not exist; [`AppError::Document`] when the text is not taken;
    /// [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: RejoinDocumentInput,
        text: String,
    ) -> Result<DocumentChange, AppError> {
        let run = input.run.as_ref();
        let hand = Hand { actor, run };
        let sent = self
            .desk
            .aside(move || Content::written_apart(text))
            .await?;
        let from = match &input.from {
            MadeFrom::Text(base) => MadeFrom::Text(straightened(base.clone()).0),
            MadeFrom::Version(version) => MadeFrom::Version(*version),
            MadeFrom::Unknown => MadeFrom::Unknown,
        };
        let asked = Asked::to("rejoin").with(input.document.to_string());
        let asked = match &from {
            MadeFrom::Text(base) => asked.with("text").with(base),
            MadeFrom::Version(version) => asked.with("version").with(version.to_string()),
            MadeFrom::Unknown => asked.with("unknown"),
        };
        let asked = asked.with(sent.digest.as_str()).digest();
        let request = Request {
            hand,
            key: &input.key,
            asked: &asked,
            outlives_document: true,
        };
        self.desk.gather_at(hand, &input.document).await?;
        for _ in 0..MOST_TRIES {
            let mut work = self.desk.look(hand).await?;
            if let Some(done) = request.done_before(&mut work).await? {
                return Ok(done);
            }
            let document = ever_found(&mut work, &input.document).await?;
            if document.path.kind() == DocumentKind::File {
                let path = document.path;
                return Err(DocumentRefused::NotANote { path }.into());
            }
            let (made_from, base) = base_of(&mut work, &input, &from, &document).await?;
            let made = if document.removed_at.is_some() {
                let common = match base {
                    Some((text, _)) => text,
                    None => latest_text(&mut work, &document).await?,
                };
                (of_removed(common, sent.clone())?, None)
            } else if let Some((base, was)) = base {
                let whole = Whole {
                    base,
                    was,
                    sent: sent.clone(),
                    accepts_loss: input.accepts_loss,
                };
                match self.desk.put_onto(work, hand, &document, whole).await {
                    Ok((made, meant)) => (made, Some(meant)),
                    Err(error) if is_too_large(&error) => {
                        let mut work = self.desk.look(hand).await?;
                        let current = latest_text(&mut work, &document).await?;
                        (unmerged(current, sent.clone())?, None)
                    }
                    Err(error) => return Err(error),
                }
            } else {
                let current = latest_text(&mut work, &document).await?;
                (unmerged(current, sent.clone())?, None)
            };
            let cause = VersionCause::Written;
            let keep = self.desk.keep(request, &document, made_from, made, cause);
            if let Some(done) = keep.await? {
                return Ok(done);
            }
        }
        Err(DocumentRefused::Busy.into())
    }
}

fn is_too_large(error: &AppError) -> bool {
    matches!(error, AppError::Document(refused) if matches!(**refused, DocumentRefused::TooLarge { .. }))
}

/// The version that a conflict names as the one its edition was made from, with the text of the base and where
/// the document lay then; no text when there is none any more.
async fn base_of(
    work: &mut Work,
    input: &RejoinDocumentInput,
    from: &MadeFrom,
    document: &Document,
) -> Result<(VersionId, Option<(String, DocumentPath)>), AppError> {
    match from {
        MadeFrom::Text(text) => {
            let base = (text.clone(), document.path.clone());
            Ok((document.head, Some(base)))
        }
        MadeFrom::Version(version) => {
            let (_, version) = ever_of_version(work, &input.document, *version).await?;
            let project = work.project_id();
            let text = work.version_text(project, version.id).await?;
            Ok(match text {
                Some(text) => (version.id, Some((text, version.path))),
                None => (document.head, None),
            })
        }
        MadeFrom::Unknown => Ok((document.head, None)),
    }
}

#[cfg(test)]
mod tests;
