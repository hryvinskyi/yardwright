//! Documents into which several people write at the same time.
//!
//! What they write is kept edit by edit behind a state, whose text is that of one version. It becomes a version
//! once they pause, or when somebody else is to change or to read the document. The state catches up with
//! versions that came in another way when somebody needs it.

mod joining;
mod looking;
mod renewing;
mod tickets;

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::Arc;

use time::{Duration, OffsetDateTime};

use yw_domain::document::{
    ContentDigest, Document, DocumentAuthor, DocumentKind, DocumentPath, VersionCause,
};
use yw_domain::ids::{DocumentId, ProjectId, VersionId};

use super::content::Content;
use super::desk::{Desk, Hand, MOST_TRIES, NewVersion, Told};
use super::finding::{ever_found, lacks, latest, latest_text, named, present};
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused, Missing};
use crate::ports::{JointTexts, StoreError, StoreResult};
use crate::records::{DocumentAt, LiveDue, LiveEdit, LiveMark, LiveState};
use crate::use_cases::SignedIn;
use crate::work::Work;

pub use joining::{Confirmed, Held, Joined, RejoinBase};
pub use looking::{LiveLook, LivePerson};
pub use tickets::LiveTickets;

use renewing::LONGEST_STATE;

/// How long nothing is written before what was written becomes a version.
const QUIET: Duration = Duration::seconds(30);

/// How long it waits at most while somebody goes on writing.
const LONGEST: Duration = Duration::minutes(10);

/// How many edits may wait, and how many bytes of them.
const MOST_EDITS: u64 = 600;
const MOST_BYTES: u64 = 1024 * 1024;

/// A document that can be written live, as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveDocument {
    /// The document. Its latest version has the text of the state.
    pub document: Document,
    /// The state.
    pub state: LiveState,
    /// What was written since, in its order.
    pub edits: Vec<LiveEdit>,
}

/// Something that somebody wrote into an open document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveWriting {
    /// The document.
    pub document: DocumentId,
    /// The lineage of the text that they have open.
    pub lineage: u64,
    /// Who wrote it.
    pub by: SignedIn,
    /// The change.
    pub change: Vec<u8>,
}

/// Why something that was written live is not kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LiveRefused {
    /// Whoever wrote it is not signed in any more, or may not write.
    SignedOut,
    /// The project has no knowledge base any more.
    Off,
    /// The project takes no changes any more.
    ProjectClosed,
    /// The document is removed.
    Removed,
    /// The joint text was begun anew since they opened it.
    BegunAnew,
}

/// Keeps what people write into the documents that they have open.
pub struct WriteLive {
    desk: Desk,
}

impl WriteLive {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        let desk = Desk::new(deps);
        Self { desk }
    }

    /// The document, ready to be written into.
    ///
    /// # Errors
    /// [`AppError::NotFound`] for one that does not exist; [`AppError::Document`] for a file and for a removed
    /// one; [`AppError::Store`] when the store fails.
    pub async fn open(
        &self,
        project: ProjectId,
        document: DocumentId,
    ) -> Result<LiveDocument, AppError> {
        self.desk.catch_up(project, document).await
    }

    /// Opens the document for a program that has it from before, and says how that goes on.
    ///
    /// # Errors
    /// As [`Self::open`].
    pub async fn join(
        &self,
        project: ProjectId,
        document: DocumentId,
        held: Held,
    ) -> Result<(LiveDocument, Joined), AppError> {
        let live = self.open(project, document).await?;
        let joined = self.desk.joined(project, &live, held).await?;
        Ok((live, joined))
    }

    /// Keeps these, each or not by itself, and answers that in their order.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails: nothing is kept then.
    pub async fn execute(
        &self,
        project: ProjectId,
        written: Vec<LiveWriting>,
    ) -> Result<Vec<Result<(), LiveRefused>>, AppError> {
        let mut work = match self.desk.begin_unattended(project).await {
            Ok(work) => work,
            Err(error) => {
                let refused = refused_all(error)?;
                return Ok(vec![Err(refused); written.len()]);
            }
        };
        let now = self.desk.now();
        let mut judged = Judged::default();
        let mut answers = Vec::with_capacity(written.len());
        for writing in written {
            answers.push(judged.keep(&mut work, writing, now).await?);
        }
        if answers.iter().any(Result::is_ok) {
            work.commit_quietly().await?;
        }
        Ok(answers)
    }
}

/// Why nothing can be kept in a project.
fn refused_all(error: AppError) -> Result<LiveRefused, AppError> {
    if let AppError::Document(refused) = &error
        && **refused == DocumentRefused::Off
    {
        return Ok(LiveRefused::Off);
    }
    if matches!(
        error,
        AppError::ProjectMoved { .. } | AppError::ProjectEnds { .. }
    ) {
        return Ok(LiveRefused::ProjectClosed);
    }
    Err(error)
}

/// What was found of the writers and the documents of one portion.
#[derive(Default)]
struct Judged {
    writers: Vec<(SignedIn, bool)>,
    /// The lineage of each document and the number of its next edit, or why nothing can be written into it.
    documents: BTreeMap<DocumentId, Result<(u64, u64), LiveRefused>>,
}

impl Judged {
    async fn keep(
        &mut self,
        work: &mut Work,
        writing: LiveWriting,
        now: OffsetDateTime,
    ) -> Result<Result<(), LiveRefused>, AppError> {
        if !self.may_write(work, &writing.by, now).await? {
            return Ok(Err(LiveRefused::SignedOut));
        }
        let project = work.project_id();
        let id = writing.document;
        if let Entry::Vacant(place) = self.documents.entry(id) {
            place.insert(next_edit(work, id).await?);
        }
        let next = match self.documents.get_mut(&id) {
            Some(Ok((lineage, next))) if *lineage == writing.lineage => next,
            Some(Ok(_)) | None => return Ok(Err(LiveRefused::BegunAnew)),
            Some(Err(refused)) => return Ok(Err(*refused)),
        };
        let edit = LiveEdit {
            number: *next,
            by: writing.by.actor.member,
            at: now,
            change: writing.change,
        };
        work.insert_live_edit(project, id, edit).await?;
        *next += 1;
        Ok(Ok(()))
    }

    async fn may_write(
        &mut self,
        work: &mut Work,
        by: &SignedIn,
        now: OffsetDateTime,
    ) -> Result<bool, AppError> {
        if let Some((_, may)) = self.writers.iter().find(|(one, _)| one == by) {
            return Ok(*may);
        }
        let may = by.is_still(work, now).await?;
        self.writers.push((by.clone(), may));
        Ok(may)
    }
}

/// The lineage of the joint text and the number of the next edit of it.
async fn next_edit(
    work: &mut Work,
    id: DocumentId,
) -> Result<Result<(u64, u64), LiveRefused>, AppError> {
    let project = work.project_id();
    let document = work.document(project, id).await?;
    if document.is_none_or(|document| document.removed_at.is_some()) {
        return Ok(Err(LiveRefused::Removed));
    }
    let Some(mark) = work.live_mark(project, id).await? else {
        return Ok(Err(LiveRefused::BegunAnew));
    };
    let last = work.last_live_edit(project, id).await?;
    let next = last.unwrap_or(mark.gathered).saturating_add(1);
    Ok(Ok((mark.lineage, next)))
}

/// Makes versions of what was written live, in every project, once that has waited long enough. The service runs
/// it.
pub struct GatherLiveDocuments {
    desk: Desk,
}

impl GatherLiveDocuments {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        let desk = Desk::new(deps);
        Self { desk }
    }

    /// Goes through them once. A document in which that fails holds up no other; the next time it is tried
    /// again.
    ///
    /// # Errors
    /// [`AppError::Store`] when they cannot be listed.
    pub async fn execute(&self) -> Result<(), AppError> {
        let now = self.desk.now();
        let due = LiveDue {
            quiet_since: now - QUIET,
            begun_by: now - LONGEST,
            more_than: MOST_EDITS,
            longer_than: MOST_BYTES,
        };
        for (project, document) in self.desk.live_documents_due(due).await? {
            let gathered = match self.desk.gather(project, document).await {
                Ok(()) => self.desk.renew(project, document, |_| LONGEST_STATE).await,
                Err(error) => Err(error),
            };
            match gathered {
                Ok(()) => {}
                Err(error) if refused_or_busy(&error) => {
                    tracing::debug!(%project, %document, code = error.code(), "what was written live waits on");
                }
                Err(error) => {
                    tracing::error!(%project, %document, code = error.code(), error = ?error, "what was written live could not be made a version");
                }
            }
        }
        Ok(())
    }
}

/// Whether nothing is wrong: the document cannot be changed now, or others are at it.
fn refused_or_busy(error: &AppError) -> bool {
    matches!(
        error,
        AppError::Document(_)
            | AppError::ProjectMoved { .. }
            | AppError::ProjectEnds { .. }
            | AppError::Store(StoreError::Busy)
    )
}

/// A joint text that nobody wrote into yet and that says what the version `through` does.
fn begun(text: &str, through: VersionId, joint: &dyn JointTexts) -> StoreResult<LiveState> {
    let writer = joint.number();
    Ok(LiveState {
        mark: LiveMark {
            lineage: joint.number(),
            through,
            gathered: 0,
            writer,
        },
        state: joint.begin(text, writer)?,
    })
}

/// What is kept of a document, beside its latest version.
struct Behind {
    document: Document,
    state: LiveState,
    /// The text of the latest version, when the state does not have it yet.
    ahead: Option<String>,
}

impl Behind {
    /// Reads it; `None` for a document that nobody has had open.
    async fn read(work: &mut Work, document: Document) -> Result<Option<Self>, AppError> {
        let project = work.project_id();
        let Some(state) = work.live_state(project, document.id).await? else {
            return Ok(None);
        };
        let ahead = if state.mark.through == document.head {
            None
        } else {
            Some(latest_text(work, &document).await?)
        };
        Ok(Some(Self {
            document,
            state,
            ahead,
        }))
    }

    /// The state with the text of the latest version.
    fn caught_up(&self, joint: &dyn JointTexts) -> StoreResult<LiveState> {
        let Some(text) = &self.ahead else {
            return Ok(self.state.clone());
        };
        let number = joint.number();
        let (state, writer) = match joint.turn_into(&self.state.state, text, number)? {
            Some(state) => (state, number),
            None => (self.state.state.clone(), self.state.mark.writer),
        };
        Ok(LiveState {
            mark: LiveMark {
                through: self.document.head,
                writer,
                ..self.state.mark
            },
            state,
        })
    }

    /// Whether the document and its state are still what was read.
    async fn is_still(&self, work: &mut Work) -> StoreResult<bool> {
        let project = work.project_id();
        let id = self.document.id;
        Ok(work.live_mark(project, id).await? == Some(self.state.mark)
            && work.document(project, id).await?.as_ref() == Some(&self.document))
    }
}

/// What was written live, in a state of its own and as a version is to hold it.
struct Gathered {
    behind: Behind,
    state: LiveState,
    /// What the document is to hold; `None` when it holds that.
    content: Option<Content>,
    authors: Vec<DocumentAuthor>,
}

impl Gathered {
    fn of(
        behind: Behind,
        edits: &[LiveEdit],
        held: &ContentDigest,
        joint: &dyn JointTexts,
    ) -> StoreResult<Self> {
        let caught_up = behind.caught_up(joint)?;
        let changes: Vec<&[u8]> = edits.iter().map(|edit| edit.change.as_slice()).collect();
        let gathered = joint.gather(&caught_up.state, &changes)?;
        let content = Content::gathered(gathered.text);
        let last = edits.last().map(|edit| edit.number);
        let mut authors = Vec::new();
        for edit in edits {
            let author = DocumentAuthor::Member(edit.by);
            if !authors.contains(&author) {
                authors.push(author);
            }
        }
        Ok(Self {
            state: LiveState {
                mark: LiveMark {
                    gathered: last.unwrap_or(caught_up.mark.gathered),
                    ..caught_up.mark
                },
                state: gathered.state,
            },
            content: (content.digest != *held).then_some(content),
            authors,
            behind,
        })
    }
}

impl Desk {
    /// Makes a version of what was written live into the document, if there is any.
    ///
    /// # Errors
    /// [`DocumentRefused::Busy`] when others change the document all the time; as [`Desk::look_unattended`].
    pub(super) async fn gather(&self, project: ProjectId, id: DocumentId) -> Result<(), AppError> {
        for _ in 0..MOST_TRIES {
            let mut work = self.look_unattended(project).await?;
            let edits = work.live_edits(project, id).await?;
            if edits.is_empty() {
                return Ok(());
            }
            let document = work.document(project, id).await?;
            let document = document.ok_or_else(|| lacks("the document", id))?;
            let (_, held) = latest(&mut work, &document).await?;
            let behind = Behind::read(&mut work, document).await?;
            let behind = behind.ok_or_else(|| lacks("the live state of the document", id))?;
            drop(work);
            let joint = Arc::clone(&self.joint_texts);
            let gathered = self.aside(move || Gathered::of(behind, &edits, &held, &*joint));
            if self.keep_gathered(project, gathered.await??).await? {
                return Ok(());
            }
        }
        Err(DocumentRefused::Busy.into())
    }

    /// Stores it; `false` when the document or its state is not any more what it was made of.
    async fn keep_gathered(
        &self,
        project: ProjectId,
        gathered: Gathered,
    ) -> Result<bool, AppError> {
        let Gathered {
            behind,
            mut state,
            content,
            authors,
        } = gathered;
        let mut work = self.begin_unattended(project).await?;
        if !behind.is_still(&mut work).await? {
            return Ok(false);
        }
        let now = self.now();
        let mut document = behind.document;
        let is_written = content.is_some();
        if let Some(content) = content {
            let version = NewVersion {
                path: document.path.clone(),
                authors: authors.clone(),
                run: None,
                cause: VersionCause::Live,
                content,
            };
            self.follow(&mut work, &mut document, version, now).await?;
            let told = Told {
                was: None,
                cause: Some(VersionCause::Live),
                authors,
                run: None,
                opened: Vec::new(),
                settled: Vec::new(),
            };
            self.tell(&mut work, &document, told, now).await?;
            state.mark.through = document.head;
        }
        work.put_live_state(project, document.id, &state).await?;
        work.delete_live_edits(project, document.id, state.mark.gathered)
            .await?;
        self.finish(work, &document, is_written).await?;
        Ok(true)
    }

    /// Makes a version of what was written live into the document that a request names.
    ///
    /// # Errors
    /// As [`Desk::look`] and [`Self::gather`]. That there is no such document is none of it.
    pub(super) async fn gather_at(&self, hand: Hand<'_>, at: &DocumentAt) -> Result<(), AppError> {
        let mut work = self.look(hand).await?;
        let project = work.project_id();
        let document = match ever_found(&mut work, at).await {
            Ok(document) => document,
            Err(AppError::NotFound(Missing::Document(_))) => return Ok(()),
            Err(error) => return Err(error),
        };
        drop(work);
        self.gather(project, document.id).await
    }

    /// Makes a version of what was written live into the document of this version.
    ///
    /// # Errors
    /// As [`Self::gather_at`].
    pub(super) async fn gather_since(
        &self,
        hand: Hand<'_>,
        version: VersionId,
    ) -> Result<(), AppError> {
        let mut work = self.look(hand).await?;
        let project = work.project_id();
        let Some(version) = work.version(project, version).await? else {
            return Ok(());
        };
        drop(work);
        self.gather(project, version.document).await
    }

    /// Makes versions of everything that was written live in the project, when a document is to get a name that
    /// belonged to another one: a link that means that one can be in it, and links are looked for in versions.
    ///
    /// # Errors
    /// As [`Self::gather_at`].
    pub(super) async fn gather_before_naming(
        &self,
        hand: Hand<'_>,
        path: &DocumentPath,
    ) -> Result<(), AppError> {
        let mut work = self.look(hand).await?;
        if named(&mut work, path).await?.former.is_empty() {
            return Ok(());
        }
        let project = work.project_id();
        let written = work.documents_written_live(project).await?;
        drop(work);
        for document in written {
            match self.gather(project, document).await {
                // Nobody can read a damaged one, so no link in it leads anywhere.
                Err(AppError::Store(StoreError::Corrupt { what })) => {
                    tracing::error!(%project, %document, what, "what was written live could not be made a version");
                }
                gathered => gathered?,
            }
        }
        Ok(())
    }

    /// The document with a state that has the text of its latest version. One that nobody has had open gets its
    /// first state.
    ///
    /// # Errors
    /// [`AppError::NotFound`] for a document that does not exist; [`DocumentRefused::Removed`],
    /// [`DocumentRefused::NotANote`]; [`DocumentRefused::Busy`] when others change it all the time.
    async fn catch_up(&self, project: ProjectId, id: DocumentId) -> Result<LiveDocument, AppError> {
        for _ in 0..MOST_TRIES {
            let mut work = self.look_unattended(project).await?;
            let document = present(ever_found(&mut work, &DocumentAt::Id(id)).await?)?;
            match document.path.kind() {
                DocumentKind::Note => {}
                DocumentKind::File => {
                    let path = document.path;
                    return Err(DocumentRefused::NotANote { path }.into());
                }
            }
            let joint = Arc::clone(&self.joint_texts);
            let Some(behind) = Behind::read(&mut work, document.clone()).await? else {
                let text = latest_text(&mut work, &document).await?;
                drop(work);
                let through = document.head;
                let begun = self.aside(move || begun(&text, through, &*joint));
                let begun = begun.await??;
                self.put_first(project, &document, &begun).await?;
                continue;
            };
            if behind.ahead.is_none() {
                return Ok(LiveDocument {
                    edits: work.live_edits(project, id).await?,
                    document,
                    state: behind.state,
                });
            }
            drop(work);
            let caught_up =
                self.aside(move || Ok::<_, StoreError>((behind.caught_up(&*joint)?, behind)));
            let (state, behind) = caught_up.await??;
            let mut work = self.begin_unattended(project).await?;
            if behind.is_still(&mut work).await? {
                work.put_live_state(project, id, &state).await?;
                work.commit_quietly().await?;
            }
        }
        Err(DocumentRefused::Busy.into())
    }

    /// Stores the first state of a document, unless it has one by now or was changed meanwhile.
    async fn put_first(
        &self,
        project: ProjectId,
        document: &Document,
        begun: &LiveState,
    ) -> Result<(), AppError> {
        let mut work = self.begin_unattended(project).await?;
        let is_first = work.live_mark(project, document.id).await?.is_none();
        if is_first && work.document(project, document.id).await?.as_ref() == Some(document) {
            work.put_live_state(project, document.id, begun).await?;
            work.commit_quietly().await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
