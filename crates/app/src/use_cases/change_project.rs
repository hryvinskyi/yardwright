//! Changing how a project looks to a reader.

use std::sync::Arc;

use yw_domain::event::{EventKind, ProjectChanged};
use yw_domain::project::{ProjectLook, decide_look};

use crate::authority::AdminAuthority;
use crate::dependencies::Dependencies;
use crate::error::{AppError, ProjectRefused};
use crate::ports::{Clock, EventNotifier, Store};
use crate::work::Work;

/// The look a project is to have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeProjectInput {
    /// The look whoever asks saw it have.
    pub was: ProjectLook,
    /// The look it is to have.
    pub to: ProjectLook,
}

/// Gives a project another name or another colour, for an admin of it or the operator of the service
/// (`project_changed`).
pub struct ChangeProject {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl ChangeProject {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// How the project looks now.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless `by` may administer the project; [`AppError::Store`] when the
    /// store fails.
    pub async fn look(&self, by: &impl AdminAuthority) -> Result<ProjectLook, AppError> {
        let mut work = Work::begin_reading_administered(&*self.store, by).await?;
        Ok(work.its_project().await?.look)
    }

    /// Changes the look; the one it has already changes nothing.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless `by` may administer the project; [`AppError::Project`] when
    /// it looks otherwise than it was seen; [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`]
    /// when it takes no changes; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        by: &impl AdminAuthority,
        input: ChangeProjectInput,
    ) -> Result<ProjectLook, AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_administering(&*self.store, by).await?;
        work.require_here().await?;
        let project = work.its_project().await?;
        let look = input.to.clone();
        let changed = decide_look(project.look, &input.was, input.to);
        let Some(to) = changed.map_err(ProjectRefused::from)? else {
            return Ok(look);
        };
        work.set_project_look(project.id, &to).await?;
        let event = ProjectChanged {
            name: to.name.clone(),
            colour: to.colour,
            by: by.acting_member(),
        };
        work.record(now, EventKind::ProjectChanged(event)).await?;
        work.commit(&*self.notifier).await?;
        Ok(to)
    }
}

#[cfg(test)]
#[path = "change_project_tests.rs"]
mod tests;
