//! A project with a knowledge base, for the tests of its documents.

use std::collections::VecDeque;
use std::fmt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;

use yw_domain::document::{Document, DocumentConflict, DocumentPath, DocumentVersion};
use yw_domain::event::{DocumentChanged, EventKind};
use yw_domain::ids::{DocumentId, VersionId};
use yw_domain::item::SendingKey;
use yw_joint_text::{Damaged, JointText, Known, Writer};
use yw_notes::{Edit, Fingerprint, Note, ParagraphAt};

use super::content::MARKS;
use super::{
    DocumentChange, EditDocument, EditDocumentInput, EraseDocumentTexts, EraseDocumentTextsInput,
    MoveDocument, MoveDocumentInput, RemoveDocument, RemoveDocumentInput, RewriteDocumentLinks,
    WriteDocument, WriteDocumentInput,
};
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused};
use crate::ports::{self, JointTexts, JointTurn, Offload, StoreError, StoreResult};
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
pub(super) fn refusal<T: fmt::Debug>(result: Result<T, AppError>) -> DocumentRefused {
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
        let mut env = Env::with_settings(ON).await;
        env.deps.joint_texts = Arc::new(YjsTexts::default());
        Self {
            env,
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

    /// Writes a new document as alice, and answers its id.
    pub(super) async fn begin(&self, path: &str, text: &str) -> DocumentId {
        let made = self.write(self.alice(), path, None, text).await;
        made.unwrap().document.id
    }

    /// What the document says once `who` has written `text` over its latest version.
    pub(super) async fn overwrite(&self, who: &Actor, path: &str, id: DocumentId, text: &str) {
        let head = self.document(id).await.head;
        self.write(who, path, Some(head), text).await.unwrap();
    }

    /// Moves the document from its latest version.
    pub(super) async fn put_at(
        &self,
        who: &Actor,
        id: DocumentId,
        to: &str,
    ) -> Result<DocumentChange, AppError> {
        let input = MoveDocumentInput {
            document: DocumentAt::Id(id),
            to: path(to),
            from: self.document(id).await.head,
            run: None,
        };
        MoveDocument::new(&self.env.deps).execute(who, input).await
    }

    /// Runs the pass that rewrites links, to its end.
    pub(super) async fn rewrite_links(&self) {
        let rewrite = RewriteDocumentLinks::new(&self.env.deps);
        rewrite.execute().await.unwrap();
        let mut tx = self.env.deps.store.read().await.unwrap();
        let left = tx.rewriting_paths(self.env.project).await.unwrap();
        assert_eq!(left, [], "the pass is not through");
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

    /// Removes the document as alice.
    pub(super) async fn remove(&self, id: DocumentId) -> DocumentChange {
        let input = RemoveDocumentInput {
            document: DocumentAt::Id(id),
            from: self.document(id).await.head,
            run: None,
        };
        let remove = RemoveDocument::new(&self.env.deps);
        remove.execute(self.alice(), input).await.unwrap()
    }

    /// Erases what one version of the document held.
    pub(super) async fn erase(&self, id: DocumentId, version: VersionId) {
        let input = EraseDocumentTextsInput {
            document: DocumentAt::Id(id),
            versions: [version].into_iter().collect(),
        };
        let erase = EraseDocumentTexts::new(&self.env.deps);
        erase.execute(self.alice(), input).await.unwrap();
    }

    /// The same project, where alice adds a paragraph to the document at `path` each of the first `times`
    /// that something is worked out beside the store.
    pub(super) fn meddled(&self, path: &str, times: u32) -> Dependencies {
        self.meddled_with(path, (1..=times).rev().map(|time| format!("Alice, {time}")))
    }

    /// The same with these paragraphs, one after another.
    pub(super) fn meddled_with(
        &self,
        path: &str,
        paragraphs: impl IntoIterator<Item = String>,
    ) -> Dependencies {
        let meddling = Meddling {
            edit: EditDocument::new(&self.env.deps),
            alice: self.alice().clone(),
            document: at(path),
            left: Mutex::new(paragraphs.into_iter().collect()),
        };
        Dependencies {
            offload: Arc::new(meddling),
            ..self.env.deps.clone()
        }
    }
}

/// Puts joint texts together with the block that the service has for it, under numbers in a row.
#[derive(Default)]
struct YjsTexts(AtomicU64);

fn sound<T>(made: Result<T, Damaged>) -> StoreResult<T> {
    made.map_err(|damaged| StoreError::Corrupt {
        what: damaged.to_string(),
    })
}

impl JointTexts for YjsTexts {
    fn number(&self) -> u64 {
        1_000_000 + self.0.fetch_add(1, Ordering::Relaxed)
    }

    fn begin(&self, text: &str, writer: u64) -> StoreResult<Vec<u8>> {
        sound(JointText::begun(text, Writer::of(writer)).and_then(|begun| begun.state()))
    }

    fn turn_into(&self, state: &[u8], text: &str, writer: u64) -> StoreResult<Option<JointTurn>> {
        let joint = sound(JointText::kept(state, [], Writer::of(writer)))?;
        if sound(joint.turn_into(text))?.is_none() {
            return Ok(None);
        }
        Ok(Some(JointTurn {
            state: sound(joint.state())?,
            has_written: sound(joint.known())?.has(Writer::of(writer)),
        }))
    }

    fn gather(&self, state: &[u8], edits: &[&[u8]]) -> StoreResult<ports::JointText> {
        let writer = Writer::of(self.number());
        let joint = sound(JointText::kept(state, edits.iter().copied(), writer))?;
        Ok(ports::JointText {
            text: sound(joint.text())?,
            state: sound(joint.state())?,
        })
    }

    fn look(
        &self,
        state: &[u8],
        edits: &[&[u8]],
        known: &[u8],
        writer: u64,
    ) -> StoreResult<ports::JointLook> {
        let own = Writer::of(self.number());
        let joint = sound(JointText::kept(state, edits.iter().copied(), own))?;
        let has = sound(joint.known())?;
        Ok(ports::JointLook {
            text: sound(joint.text())?,
            has_writer: has.has(Writer::of(writer)),
            has_all: Known::read(known).is_ok_and(|known| has.covers(&known)),
        })
    }
}

struct Meddling {
    edit: EditDocument,
    alice: Actor,
    document: DocumentAt,
    left: Mutex<VecDeque<String>>,
}

#[async_trait]
impl Offload for Meddling {
    async fn run(&self, work: Box<dyn FnOnce() + Send>) {
        work();
        let (text, left) = {
            let mut left = self.left.lock().unwrap();
            let Some(text) = left.pop_front() else {
                return;
            };
            (text, left.len())
        };
        let input = EditDocumentInput {
            document: self.document.clone(),
            edits: vec![Edit::Under {
                headings: Vec::new(),
                text,
            }],
            key: key(&format!("meddled-{left}")),
            run: None,
        };
        self.edit.execute(&self.alice, input).await.unwrap();
    }
}
