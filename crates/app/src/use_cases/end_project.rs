//! Asking for a project to be deleted, and keeping it after all.

use std::sync::Arc;

use yw_domain::event::{EventKind, ProjectEnding, ProjectKept};
use yw_domain::project::{Ends, ProjectSlug};

use crate::authority::{AdminAuthority, Operator};
use crate::dependencies::Dependencies;
use crate::error::{AppError, ProjectRefused};
use crate::ports::{Clock, EventNotifier, Store};
use crate::records::Closed;
use crate::work::Work;

/// Gives a project a time after which it is erased (`project_ending`), and takes that back
/// (`project_kept`), for an admin of it or the operator of the service. Until the time runs out its
/// members read it and change nothing. The time belongs to the project: it stands whatever becomes of
/// the admin who asked.
pub struct EndProject {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl EndProject {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Begins the time of the project whose `slug` whoever asks typed. One that has a time already keeps
    /// it.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless `by` may administer the project; [`AppError::Project`] when the slug
    /// is not its own; [`AppError::Store`] when the store fails.
    pub async fn begin(
        &self,
        by: &impl AdminAuthority,
        slug: &ProjectSlug,
    ) -> Result<Ends, AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_administering(&*self.store, by).await?;
        let project = work.its_project().await?;
        if project.slug != *slug {
            return Err(ProjectRefused::SlugDiffers { slug: project.slug }.into());
        }
        if let Some(ends) = project.ends {
            return Ok(ends);
        }
        let ends = Ends::begun(now, by.acting_member());
        work.set_project_ends(project.id, Some(&ends)).await?;
        let event = ProjectEnding {
            at: ends.at,
            by: ends.by,
        };
        work.record(now, EventKind::ProjectEnding(event)).await?;
        work.commit_ending(&*self.notifier).await?;
        Ok(ends)
    }

    /// Ends the time of a project that takes no changes, so that it is erased without waiting.
    ///
    /// # Errors
    /// [`AppError::Project`] when the project takes changes; [`AppError::Store`] when the store fails.
    pub async fn at_once(&self, operator: &Operator) -> Result<Ends, AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_administering(&*self.store, operator).await?;
        let project = work.its_project().await?;
        let ends = match project.closed() {
            Some(Closed::Ends(ends)) => ends.cut_short(now),
            Some(Closed::Moved(_)) => {
                let asked = project.ends.unwrap_or_else(|| Ends::begun(now, None));
                asked.cut_short(now)
            }
            None => return Err(ProjectRefused::InUse { slug: project.slug }.into()),
        };
        if project.ends != Some(ends) {
            work.set_project_ends(project.id, Some(&ends)).await?;
            work.commit_ending(&*self.notifier).await?;
        }
        Ok(ends)
    }

    /// Keeps the project. One that nobody asked to delete stays as it is.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless `by` may administer the project; [`AppError::Project`] when its
    /// erasing began; [`AppError::Store`] when the store fails.
    pub async fn keep(&self, by: &impl AdminAuthority) -> Result<(), AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_administering(&*self.store, by).await?;
        let project = work.its_project().await?;
        let Some(ends) = project.ends else {
            return Ok(());
        };
        if !ends.may_be_taken_back() {
            return Err(ProjectRefused::BeingErased { slug: project.slug }.into());
        }
        work.set_project_ends(project.id, None).await?;
        let event = ProjectKept {
            by: by.acting_member(),
        };
        work.record(now, EventKind::ProjectKept(event)).await?;
        work.commit_ending(&*self.notifier).await
    }
}

#[cfg(test)]
#[path = "end_project_tests.rs"]
mod tests;
