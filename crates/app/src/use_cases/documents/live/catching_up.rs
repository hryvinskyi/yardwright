//! The joint text of a document with what came into its latest version in another way.

use std::sync::Arc;

use yw_domain::document::{Document, DocumentKind};
use yw_domain::ids::{DocumentId, ProjectId, VersionId};

use super::LiveDocument;
use crate::error::{AppError, DocumentRefused};
use crate::ports::{JointTexts, JointTurn, StoreError, StoreResult};
use crate::records::{DocumentAt, LiveMark, LiveState};
use crate::use_cases::documents::desk::{Desk, MOST_TRIES};
use crate::use_cases::documents::finding::{ever_found, latest_text, present};
use crate::work::Work;

/// In place of the number that yw wrote under last, while it has written nothing into the text.
pub(super) const NOBODY: u64 = 0;

/// A joint text that nobody wrote into yet and that says what the version `through` does.
pub(super) fn begun(
    text: &str,
    through: VersionId,
    joint: &dyn JointTexts,
) -> StoreResult<LiveState> {
    let writer = joint.number();
    Ok(LiveState {
        mark: LiveMark {
            lineage: joint.number(),
            through,
            gathered: 0,
            writer: if text.is_empty() { NOBODY } else { writer },
        },
        state: joint.begin(text, writer)?,
    })
}

/// What is kept of a document, beside its latest version.
pub(super) struct Behind {
    pub(super) document: Document,
    pub(super) state: LiveState,
    /// The text of the latest version, when the state does not have it yet.
    pub(super) ahead: Option<String>,
}

impl Behind {
    /// Reads it; `None` for a document that nobody has had open.
    pub(super) async fn read(
        work: &mut Work,
        document: Document,
    ) -> Result<Option<Self>, AppError> {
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
    pub(super) fn caught_up(&self, joint: &dyn JointTexts) -> StoreResult<LiveState> {
        let Some(text) = &self.ahead else {
            return Ok(self.state.clone());
        };
        let number = joint.number();
        let (state, writer) = match joint.turn_into(&self.state.state, text, number)? {
            Some(JointTurn { state, has_written }) => {
                let writer = if has_written {
                    number
                } else {
                    self.state.mark.writer
                };
                (state, writer)
            }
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
    pub(super) async fn is_still(&self, work: &mut Work) -> StoreResult<bool> {
        let project = work.project_id();
        let id = self.document.id;
        Ok(work.live_mark(project, id).await? == Some(self.state.mark)
            && work.document(project, id).await?.as_ref() == Some(&self.document))
    }
}

impl Desk {
    /// The document with a state that has the text of its latest version. One that nobody has had open gets its
    /// first state.
    ///
    /// # Errors
    /// [`AppError::NotFound`] for a document that does not exist; [`DocumentRefused::Removed`],
    /// [`DocumentRefused::NotANote`]; [`DocumentRefused::Busy`] when others change it all the time.
    pub(super) async fn catch_up(
        &self,
        project: ProjectId,
        id: DocumentId,
    ) -> Result<LiveDocument, AppError> {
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
