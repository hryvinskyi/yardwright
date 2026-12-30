//! Serving a project here again that was marked as moved to another server.

use std::sync::Arc;

use thiserror::Error;

use yw_domain::project::{Ends, ProjectSlug};

use crate::ports::{Store, StoreError};

/// Why a project was not reopened. Each message is a sentence for the operator.
#[derive(Debug, Error)]
pub enum ReopenError {
    /// No project has the slug.
    #[error("there is no project '{0}'")]
    NoProject(ProjectSlug),
    /// The project is served here.
    #[error("the project '{0}' did not move, so there is nothing to reopen")]
    NotMoved(ProjectSlug),
    /// Some of its records may be gone already.
    #[error("the project '{0}' is being erased, so it cannot be served here again")]
    BeingErased(ProjectSlug),
    /// The store failed.
    #[error("the server's database failed, so the project was not reopened; try again")]
    Store(#[from] StoreError),
}

/// Takes back the mark that a project moved, so its members write here again. A file it was
/// exported to must not be imported from then on: two servers would each change the same board.
pub struct ReopenProject {
    store: Arc<dyn Store>,
}

impl ReopenProject {
    /// Builds the use case.
    pub fn new(store: Arc<dyn Store>) -> Self {
        Self { store }
    }

    /// Reopens the project of this slug. Answers when it is to be deleted, if it is: moving away and
    /// coming back changes nothing about that.
    ///
    /// # Errors
    /// [`ReopenError::NoProject`] when no project has the slug; [`ReopenError::NotMoved`] when it
    /// is served here already; [`ReopenError::BeingErased`] once its erasing began;
    /// [`ReopenError::Store`] when the store fails.
    pub async fn execute(&self, slug: &ProjectSlug) -> Result<Option<Ends>, ReopenError> {
        let mut tx = self.store.begin().await?;
        let project = tx
            .project_by_slug(slug)
            .await?
            .ok_or_else(|| ReopenError::NoProject(slug.clone()))?;
        if project.moved.is_none() {
            return Err(ReopenError::NotMoved(slug.clone()));
        }
        if project.ends.is_some_and(|ends| !ends.may_be_taken_back()) {
            return Err(ReopenError::BeingErased(slug.clone()));
        }
        tx.set_project_moved(project.id, None).await?;
        tx.commit().await?;
        Ok(project.ends)
    }
}

#[cfg(test)]
mod tests;
