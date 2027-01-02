//! Changing a document by its paragraphs.

use yw_domain::document::{DocumentKind, VersionCause};
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;
use yw_notes::{Edit, ParagraphAt};

use super::DocumentChange;
use super::content::{Made, by_paragraphs};
use super::desk::{Desk, Hand, MOST_TRIES};
use super::finding::{found, latest_text};
use super::sending::{Asked, Request};
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused};
use crate::records::DocumentAt;

/// Which paragraphs a member changes, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditDocumentInput {
    /// The document.
    pub document: DocumentAt,
    /// The changes, each of the text as it is now. All of them are made, or none.
    pub edits: Vec<Edit>,
    /// The key of this sending: the same one sent again does nothing.
    pub key: SendingKey,
    /// The run whose agent changes them.
    pub run: Option<RunKey>,
}

/// Changes a note by its paragraphs, whatever else was changed in it since it was read.
pub struct EditDocument {
    desk: Desk,
}

impl EditDocument {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        let desk = Desk::new(deps);
        Self { desk }
    }

    /// Changes the paragraphs.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a document or a run of the
    /// caller's that does not exist; [`AppError::Document`] when nothing is changed; [`AppError::Store`]
    /// when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: EditDocumentInput,
    ) -> Result<DocumentChange, AppError> {
        let run = input.run.as_ref();
        let asked = Asked::to("edit").with(input.document.to_string());
        let asked = input.edits.iter().fold(asked, asked_for).digest();
        let request = Request {
            hand: Hand { actor, run },
            key: &input.key,
            asked: &asked,
            outlives_document: false,
        };
        self.desk.gather_at(request.hand, &input.document).await?;
        for _ in 0..MOST_TRIES {
            let mut work = self.desk.look(request.hand).await?;
            if let Some(done) = request.done_before(&mut work).await? {
                return Ok(done);
            }
            let document = found(&mut work, &input.document).await?;
            match document.path.kind() {
                DocumentKind::Note => {}
                DocumentKind::File => {
                    let path = document.path;
                    return Err(DocumentRefused::NotANote { path }.into());
                }
            }
            let text = latest_text(&mut work, &document).await?;
            drop(work);
            let edits = input.edits.clone();
            let content = self.desk.aside(move || by_paragraphs(&text, edits));
            let made = Made {
                content: content.await??,
                ..Made::default()
            };
            let (from, cause) = (document.head, VersionCause::Edited);
            let keep = self
                .desk
                .keep(request, &document, from, (made, None), cause);
            if let Some(done) = keep.await? {
                return Ok(done);
            }
        }
        Err(DocumentRefused::Busy.into())
    }
}

/// Adds a change to what is asked for.
fn asked_for(asked: Asked, edit: &Edit) -> Asked {
    match edit {
        Edit::Replace { paragraph, text } => named(asked.with("replace"), paragraph).with(text),
        Edit::Remove { paragraph } => named(asked.with("remove"), paragraph),
        Edit::After { paragraph, text } => named(asked.with("after"), paragraph).with(text),
        Edit::Under { headings, text } => {
            let titles = headings.iter();
            asked.with("under").with_all(titles).with(text)
        }
    }
}

fn named(asked: Asked, at: &ParagraphAt) -> Asked {
    let ParagraphAt {
        fingerprint,
        headings,
        nth,
    } = at;
    let asked = asked.with(fingerprint.to_string());
    let asked = match headings {
        Some(titles) => asked.with("under").with_all(titles.iter()),
        None => asked.with("anywhere"),
    };
    asked.with(nth.map(|nth| nth.to_string()).unwrap_or_default())
}

#[cfg(test)]
mod tests;
