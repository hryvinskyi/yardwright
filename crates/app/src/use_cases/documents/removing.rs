//! Removing a document.

use std::collections::BTreeSet;

use yw_domain::document::VersionCause;
use yw_domain::ids::VersionId;
use yw_domain::run::RunKey;

use super::admission::naming;
use super::content::Content;
use super::desk::{Desk, Hand, outcome};
use super::finding::{ever_of_version, latest, named};
use super::meaning::directory_of;
use super::{DocumentChange, Naming};
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused};
use crate::records::DocumentAt;

/// Which document a member removes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoveDocumentInput {
    /// The document.
    pub document: DocumentAt,
    /// The version that the member saw. A document that was changed since is not removed.
    pub from: VersionId,
    /// The run whose agent removes it.
    pub run: Option<RunKey>,
}

/// Removes a document. Its path is free, and its history stays, so that it can be brought back.
pub struct RemoveDocument {
    desk: Desk,
}

impl RemoveDocument {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        let desk = Desk::new(deps);
        Self { desk }
    }

    /// Removes the document. One that is removed stays as it is, and so does another one at its path.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a version or a run of the
    /// caller's that does not exist; [`AppError::Document`] when it is not removed; [`AppError::Store`] when
    /// the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: RemoveDocumentInput,
    ) -> Result<DocumentChange, AppError> {
        let run = input.run.as_ref();
        let hand = Hand { actor, run };
        let desk = &self.desk;
        let mut work = desk.begin(hand).await?;
        let (mut document, _) = ever_of_version(&mut work, &input.document, input.from).await?;
        if document.removed_at.is_some() {
            return Ok(DocumentChange::none(document));
        }
        if document.head != input.from {
            return Err(DocumentRefused::Outdated {
                path: document.path,
                version: document.head,
            }
            .into());
        }
        let (version, digest) = latest(&mut work, &document).await?;
        let content = Content::as_before(&version, digest);
        let (now, cause) = (desk.now(), VersionCause::Removed);
        document.removed_at = Some(now);
        let version = hand.version(document.path.clone(), cause.clone(), content);
        desk.follow(&mut work, &mut document, version, now).await?;
        let told = hand.told(Some(cause));
        desk.tell(&mut work, &document, told, now).await?;
        let directory = directory_of(&named(&mut work, &document.path).await?);
        desk.finish(work, &document, true).await?;
        let left = naming(&directory, &document.path, document.id, BTreeSet::new());
        // Links lead to the document itself while others in it are rewritten, and then nowhere.
        let leads_to = left.leads_to.filter(|place| place.id != document.id);
        Ok(DocumentChange {
            version: document.head,
            document,
            outcome: outcome(true),
            conflicts: Vec::new(),
            naming: None,
            left_name: Some(Naming { leads_to, ..left }),
        })
    }
}

#[cfg(test)]
mod tests;
