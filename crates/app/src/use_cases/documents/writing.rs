//! Writing a whole document.

use yw_domain::document::{Document, DocumentKind, DocumentPath, DocumentVersion, VersionCause};
use yw_domain::ids::VersionId;
use yw_domain::item::SendingKey;
use yw_domain::run::RunKey;

use super::DocumentChange;
use super::admission::{Admitted, Place, naming, take_path};
use super::content::{Content, Made, Since, whole_file, whole_text};
use super::desk::{Desk, Hand, MOST_TRIES, outcome};
use super::finding::{found, latest, latest_text, of_version};
use super::meaning::{Meant, arrived, directory_of};
use super::sending::{Asked, Request};
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused};
use crate::records::{DocumentAt, VersionContent};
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
            None => {
                if let DocumentAt::Path(path) = &input.document {
                    self.desk.gather_before_naming(hand, path).await?;
                }
                self.create(request, &input.document, content).await
            }
            Some(from) => {
                self.desk.gather_since(hand, from).await?;
                self.change(request, &input, from, content).await
            }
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
        for _ in 0..MOST_TRIES {
            let mut work = self.desk.begin(request.hand).await?;
            if let Some(done) = request.done_before(&mut work).await? {
                return Ok(done);
            }
            let path = match at {
                DocumentAt::Path(path) => path,
                DocumentAt::Id(_) => {
                    let document = found(&mut work, at).await?;
                    return self.there_already(work, request, document, content).await;
                }
            };
            match self.desk.admit(work, path, None).await? {
                Admitted::Yes(work, place) => {
                    return self.insert(work, request, path, place, content).await;
                }
                Admitted::No(work, document) => {
                    return self.there_already(work, request, document, content).await;
                }
                Admitted::Again => {}
            }
        }
        Err(DocumentRefused::Busy.into())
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
        Ok(DocumentChange::none(document))
    }

    async fn insert(
        &self,
        mut work: Work,
        request: Request<'_>,
        path: &DocumentPath,
        place: Place,
        content: Content,
    ) -> Result<DocumentChange, AppError> {
        let project = work.project_id();
        if work.document_count(project).await? >= Document::MOST_IN_PROJECT {
            return Err(DocumentRefused::Full.into());
        }
        let (desk, hand, now) = (&self.desk, request.hand, self.desk.now());
        take_path(&mut work, &place.named.former, path).await?;
        let cause = VersionCause::Written;
        let first = hand.version(path.clone(), cause.clone(), content);
        let document = desk.insert(&mut work, first, now).await?;
        desk.remember(&mut work, request, &document, &[]).await?;
        let told = hand.told(Some(cause));
        desk.tell(&mut work, &document, told, now).await?;
        desk.finish(work, &document, true).await?;
        let Place { named, before } = place;
        // Whose path it was is told from before, as nothing says any more that the document had left it.
        let directory = directory_of(&arrived(named, &document, None));
        Ok(DocumentChange {
            version: document.head,
            naming: Some(naming(&directory, path, document.id, before)),
            document,
            outcome: outcome(true),
            conflicts: Vec::new(),
            left_name: None,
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
            let putting = Putting {
                document: &document,
                base: &base,
                sent: content.clone(),
                accepts_loss: input.accepts_loss,
            };
            let made = match &content.holds {
                VersionContent::Text(_) => self.put_text(work, request.hand, putting).await?,
                VersionContent::File(_) | VersionContent::AsBefore => {
                    (self.put_file(work, putting).await?, None)
                }
            };
            let cause = VersionCause::Written;
            let keep = self.desk.keep(request, &document, from, made, cause);
            if let Some(done) = keep.await? {
                return Ok(done);
            }
        }
        Err(DocumentRefused::Busy.into())
    }

    /// Puts a text that was made from an earlier one onto what the document says now. Answers with it what the
    /// links in these texts were found to mean, when that had a part in it.
    async fn put_text(
        &self,
        mut work: Work,
        hand: Hand<'_>,
        putting: Putting<'_>,
    ) -> Result<(Made, Option<Meant>), AppError> {
        let Putting {
            document,
            base,
            sent,
            accepts_loss,
        } = putting;
        let project = work.project_id();
        let text = work.version_text(project, base.id).await?;
        let text = text.ok_or(DocumentRefused::TextErased { version: base.id })?;
        if base.id == document.head {
            drop(work);
            let whole = move || whole_text(&text, None, sent, accepts_loss);
            return Ok((self.desk.aside(whole).await??, None));
        }
        let current = latest_text(&mut work, document).await?;
        drop(work);
        let mut texts = vec![text.clone(), current.clone()];
        if let VersionContent::Text(sent) = &sent.holds {
            texts.push(sent.clone());
        }
        let paths = [&base.path, &document.path];
        let meant = self.desk.meant(hand, texts, &paths).await?;
        let since = Since::new(current, paths.map(DocumentPath::clone), meant.directory());
        let whole = move || whole_text(&text, Some(&since), sent, accepts_loss);
        Ok((self.desk.aside(whole).await??, Some(meant)))
    }

    async fn put_file(&self, mut work: Work, putting: Putting<'_>) -> Result<Made, AppError> {
        let Putting {
            document,
            base,
            sent,
            ..
        } = putting;
        let held = base.content.clone();
        let held = held.ok_or(DocumentRefused::TextErased { version: base.id })?;
        let (_, now) = latest(&mut work, document).await?;
        Ok(whole_file(&held, &now, sent))
    }
}

/// What somebody made from the version `base` of a document, to be put onto what that holds now.
struct Putting<'a> {
    document: &'a Document,
    base: &'a DocumentVersion,
    sent: Content,
    accepts_loss: bool,
}

#[cfg(test)]
mod tests;
