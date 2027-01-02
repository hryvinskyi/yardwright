//! Moving a document to another path.

use yw_domain::document::{Document, DocumentKind, DocumentPath, DocumentVersion, VersionCause};
use yw_domain::ids::VersionId;
use yw_domain::run::RunKey;
use yw_notes::replaced;

use super::DocumentChange;
use super::arriving::{Arrival, require_same_kind};
use super::content::Content;
use super::desk::{Desk, Hand, MOST_TRIES};
use super::finding::{latest, latest_text, of_version};
use super::links::{Journey, relinked};
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused};
use crate::ports::StoreResult;
use crate::records::DocumentAt;
use crate::work::Work;

/// How many versions are read at once to see whether the document was moved.
const VERSIONS_AT_ONCE: u32 = 100;

/// Where a member moves a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MoveDocumentInput {
    /// The document.
    pub document: DocumentAt,
    /// Where it is to lie. It gets this name in the same request.
    pub to: DocumentPath,
    /// The version that the member saw. Whatever was written since stays; only another move is in the way.
    pub from: VersionId,
    /// The run whose agent moves it.
    pub run: Option<RunKey>,
}

/// Moves a document, which stays the same one with its history. What it says by its folder leads where it led,
/// and the old path leads to it. The links in other documents are rewritten afterwards.
pub struct MoveDocument {
    desk: Desk,
}

impl MoveDocument {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        let desk = Desk::new(deps);
        Self { desk }
    }

    /// Moves the document. One that lies there already stays as it is.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a version or a run of the
    /// caller's that does not exist; [`AppError::Document`] when it is not moved; [`AppError::Store`] when
    /// the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: MoveDocumentInput,
    ) -> Result<DocumentChange, AppError> {
        let run = input.run.as_ref();
        let hand = Hand { actor, run };
        self.desk.gather_since(hand, input.from).await?;
        self.desk.gather_before_naming(hand, &input.to).await?;
        for _ in 0..MOST_TRIES {
            let mut work = self.desk.look(hand).await?;
            let (document, seen) = of_version(&mut work, &input.document, input.from).await?;
            if document.path == input.to {
                return Ok(DocumentChange::none(document));
            }
            if moved_since(&mut work, &document, &seen).await? {
                return Err(DocumentRefused::Outdated {
                    path: document.path,
                    version: document.head,
                }
                .into());
            }
            require_same_kind(&document, &input.to)?;
            let arrival = self.work_out(work, hand, document, &input.to).await?;
            if let Some(done) = self.desk.arrive(hand, arrival).await? {
                return Ok(done);
            }
        }
        Err(DocumentRefused::Busy.into())
    }

    /// Works out what the document is to hold at its new path.
    async fn work_out(
        &self,
        mut work: Work,
        hand: Hand<'_>,
        document: Document,
        to: &DocumentPath,
    ) -> Result<Arrival, AppError> {
        let (version, digest) = latest(&mut work, &document).await?;
        let text = match document.path.kind() {
            DocumentKind::Note => Some(latest_text(&mut work, &document).await?),
            DocumentKind::File => None,
        };
        drop(work);
        let paths = [document.path.clone(), to.clone()];
        let texts = text.iter().cloned().collect();
        let meant = self.desk.meant(hand, texts, &paths.each_ref()).await?;
        let left = meant.left_behind(&document, to, hand.actor.member);
        let moved = Document {
            path: to.clone(),
            ..document.clone()
        };
        let before = meant.directory();
        let now = meant.with(&moved, left.clone());
        let said = self.desk.aside(move || {
            let text = text?;
            let [was, is] = &paths;
            let (before, now) = (&before, &now);
            let changes = relinked(
                &text,
                Journey {
                    before,
                    now,
                    was,
                    is,
                },
            )
            .changes;
            (!changes.is_empty()).then(|| Content::relinked(replaced(&text, &changes)))
        });
        let content = said.await?;
        Ok(Arrival {
            content: content.unwrap_or_else(|| Content::as_before(&version, digest)),
            document,
            to: to.clone(),
            left,
            meant,
            source: version.id,
            cause: VersionCause::Moved,
            settles: None,
        })
    }
}

/// Whether the document was put at another path after the version `seen`, also when it came back since.
async fn moved_since(
    work: &mut Work,
    document: &Document,
    seen: &DocumentVersion,
) -> StoreResult<bool> {
    let project = work.project_id();
    let mut before = None;
    loop {
        let versions = work.versions_of(project, document.id, before, VERSIONS_AT_ONCE);
        let versions = versions.await?;
        let later = versions.iter().take_while(|version| version.id > seen.id);
        if later.clone().any(|version| version.path != seen.path) {
            return Ok(true);
        }
        let is_through = later.count() < versions.len();
        before = versions.last().map(|version| version.id);
        if is_through || before.is_none() {
            return Ok(false);
        }
    }
}

#[cfg(test)]
mod tests;
