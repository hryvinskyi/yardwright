//! Reading the documents, what they were, and what two people made of one place of them.

use yw_domain::document::{
    ConflictState, Document, DocumentAuthor, DocumentConflict, DocumentKind, DocumentPath,
    DocumentRole, DocumentVersion, Editions,
};
use yw_domain::handle::Handle;
use yw_domain::ids::{ConflictId, DocumentId, VersionId};
use yw_domain::member::DisplayName;
use yw_notes::Note;

use super::content::{MARKS, Room, shown};
use super::desk::{Desk, Hand};
use super::finding::{ever_found, ever_of_version, lacks, latest_text, present};
use super::looking::{role_asks_text, role_at};
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused, Missing, ShownParagraphs};
use crate::named::Names;
use crate::records::{ConflictFilter, DocumentAt, DocumentFilter};
use crate::work::Work;

/// How much of a note one reading of its paragraphs answers.
const PARAGRAPHS: Room = Room {
    paragraphs: 1000,
    bytes: 2 * 1024 * 1024,
};

/// How many bytes of editions one reading of the conflicts answers; the first conflict is always there.
const MOST_IN_CONFLICTS: usize = 4 * 1024 * 1024;

/// How many conflicts are taken out of the store at once.
const CONFLICTS_AT_ONCE: u32 = 10;

/// Whoever wrote something, by the name they go by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signature {
    /// A member of the project, also one who has left it.
    Member(Handle),
    /// Somebody who is none.
    Name(DisplayName),
}

/// A version with the names of those who wrote it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedVersion {
    /// The version.
    pub version: DocumentVersion,
    /// The names of `version.authors`, in their order.
    pub authors: Vec<Signature>,
}

/// A document in one of its versions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentAsOf {
    /// The document as it is now.
    pub document: Document,
    /// The version.
    pub shown: SignedVersion,
}

/// What is known of a document without what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentFacts {
    /// The document, in the version that was asked for.
    pub at: DocumentAsOf,
    /// What its latest version makes it to the project.
    pub role: DocumentRole,
}

/// Some paragraphs of a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentParagraphs {
    /// The note. They are those of its latest version.
    pub document: Document,
    /// The paragraphs, and how many follow them.
    pub shown: ShownParagraphs,
}

/// A part of a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Portion<T, Id> {
    /// What is in it.
    pub rows: Vec<T>,
    /// The last one of them, when others follow.
    pub next: Option<Id>,
}

/// Some versions of a document, the latest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentHistory {
    /// The document as it is now.
    pub document: Document,
    /// The versions.
    pub versions: Portion<SignedVersion, VersionId>,
}

/// A conflict with the names of those in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedConflict {
    /// The conflict.
    pub conflict: DocumentConflict,
    /// Where its document lies.
    pub path: DocumentPath,
    /// The names of `conflict.authors`, in their order.
    pub authors: Vec<Signature>,
    /// Who settled it.
    pub settled_by: Option<Handle>,
}

/// Reads the documents of a project, for the people in it and their agents.
pub struct ReadDocuments {
    desk: Desk,
}

impl ReadDocuments {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        let desk = Desk::new(deps);
        Self { desk }
    }

    /// At most `most` documents in the order of their ids, which stays when a document moves.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`DocumentRefused::Off`] without a knowledge base;
    /// [`AppError::Store`] when the store fails.
    pub async fn list(
        &self,
        actor: &Actor,
        filter: &DocumentFilter,
        after: Option<DocumentId>,
        most: u32,
    ) -> Result<Portion<DocumentAsOf, DocumentId>, AppError> {
        let mut work = self.look(actor).await?;
        let project = work.project_id();
        let rows = work.documents(project, filter, after, more(most)).await?;
        let names = Names::load(&mut work).await?;
        let rows = rows.into_iter().map(|listed| {
            Ok(DocumentAsOf {
                shown: signed(&names, listed.head)?,
                document: listed.document,
            })
        });
        let rows = rows.collect::<Result<Vec<_>, AppError>>()?;
        Ok(portion(rows, most, |row| row.document.id))
    }

    /// What is known of a document, a removed one too, in its latest version or in another one.
    ///
    /// # Errors
    /// As [`Self::list`]; [`AppError::NotFound`] for a document or a version that does not exist;
    /// [`DocumentRefused::VersionElsewhere`] for a version of another document.
    pub async fn facts(
        &self,
        actor: &Actor,
        at: &DocumentAt,
        version: Option<VersionId>,
    ) -> Result<DocumentFacts, AppError> {
        if version.is_none() {
            self.gather(actor, at).await;
        }
        let mut work = self.look(actor).await?;
        let (document, version) = in_version(&mut work, at, version).await?;
        let names = Names::load(&mut work).await?;
        let role = self.role(work, &document).await?;
        let shown = signed(&names, version)?;
        Ok(DocumentFacts {
            at: DocumentAsOf { document, shown },
            role,
        })
    }

    /// The version whose content is to be read: that one, or the latest one of a document that is not removed.
    ///
    /// # Errors
    /// As [`Self::facts`]; [`DocumentRefused::Removed`] for a removed document without a version;
    /// [`DocumentRefused::TextErased`] when nothing is left of what the version held.
    pub async fn version(
        &self,
        actor: &Actor,
        at: &DocumentAt,
        version: Option<VersionId>,
    ) -> Result<DocumentVersion, AppError> {
        let is_latest = version.is_none();
        if is_latest {
            self.gather(actor, at).await;
        }
        let mut work = self.look(actor).await?;
        let (document, version) = in_version(&mut work, at, version).await?;
        if is_latest {
            present(document)?;
        }
        if version.content.is_none() {
            return Err(erased(&version));
        }
        Ok(version)
    }

    /// What a version holds, byte by byte.
    ///
    /// # Errors
    /// As [`Self::list`]; [`DocumentRefused::TextErased`] when it was erased meanwhile.
    pub async fn content(
        &self,
        actor: &Actor,
        version: &DocumentVersion,
    ) -> Result<Vec<u8>, AppError> {
        let mut work = self.look(actor).await?;
        let project = work.project_id();
        let content = match version.path.kind() {
            DocumentKind::Note => {
                let text = work.version_text(project, version.id).await?;
                text.map(String::into_bytes)
            }
            DocumentKind::File => match &version.content {
                Some(digest) => work.document_file(project, digest).await?,
                None => None,
            },
        };
        content.ok_or_else(|| erased(version))
    }

    /// The paragraphs of a note as it is now, without the first `skip`.
    ///
    /// # Errors
    /// As [`Self::list`]; [`AppError::NotFound`] for a document that does not exist;
    /// [`DocumentRefused::Removed`] and [`DocumentRefused::NotANote`].
    pub async fn paragraphs(
        &self,
        actor: &Actor,
        at: &DocumentAt,
        skip: usize,
    ) -> Result<DocumentParagraphs, AppError> {
        self.gather(actor, at).await;
        let mut work = self.look(actor).await?;
        let document = present(ever_found(&mut work, at).await?)?;
        match document.path.kind() {
            DocumentKind::Note => {}
            DocumentKind::File => {
                let path = document.path;
                return Err(DocumentRefused::NotANote { path }.into());
            }
        }
        let text = latest_text(&mut work, &document).await?;
        drop(work);
        let shown = self.desk.aside(move || {
            let note = Note::read(&text, &MARKS);
            let numbers: Vec<usize> = (skip..note.paragraphs.len()).collect();
            shown(&text, &note, &numbers, PARAGRAPHS)
        });
        Ok(DocumentParagraphs {
            shown: shown.await?,
            document,
        })
    }

    /// At most `most` versions of a document, a removed one too, the latest first: those before `before`.
    ///
    /// # Errors
    /// As [`Self::list`]; [`AppError::NotFound`] for a document that does not exist.
    pub async fn history(
        &self,
        actor: &Actor,
        at: &DocumentAt,
        before: Option<VersionId>,
        most: u32,
    ) -> Result<DocumentHistory, AppError> {
        let mut work = self.look(actor).await?;
        let project = work.project_id();
        let document = ever_found(&mut work, at).await?;
        let versions = work.versions_of(project, document.id, before, more(most));
        let versions = versions.await?;
        let names = Names::load(&mut work).await?;
        let versions = versions.into_iter().map(|version| signed(&names, version));
        let versions = versions.collect::<Result<Vec<_>, _>>()?;
        Ok(DocumentHistory {
            document,
            versions: portion(versions, most, |one| one.version.id),
        })
    }

    /// Conflicts in the order in which they appeared, those of `at` or of every document: at most `most`, and
    /// fewer when their texts are long.
    ///
    /// # Errors
    /// As [`Self::list`]; [`AppError::NotFound`] for a document that does not exist.
    pub async fn conflicts(
        &self,
        actor: &Actor,
        at: Option<&DocumentAt>,
        settled: bool,
        mut after: Option<ConflictId>,
        most: u32,
    ) -> Result<Portion<SignedConflict, ConflictId>, AppError> {
        let mut work = self.look(actor).await?;
        let project = work.project_id();
        let document = match at {
            Some(at) => Some(ever_found(&mut work, at).await?.id),
            None => None,
        };
        let filter = ConflictFilter { document, settled };
        let names = Names::load(&mut work).await?;
        let most = usize::try_from(most).unwrap_or(usize::MAX);
        let mut rows = Vec::new();
        let mut bytes = 0;
        loop {
            let found = work.conflicts(project, filter, after, CONFLICTS_AT_ONCE);
            let found = found.await?;
            if found.is_empty() {
                return Ok(Portion { rows, next: None });
            }
            for conflict in found {
                bytes += length(&conflict.state);
                let is_full = rows.len() == most || bytes > MOST_IN_CONFLICTS;
                if is_full && !rows.is_empty() {
                    return Ok(Portion { rows, next: after });
                }
                after = Some(conflict.id);
                rows.push(signed_conflict(&mut work, &names, conflict).await?);
            }
        }
    }

    /// The edition of a conflict that is not in the document, and the path of the document.
    ///
    /// # Errors
    /// As [`Self::list`]; [`AppError::NotFound`] for a conflict that does not exist;
    /// [`DocumentRefused::ConflictSettled`] once it is settled.
    pub async fn other_edition(
        &self,
        actor: &Actor,
        id: ConflictId,
    ) -> Result<(DocumentPath, Vec<u8>), AppError> {
        let mut work = self.look(actor).await?;
        let project = work.project_id();
        let conflict = work.conflict(project, id).await?;
        let conflict = conflict.ok_or(AppError::NotFound(Missing::DocumentConflict(id)))?;
        let document = work.document(project, conflict.document).await?;
        let document = document.ok_or_else(|| lacks("the document", conflict.document))?;
        let edition = match conflict.state {
            ConflictState::Settled { end, .. } => {
                return Err(DocumentRefused::ConflictSettled { end }.into());
            }
            ConflictState::Open(Editions::Text { other, .. } | Editions::Removed { other, .. }) => {
                other.into_bytes()
            }
            ConflictState::Open(Editions::File { other }) => {
                let file = work.document_file(project, &other).await?;
                file.ok_or_else(|| lacks("the file of the conflict", id))?
            }
        };
        Ok((document.path, edition))
    }

    /// Makes a version of what was written live, so that it is read too. Where that fails, the latest version is
    /// read.
    async fn gather(&self, actor: &Actor, at: &DocumentAt) {
        let hand = Hand { actor, run: None };
        if let Err(error) = self.desk.gather_at(hand, at).await {
            tracing::debug!(
                code = error.code(),
                "a document is read without what was written live"
            );
        }
    }

    async fn look(&self, actor: &Actor) -> Result<Work, AppError> {
        let hand = Hand { actor, run: None };
        self.desk.look_to_read(hand).await
    }

    /// What the document is to the project by what it says now.
    async fn role(&self, mut work: Work, document: &Document) -> Result<DocumentRole, AppError> {
        let settings = self.desk.settings(&mut work).await?;
        let is_note = document.path.kind() == DocumentKind::Note;
        if !is_note || !role_asks_text(&settings) {
            return Ok(role_at(&settings, &document.path, None));
        }
        let text = latest_text(&mut work, document).await?;
        drop(work);
        let path = document.path.clone();
        let role = self.desk.aside(move || {
            let front = Note::read(&text, &MARKS).front;
            role_at(&settings, &path, front.as_ref())
        });
        Ok(role.await?)
    }
}

/// A document that is or was there, in its latest version or in another one.
async fn in_version(
    work: &mut Work,
    at: &DocumentAt,
    version: Option<VersionId>,
) -> Result<(Document, DocumentVersion), AppError> {
    if let Some(version) = version {
        return ever_of_version(work, at, version).await;
    }
    let document = ever_found(work, at).await?;
    let project = work.project_id();
    let latest = work.version(project, document.head).await?;
    let latest = latest.ok_or_else(|| lacks("the version", document.head))?;
    Ok((document, latest))
}

async fn signed_conflict(
    work: &mut Work,
    names: &Names,
    conflict: DocumentConflict,
) -> Result<SignedConflict, AppError> {
    let project = work.project_id();
    let document = work.document(project, conflict.document).await?;
    let document = document.ok_or_else(|| lacks("the document", conflict.document))?;
    Ok(SignedConflict {
        path: document.path,
        authors: signatures(names, &conflict.authors)?,
        settled_by: match &conflict.state {
            ConflictState::Open(_) => None,
            ConflictState::Settled { by, .. } => Some(names.handle(*by)?),
        },
        conflict,
    })
}

/// How many bytes of text a conflict has.
fn length(state: &ConflictState) -> usize {
    match state {
        ConflictState::Open(Editions::Text {
            common,
            current,
            other,
            ..
        }) => common.len() + current.len() + other.len(),
        ConflictState::Open(Editions::Removed { common, other }) => common.len() + other.len(),
        ConflictState::Open(Editions::File { .. }) | ConflictState::Settled { .. } => 0,
    }
}

fn erased(version: &DocumentVersion) -> AppError {
    let version = version.id;
    DocumentRefused::TextErased { version }.into()
}

fn signed(names: &Names, version: DocumentVersion) -> Result<SignedVersion, AppError> {
    Ok(SignedVersion {
        authors: signatures(names, &version.authors)?,
        version,
    })
}

fn signatures(names: &Names, authors: &[DocumentAuthor]) -> Result<Vec<Signature>, AppError> {
    let signatures = authors.iter().map(|author| match author {
        DocumentAuthor::Member(member) => names.handle(*member).map(Signature::Member),
        DocumentAuthor::Name(name) => Ok(Signature::Name(name.clone())),
    });
    signatures.collect()
}

/// How many rows to read for `most` of them: one more tells that others follow.
pub(super) const fn more(most: u32) -> u32 {
    most.saturating_add(1)
}

pub(super) fn portion<T, Id>(mut rows: Vec<T>, most: u32, id: impl Fn(&T) -> Id) -> Portion<T, Id> {
    let most = usize::try_from(most).unwrap_or(usize::MAX);
    let is_cut = rows.len() > most;
    rows.truncate(most);
    let next = if is_cut { rows.last().map(id) } else { None };
    Portion { rows, next }
}

#[cfg(test)]
mod tests;
