//! The requests that can come again when their answer was lost.

use sha2::{Digest, Sha256};

use yw_domain::document::ContentDigest;
use yw_domain::item::SendingKey;

use super::desk::Hand;
use super::finding::lacks;
use super::{ChangeOutcome, DocumentChange};
use crate::error::{AppError, DocumentRefused};
use crate::work::Work;

/// A change that somebody asks for under a key of theirs.
#[derive(Debug, Clone, Copy)]
pub(super) struct Request<'a> {
    pub(super) hand: Hand<'a>,
    pub(super) key: &'a SendingKey,
    pub(super) asked: &'a ContentDigest,
    /// Whether it is answered when its document is removed since.
    pub(super) outlives_document: bool,
}

impl Request<'_> {
    /// What the same request did when it came before.
    ///
    /// # Errors
    /// [`DocumentRefused::KeyTaken`] when another one came under the key; [`DocumentRefused::Removed`] when its
    /// document is removed since and the request does not outlive that.
    pub(super) async fn done_before(
        self,
        work: &mut Work,
    ) -> Result<Option<DocumentChange>, AppError> {
        let project = work.project_id();
        let by = self.hand.actor.member;
        let Some(sending) = work.sending(project, by, self.key).await? else {
            return Ok(None);
        };
        if sending.asked != *self.asked {
            return Err(DocumentRefused::KeyTaken.into());
        }
        let document = work.document(project, sending.document).await?;
        let document = document.ok_or_else(|| lacks("the document", sending.document))?;
        if document.removed_at.is_some() && !self.outlives_document {
            return Err(DocumentRefused::Removed {
                path: document.path,
                version: document.head,
            }
            .into());
        }
        let mut conflicts = Vec::with_capacity(sending.conflicts.len());
        for id in sending.conflicts {
            let conflict = work.conflict(project, id).await?;
            conflicts.push(conflict.ok_or_else(|| lacks("the conflict", id))?);
        }
        Ok(Some(DocumentChange {
            document,
            version: sending.version,
            outcome: ChangeOutcome::Existing,
            conflicts,
            naming: None,
            left_name: None,
        }))
    }
}

/// The digest of all that a request asks for, part by part.
pub(super) struct Asked(Sha256);

impl Asked {
    /// Begins with what is to be done.
    pub(super) fn to(deed: &str) -> Self {
        Self(Sha256::new()).with(deed)
    }

    /// Adds a part, which stays apart from the next one whatever they hold.
    pub(super) fn with(mut self, part: impl AsRef<[u8]>) -> Self {
        let part = part.as_ref();
        self.0.update(part.len().to_be_bytes());
        self.0.update(part);
        self
    }

    /// Adds a row of parts of any length.
    pub(super) fn with_all<P: AsRef<[u8]>>(self, parts: impl ExactSizeIterator<Item = P>) -> Self {
        let count = self.with(parts.len().to_be_bytes());
        parts.fold(count, Self::with)
    }

    pub(super) fn digest(self) -> ContentDigest {
        ContentDigest::from_bytes(self.0.finalize().into())
    }
}
