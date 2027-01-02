//! Bringing back a removed document, or what a document held once.

use std::collections::BTreeSet;

use yw_domain::document::{
    Directory, Document, DocumentKind, DocumentPath, DocumentVersion, Place, Standing, VersionCause,
};
use yw_domain::ids::{DocumentId, VersionId};
use yw_domain::run::RunKey;
use yw_notes::replaced;

use super::arriving::{Arrival, require_same_kind};
use super::content::Content;
use super::desk::{Desk, Hand, MOST_TRIES};
use super::finding::{ever_of_version, lacks, latest};
use super::links::{Journey, Leading, leading, relinked};
use super::{DocumentChange, DocumentPlace};
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused, Missing};
use crate::records::DocumentAt;
use crate::work::Work;

/// What a member brings back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoreDocumentInput {
    /// The document.
    pub document: DocumentAt,
    /// The latest version that the member saw. A document that was changed since stays as it is.
    pub from: VersionId,
    /// The version whose content the document is to get; `None` for what it held last.
    pub version: Option<VersionId>,
    /// Where a removed document is to lie; `None` for where it lay last.
    pub to: Option<DocumentPath>,
    /// The run whose agent brings it back.
    pub run: Option<RunKey>,
}

/// What came of bringing something back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestoredDocument {
    /// What became of the document.
    pub change: DocumentChange,
    /// The documents to which links in the text that came back lead now, and did not when it was written.
    pub led_elsewhere: Vec<DocumentPlace>,
}

/// Brings back a removed document, or gives a document what an earlier version of it held.
pub struct RestoreDocument {
    desk: Desk,
}

impl RestoreDocument {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        let desk = Desk::new(deps);
        Self { desk }
    }

    /// Brings it back. What is so already stays as it is.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a version or a run of the
    /// caller's that does not exist; [`AppError::Document`] when nothing comes back; [`AppError::Store`]
    /// when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: RestoreDocumentInput,
    ) -> Result<RestoredDocument, AppError> {
        let run = input.run.as_ref();
        let hand = Hand { actor, run };
        self.desk.gather_since(hand, input.from).await?;
        let mut work = self.desk.look(hand).await?;
        let (document, _) = ever_of_version(&mut work, &input.document, input.from).await?;
        drop(work);
        let to = input.to.as_ref().unwrap_or(&document.path);
        self.desk.gather_before_naming(hand, to).await?;
        for _ in 0..MOST_TRIES {
            let mut work = self.desk.look(hand).await?;
            let (document, _) = ever_of_version(&mut work, &input.document, input.from).await?;
            let to = input.to.clone().unwrap_or_else(|| document.path.clone());
            let source = source(&mut work, &document, input.version).await?;
            if is_done(&mut work, &document, &to, input.version, &source).await? {
                let (change, led_elsewhere) = (DocumentChange::none(document), Vec::new());
                return Ok(RestoredDocument {
                    change,
                    led_elsewhere,
                });
            }
            if document.head != input.from {
                return Err(DocumentRefused::Outdated {
                    path: document.path,
                    version: document.head,
                }
                .into());
            }
            if document.removed_at.is_none() && (document.path != to || input.version.is_none()) {
                let path = document.path;
                return Err(DocumentRefused::NotRemoved { path }.into());
            }
            require_same_kind(&document, &to)?;
            let cause = match input.version {
                Some(to) => VersionCause::WentBack { to },
                None => VersionCause::Restored,
            };
            let returning = self.work_out(work, hand, document, to, &source, cause);
            let (arrival, leading) = returning.await?;
            let directory = arrival.meant.directory();
            let Some(change) = self.desk.arrive(hand, arrival).await? else {
                continue;
            };
            let led_elsewhere = self
                .led_elsewhere(hand, &source, &directory, leading)
                .await?;
            return Ok(RestoredDocument {
                change,
                led_elsewhere,
            });
        }
        Err(DocumentRefused::Busy.into())
    }

    /// Works out what the document is to hold once it is back, with the links in it.
    async fn work_out(
        &self,
        mut work: Work,
        hand: Hand<'_>,
        document: Document,
        to: DocumentPath,
        source: &DocumentVersion,
        cause: VersionCause,
    ) -> Result<(Arrival, Vec<Leading>), AppError> {
        let project = work.project_id();
        let version = source.id;
        let erased = || DocumentRefused::TextErased { version };
        let (latest, held) = latest(&mut work, &document).await?;
        let digest = source.content.clone().ok_or_else(erased)?;
        let is_held = digest == held;
        let mut file = None;
        let mut text = None;
        match document.path.kind() {
            DocumentKind::Note => {
                let said = work.version_text(project, version).await?;
                text = Some(said.ok_or_else(erased)?);
            }
            DocumentKind::File if is_held => {}
            DocumentKind::File => {
                let bytes = work.document_file(project, &digest).await?;
                let bytes = bytes.ok_or_else(|| lacks("the file of the version", version))?;
                file = Some(Content::file(bytes));
            }
        }
        drop(work);
        let texts = text.iter().cloned().collect();
        let paths = [&source.path, &to, &document.path];
        let meant = self.desk.meant(hand, texts, &paths).await?;
        let left = meant.left_behind(&document, &to, hand.actor.member);
        let back = Document {
            path: to.clone(),
            removed_at: None,
            ..document.clone()
        };
        let before = meant.directory();
        let now = meant.with(&back, left.clone());
        let (was, is) = (source.path.clone(), to.clone());
        let returning = self.desk.aside(move || {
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
        let (content, leading) = match returning.await? {
            Some((content, leading)) => (Some(content), leading),
            None => (file, Vec::new()),
        };
        let content = content.filter(|content| content.digest != held);
        let arrival = Arrival {
            content: content.unwrap_or_else(|| Content::as_before(&latest, held)),
            document,
            to,
            left,
            meant,
            source: version,
            cause,
        };
        Ok((arrival, leading))
    }

    /// The documents to which these links of the version `source` lead now, and did not when it was made.
    async fn led_elsewhere(
        &self,
        hand: Hand<'_>,
        source: &DocumentVersion,
        directory: &Directory,
        leading: Vec<Leading>,
    ) -> Result<Vec<DocumentPlace>, AppError> {
        let mut work = self.desk.look_to_read(hand).await?;
        let project = work.project_id();
        let mut elsewhere: BTreeSet<DocumentId> = BTreeSet::new();
        for link in leading {
            let document = link.document;
            if document == source.document || elsewhere.contains(&document) {
                continue;
            }
            let then = work
                .versions_of(project, document, Some(source.id), 1)
                .await?;
            let then = then.into_iter().next().map(|then| Place {
                document,
                path: then.path,
                standing: Standing::Here,
            });
            if !link.is_led(&Directory::new(then), &source.path) {
                elsewhere.insert(document);
            }
        }
        let places = elsewhere.into_iter().filter_map(|id| {
            let path = directory.path_of(id)?.clone();
            Some(DocumentPlace { id, path })
        });
        Ok(places.collect())
    }
}

/// The version whose content comes back.
async fn source(
    work: &mut Work,
    document: &Document,
    version: Option<VersionId>,
) -> Result<DocumentVersion, AppError> {
    let project = work.project_id();
    let Some(id) = version else {
        return Ok(latest(work, document).await?.0);
    };
    let version = work.version(project, id).await?;
    let version = version.ok_or(AppError::NotFound(Missing::DocumentVersion(id)))?;
    if version.document != document.id {
        let of = work.document(project, version.document).await?;
        let of = of.ok_or_else(|| lacks("the document", version.document))?;
        return Err(DocumentRefused::VersionElsewhere {
            version: id,
            path: of.path,
        }
        .into());
    }
    Ok(version)
}

/// Whether the document is back at `to` already, with what is asked for.
async fn is_done(
    work: &mut Work,
    document: &Document,
    to: &DocumentPath,
    asked: Option<VersionId>,
    source: &DocumentVersion,
) -> Result<bool, AppError> {
    if document.removed_at.is_some() || document.path != *to {
        return Ok(false);
    }
    let Some(asked) = asked else {
        return Ok(true);
    };
    let (latest, held) = latest(work, document).await?;
    Ok(latest.cause == VersionCause::WentBack { to: asked } || source.content == Some(held))
}

#[cfg(test)]
mod tests;
