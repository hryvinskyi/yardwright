//! Putting a document that is there, or was, at a path.

use std::collections::BTreeSet;

use yw_domain::document::{
    ConflictEnd, Document, DocumentConflict, DocumentPath, FormerPath, VersionCause,
};
use yw_domain::ids::VersionId;
use yw_notes::replaced;

use super::DocumentChange;
use super::admission::{Admitted, naming, take_path};
use super::conflicts::authors_with;
use super::content::Content;
use super::desk::{Desk, Hand, Told, outcome, require_kept};
use super::links::{Journey, Leading, leading, relinked};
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
    /// The conflict that ends with it, as its edition is what the document is to hold.
    pub(super) settles: Option<DocumentConflict>,
}

/// A document that is to come to a path.
pub(super) struct Coming<'a> {
    /// The document as it was read.
    pub(super) document: &'a Document,
    pub(super) to: &'a DocumentPath,
    /// Where it lay when the text was written.
    pub(super) was: &'a DocumentPath,
    /// What it is to say; `None` for a file.
    pub(super) text: Option<String>,
}

/// What was found out for a document that is to come to a path.
pub(super) struct Found {
    /// As in [`Arrival`].
    pub(super) left: Option<FormerPath>,
    pub(super) meant: Meant,
    /// The text with the names that documents have once it is there.
    pub(super) text: Option<Content>,
}

impl Desk {
    /// Finds out what the document is to say at the path, and where the links in its text led before.
    ///
    /// # Errors
    /// As [`Self::look`].
    pub(super) async fn come_to(
        &self,
        hand: Hand<'_>,
        coming: Coming<'_>,
    ) -> Result<(Found, Vec<Leading>), AppError> {
        let Coming {
            document,
            to,
            was,
            text,
        } = coming;
        let texts = text.iter().cloned().collect();
        let paths = [was, to, &document.path];
        let meant = self.meant(hand, texts, &paths).await?;
        let left = meant.left_behind(document, to, hand.actor.member);
        let there = Document {
            path: to.clone(),
            removed_at: None,
            ..document.clone()
        };
        let before = meant.directory();
        let now = meant.with(&there, left.clone());
        let (was, is) = (was.clone(), to.clone());
        let coming = self.aside(move || {
            let text = text?;
            let leading = leading(&text, &before, &was);
            let journey = Journey {
                before: &before,
                now: &now,
                was: &was,
                is: &is,
            };
            let content = replaced(&text, &relinked(&text, journey).changes);
            Some((Content::relinked(content), leading))
        });
        let (text, leading) = coming.await?.unzip();
        let found = Found { left, meant, text };
        Ok((found, leading.unwrap_or_default()))
    }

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
            settles,
        } = arrival;
        let mut work = self.begin(hand).await?;
        let project = work.project_id();
        let stored = work.document(project, document.id).await?;
        if stored.as_ref() != Some(&document) || !meant.still_holds(&mut work).await? {
            return Ok(None);
        }
        if let Some(conflict) = &settles
            && work.conflict(project, conflict.id).await?.as_ref() != Some(conflict)
        {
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
        let mut version = hand.version(to.clone(), cause.clone(), content);
        let mut settled = Vec::new();
        if let Some(conflict) = &settles {
            version.authors = authors_with(conflict, hand);
            self.end_conflict(&mut work, conflict, (ConflictEnd::Taken, hand), now)
                .await?;
            settled.push(conflict.id);
        }
        self.follow(&mut work, &mut there, version, now).await?;
        let told = Told {
            settled,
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
