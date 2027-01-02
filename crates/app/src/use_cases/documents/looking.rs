//! The documents of a project for a block that reads them beside the use cases here, by the same rules.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

use yw_domain::document::{
    ContentDigest, Directory, Document, DocumentPath, DocumentRole, NameKey, RoleSign,
};
use yw_domain::ids::{DocumentId, ProjectId, VersionId};
use yw_domain::settings::KnowledgeSettings;
use yw_domain::statement::ParagraphDigest;
use yw_notes::{Fingerprint, Front, Note, Value};

use super::content::MARKS;
use super::desk::{Desk, Hand};
use super::finding::{found, latest_text};
use super::link_faults::Surroundings;
use super::links::{leading_to, names_in};
use super::meaning::directory_of;
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Offload, Store, StoreResult, aside};
use crate::records::{DocumentAt, DocumentFilter, ListedDocument};
use crate::work::Work;

/// Opens the knowledge bases of projects to be read.
pub struct KnowledgeReader {
    desk: Desk,
    store: Arc<dyn Store>,
    offload: Arc<dyn Offload>,
}

impl KnowledgeReader {
    /// Builds the reader.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            desk: Desk::new(deps),
            store: deps.store.clone(),
            offload: deps.offload.clone(),
        }
    }

    /// The one of the member's project.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration;
    /// [`DocumentRefused::Off`](crate::DocumentRefused::Off) without a knowledge base; [`AppError::Store`] when
    /// the store fails.
    pub async fn for_person(&self, actor: &Actor) -> Result<OpenKnowledge, AppError> {
        let hand = Hand { actor, run: None };
        let mut work = self.desk.look_to_read(hand).await?;
        let settings = self.desk.settings(&mut work).await?;
        Ok(OpenKnowledge { work, settings })
    }

    /// The one of a project, for what yw does by itself; `None` when it has none. One that takes no changes any
    /// more is read like any other.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails; [`AppError::StoredSettings`] when the settings cannot be read.
    pub async fn unattended(&self, project: ProjectId) -> Result<Option<OpenKnowledge>, AppError> {
        let mut work = Work::adopt(self.store.read().await?, project);
        let settings = self.desk.settings(&mut work).await?;
        let is_on = self.desk.is_offered() && settings.enabled;
        Ok(is_on.then_some(OpenKnowledge { work, settings }))
    }

    /// Every project that is kept here.
    ///
    /// # Errors
    /// When the store fails.
    pub async fn projects(&self) -> StoreResult<Vec<ProjectId>> {
        self.store.read().await?.project_ids().await
    }

    /// What `work` comes to, away from the threads that answer requests.
    ///
    /// # Errors
    /// When the service stops before it is done.
    pub async fn aside<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> StoreResult<T> {
        aside(&*self.offload, work).await
    }
}

/// The knowledge base of a project at one moment.
pub struct OpenKnowledge {
    work: Work,
    settings: KnowledgeSettings,
}

impl OpenKnowledge {
    /// The project.
    pub fn project(&self) -> ProjectId {
        self.work.project_id()
    }

    /// What the project says of it.
    pub const fn settings(&self) -> &KnowledgeSettings {
        &self.settings
    }

    /// The document that is meant: by its path, also by one that it has left, or by its id.
    ///
    /// # Errors
    /// [`AppError::NotFound`] when there is none; [`DocumentRefused::Removed`](crate::DocumentRefused::Removed)
    /// when it is removed.
    pub async fn found(&mut self, at: &DocumentAt) -> Result<Document, AppError> {
        found(&mut self.work, at).await
    }

    /// The document of this id, a removed one too.
    ///
    /// # Errors
    /// When the store fails.
    pub async fn document(&mut self, id: DocumentId) -> StoreResult<Option<Document>> {
        let project = self.project();
        self.work.document(project, id).await
    }

    /// The digest of what the document holds in its latest version.
    ///
    /// # Errors
    /// When the store fails.
    pub async fn digest(&mut self, document: &Document) -> StoreResult<Option<ContentDigest>> {
        let project = self.project();
        let latest = self.work.version(project, document.head).await?;
        Ok(latest.and_then(|latest| latest.content))
    }

    /// What a note says in its latest version.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails, or does not have it.
    pub async fn text(&mut self, document: &Document) -> Result<String, AppError> {
        latest_text(&mut self.work, document).await
    }

    /// The latest version of any document.
    ///
    /// # Errors
    /// When the store fails.
    pub async fn last_version(&mut self) -> StoreResult<Option<VersionId>> {
        let project = self.project();
        self.work.last_version(project).await
    }

    /// At most `most` documents whose latest version came after `version`, files and removed ones too, in the
    /// order of these versions.
    ///
    /// # Errors
    /// When the store fails.
    pub async fn changed_after(
        &mut self,
        version: VersionId,
        most: u32,
    ) -> StoreResult<Vec<Document>> {
        let project = self.project();
        self.work.documents_after(project, version, most).await
    }

    /// At most `most` documents that are not removed, in the order of their ids, those after `after`.
    ///
    /// # Errors
    /// When the store fails.
    pub async fn listed_after(
        &mut self,
        after: Option<DocumentId>,
        most: u32,
    ) -> StoreResult<Vec<ListedDocument>> {
        let project = self.project();
        let every = DocumentFilter::default();
        self.work.documents(project, &every, after, most).await
    }

    /// How many notes have a latest version after `version`, without the removed ones.
    ///
    /// # Errors
    /// When the store fails.
    pub async fn note_count_after(&mut self, version: VersionId) -> StoreResult<u64> {
        let project = self.project();
        self.work.note_count_after(project, version).await
    }

    /// How many notes have a number above `document`, or a latest version after `version`, without the removed
    /// ones.
    ///
    /// # Errors
    /// When the store fails.
    pub async fn note_count_beyond(
        &mut self,
        document: DocumentId,
        version: VersionId,
    ) -> StoreResult<u64> {
        let project = self.project();
        let counted = self.work.note_count_beyond(project, document, version);
        counted.await
    }

    /// Where every document lies, or lay, that has or had one of these names.
    ///
    /// # Errors
    /// When the store fails.
    pub async fn directory(&mut self, names: &BTreeSet<NameKey>) -> StoreResult<Directory> {
        let project = self.project();
        let named = self.work.documents_named(project, names).await?;
        Ok(directory_of(&named))
    }

    /// The same, with the removed ones beside them.
    ///
    /// # Errors
    /// When the store fails.
    pub async fn surroundings(&mut self, names: &BTreeSet<NameKey>) -> StoreResult<Surroundings> {
        let project = self.project();
        let named = self.work.documents_named(project, names).await?;
        Ok(Surroundings {
            there: directory_of(&named),
            removed: Directory::of_removed(&named.documents),
        })
    }

    /// The names that the document has and had.
    ///
    /// # Errors
    /// When the store fails.
    pub async fn names_of(&mut self, document: &Document) -> StoreResult<BTreeSet<NameKey>> {
        let project = self.project();
        let mut names = BTreeSet::from([document.path.name_key()]);
        let former = self.work.documents_named(project, &names).await?.former;
        let former = former.iter().filter(|path| path.document == document.id);
        names.extend(former.map(|path| path.path.name_key()));
        Ok(names)
    }
}

/// A note that was read where it lies.
#[derive(Debug)]
pub struct NoteAt<'p> {
    /// Its pieces.
    pub note: Note,
    pub(super) path: &'p DocumentPath,
}

impl<'p> NoteAt<'p> {
    /// Reads the text of the document at `path`.
    pub fn read(text: &str, path: &'p DocumentPath) -> Self {
        Self {
            note: Note::read(text, &MARKS),
            path,
        }
    }

    /// What it is to the project.
    pub fn role(&self, settings: &KnowledgeSettings) -> DocumentRole {
        role_at(settings, self.path, self.note.front.as_ref())
    }

    /// Whether another document took its place.
    pub fn is_superseded(&self, settings: &KnowledgeSettings) -> bool {
        let sign = &settings.superseded;
        let front = self.note.front.as_ref();
        front
            .and_then(|front| front.value(sign.field()))
            .is_some_and(|value| match value {
                Value::Word(word) => sign.is_said_by(word),
                Value::Words(words) => words.iter().any(|word| sign.is_said_by(word)),
                Value::Raw => false,
            })
    }

    /// The names of the documents that its links can mean.
    pub fn names(&self) -> BTreeSet<NameKey> {
        names_in(&self.note, std::slice::from_ref(self.path))
    }

    /// The headings above the paragraph that is known by this digest, and where its text stands, in bytes; `None`
    /// when the note has no such paragraph.
    pub fn paragraph(&self, digest: &ParagraphDigest) -> Option<(Vec<&str>, Range<usize>)> {
        let fingerprint = Fingerprint::parse(digest.as_str())?;
        let mut paragraphs = self.note.paragraphs.iter();
        let paragraph = paragraphs.find(|paragraph| paragraph.fingerprint == fingerprint)?;
        let place = paragraph.span.start..paragraph.span.end;
        Some((self.note.path(paragraph.section), place))
    }

    /// The documents to which its links lead, each by one link or more that can mean nothing else.
    pub fn leads_to(&self, directory: &Directory) -> BTreeSet<DocumentId> {
        leading_to(&self.note, directory, self.path)
    }
}

/// The role of the document at `path` with this metadata.
pub(super) fn role_at(
    settings: &KnowledgeSettings,
    path: &DocumentPath,
    front: Option<&Front>,
) -> DocumentRole {
    settings.role_of(path, |field, value| {
        let said = front.and_then(|front| front.value(field));
        said.is_some_and(|said| match said {
            Value::Word(word) => word == value,
            Value::Words(words) => words.iter().any(|word| word == value),
            Value::Raw => false,
        })
    })
}

/// Whether the text of a document tells its role, and not its path alone.
pub(super) fn role_asks_text(settings: &KnowledgeSettings) -> bool {
    settings.roles.iter().any(|rule| match rule.sign {
        RoleSign::Field { .. } => true,
        RoleSign::Folder(_) => false,
    })
}
