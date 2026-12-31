//! Writing a project to a file for another server to import, and freezing it here.

use std::path::Path;
use std::sync::Arc;

use thiserror::Error;
use time::{Duration, OffsetDateTime};

use yw_domain::ids::ProjectId;
use yw_domain::project::ProjectSlug;
use yw_domain::tracker::{ActionState, TrackerPass};

use crate::ports::{
    ArchiveError, Clock, DepartingProject, ProjectArchives, Store, StoreError, StoreResult, Tx,
};
use crate::public_url::PublicUrl;
use crate::records::Moved;
use crate::utc_text::utc_time;

/// A project exported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exported {
    /// The mark this export left on it here: when it was exported, and where it moved to when that
    /// is known.
    pub moved: Moved,
    /// The size of its file in bytes.
    pub bytes: u64,
}

/// Why a project was not exported. Each message is the reason, for the operator; the server's own
/// commands that help are named by the command line that asked.
#[derive(Debug, Error)]
pub enum ExportError {
    /// No project has the slug.
    #[error("there is no project '{0}'")]
    NoProject(ProjectSlug),
    /// The project is to be deleted. Its file would say so nowhere, and the project imported from it
    /// would go on.
    #[error("the project '{0}' is to be deleted; take that back first, then export it")]
    Ends(ProjectSlug),
    /// The erasing of the project began, so it is not whole any more.
    #[error("the project '{0}' is being erased, so it cannot be exported any more")]
    BeingErased(ProjectSlug),
    /// Writes to the outside tracker are not finished.
    #[error("{}", unsent_sentence(counts))]
    Unsent {
        /// How many are in each unfinished state, a state none is in left out.
        counts: Vec<(ActionState, u64)>,
    },
    /// A pass over the tracker holds the project.
    #[error(
        "yw is reading or writing this project's tracker just now; export again in a minute (a pass that was cut off lets go at {} at the latest)",
        utc_time(*until)
    )]
    PassRunning {
        /// When the last of the holds ends by itself.
        until: OffsetDateTime,
    },
    /// The project was reopened, or exported again, while its file was written.
    #[error(
        "the project was reopened or exported again by another command while it was exported, so this one wrote no file; export it again if no other file of it was written"
    )]
    Overtaken,
    /// The file could not be written.
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    /// The store failed.
    #[error("the server's database failed, so the project was not exported; try again")]
    Store(#[from] StoreError),
    /// The export failed, and so did serving the project here again.
    #[error("{failed}; the project is still marked as moved and can only be read here")]
    StillMoved {
        /// The project.
        slug: ProjectSlug,
        /// Why it was not exported.
        failed: Box<ExportError>,
        /// Why the mark could not be taken back.
        #[source]
        kept: StoreError,
    },
    /// The export failed, and the project had moved before it: it can only be read here, as before.
    #[error(
        "{failed}; the project was marked as moved before this export and still is, so it can only be read here"
    )]
    MovedBefore {
        /// The project.
        slug: ProjectSlug,
        /// Why it was not exported.
        #[source]
        failed: Box<ExportError>,
    },
}

/// The sentence of an export refused for these unfinished writes: how many are in each state, and
/// what ends the waiting of each.
fn unsent_sentence(counts: &[(ActionState, u64)]) -> String {
    let total: u64 = counts.iter().map(|(_, count)| count).sum();
    let what = if total == 1 {
        "1 write to GitHub that was".to_owned()
    } else {
        format!("{total} writes to GitHub that were")
    };
    let by_state: Vec<String> = counts
        .iter()
        .map(|(state, count)| format!("{count} {}", in_words(*state)))
        .collect();
    let waits = |state: &ActionState| *state == ActionState::WaitingForToken;
    let mut parts = vec![format!(
        "the project has {what} not sent ({})",
        by_state.join(", ")
    )];
    if counts.iter().any(|(state, _)| !waits(state)) {
        parts.push(
            "let the running server finish sending (yw tracker status counts what is left)"
                .to_owned(),
        );
    }
    if counts.iter().any(|(state, _)| waits(state)) {
        parts.push(
            "a write waiting for a token is made once its member stores one with yw tracker token set (yw tracker token status --all shows an admin whose is missing)"
                .to_owned(),
        );
    }
    parts.push("then export again".to_owned());
    parts.join("; ")
}

/// A state as the sentence names it.
const fn in_words(state: ActionState) -> &'static str {
    match state {
        ActionState::WaitingForToken => "waiting for a token",
        other @ (ActionState::Queued
        | ActionState::Held
        | ActionState::Running
        | ActionState::Done
        | ActionState::Failed
        | ActionState::Blocked
        | ActionState::Cancelled
        | ActionState::Unknown) => other.key(),
    }
}

/// The mark an export stored, and the one it took the place of.
struct Marked {
    project: ProjectId,
    before: Option<Moved>,
    now: Moved,
}

/// Writes a project to a file another server imports it from, and marks it as moved here: from then
/// on its members can only read it on this server.
///
/// The file is started first, so a target that cannot be used refuses before the project is
/// frozen; the project is marked before it is written, so nothing changes in it that the file
/// lacks; and the file gets its name only while the mark of this very export stands, so none is
/// left beside a project that can be changed here, even when two exports of it overlap.
pub struct ExportProject {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    archives: Arc<dyn ProjectArchives>,
}

impl ExportProject {
    /// Builds the use case.
    pub fn new(
        store: Arc<dyn Store>,
        clock: Arc<dyn Clock>,
        archives: Arc<dyn ProjectArchives>,
    ) -> Self {
        Self {
            store,
            clock,
            archives,
        }
    }

    /// Exports the project of this slug to `to`, saying that it moved to `address` when one is
    /// given. A project exported before can be exported again: it is marked with a later time, and
    /// keeps its address unless another is given. An export whose mark another one replaced before
    /// its file had a name writes none.
    ///
    /// # Errors
    /// [`ExportError`] saying why the project was not exported. No file was written then. The
    /// project takes changes or not as it did before, except after [`ExportError::StillMoved`],
    /// and when another command reopened it or exported it again meanwhile, which leaves it as
    /// that command did.
    pub async fn execute(
        &self,
        slug: &ProjectSlug,
        to: &Path,
        address: Option<PublicUrl>,
    ) -> Result<Exported, ExportError> {
        let file = self.archives.create(to).await?;
        let marked = self.mark(slug, address).await?;
        match self.write(file, &marked).await {
            Ok(exported) => Ok(exported),
            Err(ExportError::Overtaken) => Err(ExportError::Overtaken),
            Err(failed) => Err(self.put_back(slug, marked, failed).await),
        }
    }

    /// Marks the project as moved, unless it is to be deleted, a write to the tracker is unfinished or
    /// a pass holds it. All of it is one writing transaction, so no write is filed and no pass takes
    /// its hold between the look at them and the mark.
    async fn mark(
        &self,
        slug: &ProjectSlug,
        address: Option<PublicUrl>,
    ) -> Result<Marked, ExportError> {
        let now = self.clock.now();
        let mut tx = self.store.begin().await?;
        let project = tx
            .project_by_slug(slug)
            .await?
            .ok_or_else(|| ExportError::NoProject(slug.clone()))?;
        if let Some(ends) = project.ends {
            return Err(if ends.may_be_taken_back() {
                ExportError::Ends(project.slug)
            } else {
                ExportError::BeingErased(project.slug)
            });
        }
        refuse_unsent(&mut *tx, project.id).await?;
        refuse_running_pass(&mut *tx, project.id, now).await?;
        let before = project.moved;
        let moved = Moved {
            at: later_than(before.as_ref(), now),
            to: address.or_else(|| before.as_ref().and_then(|last| last.to.clone())),
        };
        tx.set_project_moved(project.id, Some(&moved)).await?;
        tx.commit().await?;
        Ok(Marked {
            project: project.id,
            before,
            now: moved,
        })
    }

    /// Writes the marked project and gives its file the name asked for. The writing transaction
    /// the mark is read in stays open until the file has its name, so the project is not reopened
    /// in between. A mark of another time is another export's: the project may have been reopened
    /// and changed since it was written here, and the file to keep is that export's.
    async fn write(
        &self,
        mut file: Box<dyn DepartingProject>,
        marked: &Marked,
    ) -> Result<Exported, ExportError> {
        file.write(marked.project).await?;
        let mut tx = self.store.begin().await?;
        let moved = tx
            .project(marked.project)
            .await?
            .and_then(|project| project.moved)
            .filter(|moved| moved.at == marked.now.at)
            .ok_or(ExportError::Overtaken)?;
        let written = file.finish().await?;
        drop(tx);
        Ok(Exported {
            moved,
            bytes: written.bytes,
        })
    }

    /// Answers `failed` once the project is marked as it was before this run. Two cases say with it
    /// that the project can only be read here: one that this run froze, when its mark could not be
    /// taken back, and one that had moved before, which stays moved unless another command reopened
    /// it meanwhile. They are told apart, since another server may serve the second. A mark that an
    /// overlapping export left is not mentioned: that export tells of it.
    async fn put_back(
        &self,
        slug: &ProjectSlug,
        marked: Marked,
        failed: ExportError,
    ) -> ExportError {
        let moved = match self.restore(&marked).await {
            Ok(moved) => moved,
            Err(kept) if marked.before.is_none() => {
                return ExportError::StillMoved {
                    slug: slug.clone(),
                    failed: Box::new(failed),
                    kept,
                };
            }
            Err(kept) => {
                tracing::warn!(
                    error = ?kept,
                    project = %slug,
                    "the address a project moved to could not be put back after a failed export"
                );
                true
            }
        };
        if moved && marked.before.is_some() {
            ExportError::MovedBefore {
                slug: slug.clone(),
                failed: Box::new(failed),
            }
        } else {
            failed
        }
    }

    /// Puts the mark from before this run back, while the mark is still the one this run stored:
    /// another one is somebody else's, who reopened the project or exported it again. Answers
    /// whether the project is marked as moved afterwards.
    async fn restore(&self, marked: &Marked) -> StoreResult<bool> {
        let mut tx = self.store.begin().await?;
        let stored = tx
            .project(marked.project)
            .await?
            .and_then(|project| project.moved);
        if stored.as_ref() != Some(&marked.now) {
            return Ok(stored.is_some());
        }
        tx.set_project_moved(marked.project, marked.before.as_ref())
            .await?;
        tx.commit().await?;
        Ok(marked.before.is_some())
    }
}

/// The time an export started at `now` is marked with: `now`, or the next instant after the mark
/// it takes the place of when the clock shows no later time, so that no two marks are equal.
fn later_than(before: Option<&Moved>, now: OffsetDateTime) -> OffsetDateTime {
    before.map_or(now, |last| {
        now.max(last.at.saturating_add(Duration::NANOSECOND))
    })
}

/// Refuses a project with a write to the tracker that is not finished.
async fn refuse_unsent(tx: &mut dyn Tx, project: ProjectId) -> Result<(), ExportError> {
    let mut counts = tx.tracker_action_counts(project).await?;
    counts.retain(|(state, _)| !state.is_finished());
    if counts.is_empty() {
        return Ok(());
    }
    counts.sort_by_key(|(state, _)| *state);
    Err(ExportError::Unsent { counts })
}

/// Refuses a project a pass holds at `now`. A pass may write to the tracker before it stores
/// anything, so its hold is the only sign of such a write.
async fn refuse_running_pass(
    tx: &mut dyn Tx,
    project: ProjectId,
    now: OffsetDateTime,
) -> Result<(), ExportError> {
    let mut last = None;
    for pass in TrackerPass::ALL {
        let held = tx
            .tracker_pass(project, pass)
            .await?
            .and_then(|record| record.leased_until)
            .filter(|until| *until > now);
        last = last.max(held);
    }
    last.map_or(Ok(()), |until| Err(ExportError::PassRunning { until }))
}

#[cfg(test)]
mod tests;
