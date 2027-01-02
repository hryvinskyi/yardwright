//! Putting a document that is there, or was, at a path.

use std::collections::BTreeSet;

use yw_domain::document::{Document, DocumentPath, FormerPath, VersionCause};
use yw_domain::ids::VersionId;

use super::DocumentChange;
use super::admission::{Admitted, naming, take_path};
use super::content::Content;
use super::desk::{Desk, Hand, Told, outcome, require_kept};
use super::meaning::Meant;
use crate::error::{AppError, DocumentRefused};

/// A version that a document is to get at a path, worked out for what was read.
pub(super) struct Arrival {
    /// The document as it was read.
    pub(super) document: Document,
    pub(super) to: DocumentPath,
    /// The path that it leaves, when links that say it are to lead to the document still.
    pub(super) left: Option<FormerPath>,
    /// Whose the names in both paths were, and in the links of its text.
    pub(super) meant: Meant,
    /// The version whose content it is.
    pub(super) source: VersionId,
    pub(super) content: Content,
    pub(super) cause: VersionCause,
}

impl Desk {
    /// Stores the version, and brings the document back when it was removed; `None` when what was read is not so
    /// any more.
    ///
    /// # Errors
    /// [`DocumentRefused::Exists`] when another document lies at the path; as [`Desk::admit`] when it may not
    /// be taken; [`DocumentRefused::Full`] when the project has no room for one that comes back;
    /// [`DocumentRefused::TextErased`] when nothing is left of the version whose content it is.
    pub(super) async fn arrive(
        &self,
        hand: Hand<'_>,
        arrival: Arrival,
    ) -> Result<Option<DocumentChange>, AppError> {
        let Arrival {
            document,
            to,
            left,
            meant,
            source,
            content,
            cause,
        } = arrival;
        let mut work = self.begin(hand).await?;
        let project = work.project_id();
        let stored = work.document(project, document.id).await?;
        if stored.as_ref() != Some(&document) || !meant.still_holds(&mut work).await? {
            return Ok(None);
        }
        require_kept(&mut work, source).await?;
        let was_removed = document.removed_at.is_some();
        let stays = !was_removed && document.path == to;
        let mut before = BTreeSet::new();
        if !stays {
            (work, before) = match self.admit(work, &to, Some(document.id)).await? {
                Admitted::Yes(work, place) => (work, place.before),
                Admitted::No(_, other) => {
                    return Err(DocumentRefused::Exists {
                        path: other.path,
                        version: other.head,
                    }
                    .into());
                }
                Admitted::Again => return Ok(None),
            };
            if was_removed && work.document_count(project).await? >= Document::MOST_IN_PROJECT {
                return Err(DocumentRefused::Full.into());
            }
            take_path(&mut work, meant.former(), &to).await?;
            if let Some(left) = &left {
                work.put_former_path(project, left).await?;
            }
        }
        let now = self.now();
        let mut there = Document {
            removed_at: None,
            ..document.clone()
        };
        let version = hand.version(to.clone(), cause.clone(), content);
        self.follow(&mut work, &mut there, version, now).await?;
        let told = Told {
            was: (document.path != to).then(|| document.path.clone()),
            ..hand.told(Some(cause))
        };
        self.tell(&mut work, &there, told, now).await?;
        self.finish(work, &there, true).await?;
        let directory = meant.with(&there, left);
        let lost_name = document.path.name_key() != to.name_key();
        let of_old = || naming(&directory, &document.path, there.id, BTreeSet::new());
        Ok(Some(DocumentChange {
            version: there.head,
            naming: (!stays).then(|| naming(&directory, &to, there.id, before)),
            left_name: lost_name.then(of_old),
            document: there,
            outcome: outcome(true),
            conflicts: Vec::new(),
        }))
    }
}

/// Refuses a path that would make a note of a file, or a file of a note.
pub(super) fn require_same_kind(
    document: &Document,
    to: &DocumentPath,
) -> Result<(), DocumentRefused> {
    if document.path.kind() == to.kind() {
        return Ok(());
    }
    let path = document.path.clone();
    Err(DocumentRefused::KindChanged { path })
}
