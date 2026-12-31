//! A project with a knowledge base, for the tests of its documents.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use async_trait::async_trait;

use yw_domain::document::{Document, DocumentConflict, DocumentPath, DocumentVersion};
use yw_domain::event::{DocumentChanged, EventKind};
use yw_domain::ids::{DocumentId, VersionId};
use yw_domain::item::SendingKey;
use yw_notes::{Edit, Fingerprint, Note, ParagraphAt};

use super::content::MARKS;
use super::{DocumentChange, EditDocument, EditDocumentInput, WriteDocument, WriteDocumentInput};
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused};
use crate::ports::Offload;
use crate::records::{ConflictFilter, DocumentAt};
use crate::use_cases::testing::Env;

pub(super) const ON: &str = r#"{"knowledge": {"enabled": true}}"#;

/// The project, and how many keys the tests have given to their requests.
pub(super) struct Base {
    pub(super) env: Env,
    keys: AtomicU32,
}

pub(super) fn path(text: &str) -> DocumentPath {
    DocumentPath::parse(text).unwrap()
}

pub(super) fn at(text: &str) -> DocumentAt {
    DocumentAt::Path(path(text))
}

pub(super) fn key(text: &str) -> SendingKey {
    SendingKey::parse(text).unwrap()
}

/// Why the document was not changed.
#[track_caller]
pub(super) fn refusal(result: Result<DocumentChange, AppError>) -> DocumentRefused {
    match result {
        Err(AppError::Document(refused)) => *refused,
        other => panic!("not a refusal about a document: {other:?}"),
    }
}

/// The fingerprint of the paragraph with this number.
pub(super) fn fingerprint(text: &str, number: usize) -> Fingerprint {
    Note::read(text, &MARKS).paragraphs[number].fingerprint
}

/// The paragraph with this number, named by no more than its fingerprint.
pub(super) fn paragraph(text: &str, number: usize) -> ParagraphAt {
    ParagraphAt {
        fingerprint: fingerprint(text, number),
        headings: None,
        nth: None,
    }
}

impl Base {
    pub(super) async fn new() -> Self {
        Self {
            env: Env::with_settings(ON).await,
            keys: AtomicU32::new(0),
        }
    }

    pub(super) fn alice(&self) -> &Actor {
        &self.env.alice.actor
    }

    pub(super) fn bob(&self) -> &Actor {
        &self.env.bob.actor
    }

    /// A key that no other request has.
    pub(super) fn new_key(&self) -> SendingKey {
        let number = self.keys.fetch_add(1, Ordering::Relaxed);
        key(&format!("request-{number}"))
    }

    pub(super) fn input(&self, path: &str, from: Option<VersionId>) -> WriteDocumentInput {
        WriteDocumentInput {
            document: at(path),
            from,
            key: self.new_key(),
            accepts_loss: false,
            run: None,
        }
    }

    pub(super) async fn send(
        &self,
        who: &Actor,
        input: WriteDocumentInput,
        sent: impl AsRef<[u8]>,
    ) -> Result<DocumentChange, AppError> {
        let write = WriteDocument::new(&self.env.deps);
        write.execute(who, input, sent.as_ref().to_vec()).await
    }

    /// Writes the document under a key of its own.
    pub(super) async fn write(
        &self,
        who: &Actor,
        path: &str,
        from: Option<VersionId>,
        sent: impl AsRef<[u8]>,
    ) -> Result<DocumentChange, AppError> {
        self.send(who, self.input(path, from), sent).await
    }

    /// Changes paragraphs under a key of its own.
    pub(super) async fn edit(
        &self,
        who: &Actor,
        path: &str,
        edits: Vec<Edit>,
    ) -> Result<DocumentChange, AppError> {
        let input = EditDocumentInput {
            document: at(path),
            edits,
            key: self.new_key(),
            run: None,
        };
        EditDocument::new(&self.env.deps).execute(who, input).await
    }

    pub(super) async fn document(&self, id: DocumentId) -> Document {
        let mut tx = self.env.deps.store.read().await.unwrap();
        tx.document(self.env.project, id).await.unwrap().unwrap()
    }

    /// What the document says.
    pub(super) async fn text(&self, id: DocumentId) -> String {
        let head = self.document(id).await.head;
        let mut tx = self.env.deps.store.read().await.unwrap();
        let text = tx.version_text(self.env.project, head).await.unwrap();
        text.unwrap()
    }

    /// The versions of the document, the latest first.
    pub(super) async fn versions(&self, id: DocumentId) -> Vec<DocumentVersion> {
        let mut tx = self.env.deps.store.read().await.unwrap();
        let versions = tx.versions_of(self.env.project, id, None, 100);
        versions.await.unwrap()
    }

    /// The conflicts of the document, the settled ones too.
    pub(super) async fn conflicts(&self, id: DocumentId) -> Vec<DocumentConflict> {
        let filter = ConflictFilter {
            document: Some(id),
            settled: true,
        };
        let mut tx = self.env.deps.store.read().await.unwrap();
        let conflicts = tx.conflicts(self.env.project, filter, None, 100);
        conflicts.await.unwrap()
    }

    /// What was told of the documents so far.
    pub(super) async fn told(&self) -> Vec<DocumentChanged> {
        let events = self.env.kinds_after(0).await.into_iter();
        events
            .filter_map(|kind| match kind {
                EventKind::DocumentChanged(changed) => Some(changed),
                _ => None,
            })
            .collect()
    }

    /// Marks the document as removed, as its removal does.
    pub(super) async fn remove(&self, id: DocumentId) {
        let mut document = self.document(id).await;
        document.removed_at = Some(self.env.now());
        let mut tx = self.env.deps.store.begin().await.unwrap();
        let project = self.env.project;
        tx.update_document(project, &document).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// Erases what one version of the document held.
    pub(super) async fn erase(&self, id: DocumentId, version: VersionId) {
        let versions = [version].into_iter().collect();
        let mut tx = self.env.deps.store.begin().await.unwrap();
        let project = self.env.project;
        tx.erase_contents(project, id, &versions).await.unwrap();
        tx.commit().await.unwrap();
    }

    /// The same project, where alice adds a paragraph to the document at `path` each of the first `times`
    /// that something is worked out beside the store.
    pub(super) fn meddled(&self, path: &str, times: u32) -> Dependencies {
        let meddling = Meddling {
            edit: EditDocument::new(&self.env.deps),
            alice: self.alice().clone(),
            document: at(path),
            left: AtomicU32::new(times),
        };
        Dependencies {
            offload: Arc::new(meddling),
            ..self.env.fakes.dependencies()
        }
    }
}

struct Meddling {
    edit: EditDocument,
    alice: Actor,
    document: DocumentAt,
    left: AtomicU32,
}

#[async_trait]
impl Offload for Meddling {
    async fn run(&self, work: Box<dyn FnOnce() + Send>) {
        work();
        let left = self.left.load(Ordering::Relaxed);
        if left == 0 {
            return;
        }
        self.left.store(left - 1, Ordering::Relaxed);
        let input = EditDocumentInput {
            document: self.document.clone(),
            edits: vec![Edit::Under {
                headings: Vec::new(),
                text: format!("Alice, {left}"),
            }],
            key: key(&format!("meddled-{left}")),
            run: None,
        };
        self.edit.execute(&self.alice, input).await.unwrap();
    }
}
