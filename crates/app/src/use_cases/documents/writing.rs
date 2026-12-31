//! Writing a whole document.

use yw_domain::document::{Document, DocumentKind, DocumentPath, DocumentVersion, VersionCause};
use yw_domain::ids::VersionId;
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;

use super::DocumentChange;
use super::content::{Content, Made, whole_file, whole_text};
use super::desk::{Desk, Hand, MOST_TRIES, NewVersion, Told, outcome};
use super::finding::{Free, found, free, lacks, latest_text, naming, of_version};
use super::sending::{Asked, Request};
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused};
use crate::records::{DocumentAt, DocumentsWithPaths, VersionContent};
use crate::work::Work;

/// What a member writes, without what the document is to hold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteDocumentInput {
    /// The document.
    pub document: DocumentAt,
    /// The version that it was made from; `None` for a new document.
    pub from: Option<VersionId>,
    /// The key of this sending: the same one sent again does nothing.
    pub key: SendingKey,
    /// Whether most of the text may go.
    pub accepts_loss: bool,
    /// The run whose agent writes.
    pub run: Option<RunKey>,
}

/// Writes a whole document, a new one or another text or file of one that is there. What others changed since
/// the version it was made from stays, paragraph by paragraph.
pub struct WriteDocument {
    desk: Desk,
}

/// What is worked out beside the store.
type WorkOut = Box<dyn FnOnce() -> Result<Made, DocumentRefused> + Send>;

impl WriteDocument {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        let desk = Desk::new(deps);
        Self { desk }
    }

    /// Decides whether anything may be written before anybody reads what is sent, `size` bytes as its sender
    /// says, if they do. Answers the most bytes to read.
    ///
    /// # Errors
    /// As [`WriteDocument::execute`].
    pub async fn announce(
        &self,
        actor: &Actor,
        input: &WriteDocumentInput,
        size: Option<u64>,
    ) -> Result<u64, AppError> {
        let run = input.run.as_ref();
        let kind = self.kind(Hand { actor, run }, &input.document).await?;
        let most = kind.most_bytes();
        if size.is_some_and(|size| size > most) {
            return Err(DocumentRefused::TooLarge { kind }.into());
        }
        Ok(most)
    }

    /// Writes the document.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a document, a version or a run
    /// of the caller's that does not exist; [`AppError::Document`] when it is not written;
    /// [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: WriteDocumentInput,
        sent: Vec<u8>,
    ) -> Result<DocumentChange, AppError> {
        let run = input.run.as_ref();
        let hand = Hand { actor, run };
        let kind = self.kind(hand, &input.document).await?;
        let content = self.desk.aside(move || Content::read(kind, sent)).await??;
        let from = input.from.map(|from| from.to_string());
        let asked = Asked::to("write")
            .with(input.document.to_string())
            .with(from.unwrap_or_default())
            .with(content.digest.as_str())
            .digest();
        let request = Request {
            hand,
            key: &input.key,
            asked: &asked,
        };
        match input.from {
            None => self.create(request, &input.document, content).await,
            Some(from) => self.change(request, &input, from, content).await,
        }
    }

    /// What the document is, or is to be.
    async fn kind(&self, hand: Hand<'_>, at: &DocumentAt) -> Result<DocumentKind, AppError> {
        let mut work = self.desk.look(hand).await?;
        match at {
            DocumentAt::Path(path) => Ok(path.kind()),
            DocumentAt::Id(_) => Ok(found(&mut work, at).await?.path.kind()),
        }
    }

    async fn create(
        &self,
        request: Request<'_>,
        at: &DocumentAt,
        content: Content,
    ) -> Result<DocumentChange, AppError> {
        let mut work = self.desk.begin(request.hand).await?;
        if let Some(done) = request.done_before(&mut work).await? {
            return Ok(done);
        }
        let (path, place) = match at {
            DocumentAt::Id(_) => {
                let document = found(&mut work, at).await?;
                return self.there_already(work, request, document, content).await;
            }
            DocumentAt::Path(path) => (path, free(&mut work, path).await?),
        };
        match place {
            Free::No(document) => self.there_already(work, request, document, content).await,
            Free::Yes(named) => self.insert(work, request, path, named, content).await,
        }
    }

    /// Answers a document that is to be written as a new one and is there: nothing is left to do when it holds
    /// the same.
    async fn there_already(
        &self,
        mut work: Work,
        request: Request<'_>,
        document: Document,
        content: Content,
    ) -> Result<DocumentChange, AppError> {
        let project = work.project_id();
        let head = work.version(project, document.head).await?;
        let holds = head.and_then(|head| head.content);
        if holds.as_ref() != Some(&content.digest) {
            return Err(DocumentRefused::Exists {
                path: document.path,
                version: document.head,
            }
            .into());
        }
        let desk = &self.desk;
        desk.remember(&mut work, request, &document, &[]).await?;
        desk.finish(work, &document, false).await?;
        Ok(DocumentChange {
            version: document.head,
            document,
            outcome: outcome(false),
            conflicts: Vec::new(),
            naming: None,
        })
    }

    async fn insert(
        &self,
        mut work: Work,
        request: Request<'_>,
        path: &DocumentPath,
        named: DocumentsWithPaths,
        content: Content,
    ) -> Result<DocumentChange, AppError> {
        let project = work.project_id();
        if work.document_count(project).await? >= Document::MOST_IN_PROJECT {
            return Err(DocumentRefused::Full.into());
        }
        let (desk, hand, now) = (&self.desk, request.hand, self.desk.now());
        let cause = VersionCause::Written;
        let first = NewVersion {
            path: path.clone(),
            authors: vec![hand.author()],
            cause: cause.clone(),
            content,
        };
        let document = desk.insert(&mut work, hand, first, now).await?;
        desk.remember(&mut work, request, &document, &[]).await?;
        let told = Told {
            cause: Some(cause),
            opened: Vec::new(),
            settled: Vec::new(),
        };
        desk.tell(&mut work, hand, &document, told, now).await?;
        desk.finish(work, &document, true).await?;
        Ok(DocumentChange {
            version: document.head,
            naming: Some(naming(named, &document)),
            document,
            outcome: outcome(true),
            conflicts: Vec::new(),
        })
    }

    async fn change(
        &self,
        request: Request<'_>,
        input: &WriteDocumentInput,
        from: VersionId,
        content: Content,
    ) -> Result<DocumentChange, AppError> {
        for _ in 0..MOST_TRIES {
            let mut work = self.desk.look(request.hand).await?;
            if let Some(done) = request.done_before(&mut work).await? {
                return Ok(done);
            }
            let (document, base) = of_version(&mut work, &input.document, from).await?;
            let sent = content.clone();
            let work_out = to_work_out(&mut work, &document, &base, sent, input.accepts_loss);
            let work_out = work_out.await?;
            drop(work);
            let made = self.desk.aside(work_out).await??;
            let cause = VersionCause::Written;
            let keep = self.desk.keep(request, &document, from, made, cause);
            if let Some(done) = keep.await? {
                return Ok(done);
            }
        }
        Err(DocumentRefused::Busy.into())
    }
}

/// Reads what it takes to put what was made from the version `base` onto what the document holds now.
async fn to_work_out(
    work: &mut Work,
    document: &Document,
    base: &DocumentVersion,
    sent: Content,
    accepts_loss: bool,
) -> Result<WorkOut, AppError> {
    let erased = || AppError::from(DocumentRefused::TextErased { version: base.id });
    let project = work.project_id();
    let is_latest = base.id == document.head;
    match sent.holds {
        VersionContent::Text(_) => {
            let text = work.version_text(project, base.id).await?;
            let text = text.ok_or_else(erased)?;
            let current = if is_latest {
                None
            } else {
                Some(latest_text(work, document).await?)
            };
            Ok(Box::new(move || {
                whole_text(&text, current.as_deref(), sent, accepts_loss)
            }))
        }
        VersionContent::File(_) | VersionContent::AsBefore => {
            let held = base.content.clone().ok_or_else(erased)?;
            let head = work.version(project, document.head).await?;
            let now = head.and_then(|head| head.content);
            let now = now.ok_or_else(|| lacks("the file of the version", document.head))?;
            Ok(Box::new(move || Ok(whole_file(&held, &now, sent))))
        }
    }
}

#[cfg(test)]
mod tests;
