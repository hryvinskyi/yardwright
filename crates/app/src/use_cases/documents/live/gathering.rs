//! Making versions of what was written live.

use std::sync::Arc;

use time::Duration;

use yw_domain::document::{ContentDigest, DocumentAuthor, DocumentPath, VersionCause};
use yw_domain::ids::{DocumentId, ProjectId, VersionId};

use super::catching_up::Behind;
use super::renewing::LONGEST_STATE;
use crate::dependencies::Dependencies;
use crate::error::{AppError, DocumentRefused, Missing};
use crate::ports::{JointTexts, StoreError, StoreResult};
use crate::records::{DocumentAt, LiveDue, LiveEdit, LiveMark, LiveState};
use crate::use_cases::documents::content::Content;
use crate::use_cases::documents::desk::{Desk, Hand, MOST_TRIES, NewVersion, Told};
use crate::use_cases::documents::finding::{ever_found, lacks, latest, named};

/// How long nothing is written before what was written becomes a version.
pub(super) const QUIET: Duration = Duration::seconds(30);

/// How long it waits at most while somebody goes on writing.
pub(super) const LONGEST: Duration = Duration::minutes(10);

/// How many edits may wait, and how many bytes of them.
const MOST_EDITS: u64 = 600;
const MOST_BYTES: u64 = 1024 * 1024;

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
    pub(in crate::use_cases::documents) async fn gather(
        &self,
        project: ProjectId,
        id: DocumentId,
    ) -> Result<(), AppError> {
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
    pub(in crate::use_cases::documents) async fn gather_at(
        &self,
        hand: Hand<'_>,
        at: &DocumentAt,
    ) -> Result<(), AppError> {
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
    pub(in crate::use_cases::documents) async fn gather_since(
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
    pub(in crate::use_cases::documents) async fn gather_before_naming(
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
}
