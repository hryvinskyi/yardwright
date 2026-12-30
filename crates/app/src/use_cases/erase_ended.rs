//! Erasing the projects whose time ran out.

use std::sync::Arc;

use time::Duration;

use yw_domain::ids::ProjectId;

use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, Erased, Pacer, ProjectErasing, Store};

/// How long the erasing waits after each part, so that whoever else writes gets their turn.
const PAUSE: Duration = Duration::milliseconds(50);

/// Erases every project whose time ran out, one after another and each a part at a time. Between two
/// parts the pass can be cut off: another one goes on where it stopped. The service runs it; it acts for
/// nobody.
pub struct EraseEnded {
    store: Arc<dyn Store>,
    erasing: Arc<dyn ProjectErasing>,
    clock: Arc<dyn Clock>,
    pacer: Arc<dyn Pacer>,
}

impl EraseEnded {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            erasing: deps.erasing.clone(),
            clock: deps.clock.clone(),
            pacer: deps.pacer.clone(),
        }
    }

    /// Runs one pass, and logs what became of each project as soon as it is known. One that cannot be
    /// erased holds up no other; the next pass goes on with it.
    ///
    /// # Errors
    /// [`AppError::Store`] when the projects cannot be listed.
    pub async fn execute(&self) -> Result<(), AppError> {
        let now = self.clock.now();
        let ended = self.store.read().await?.ended_project_ids(now).await?;
        for project in ended {
            match self.erase(project).await {
                Ok(true) => tracing::info!(%project, "a project whose time ran out was erased"),
                Ok(false) => {
                    tracing::debug!(%project, "the project is kept, so nothing of it goes");
                }
                Err(error) => {
                    tracing::error!(%project, code = error.code(), error = ?error, "a project whose time ran out could not be erased");
                }
            }
        }
        Ok(())
    }

    /// Erases this project when its time ran out; answers whether it is gone.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails. What went before that is gone.
    pub async fn erase(&self, project: ProjectId) -> Result<bool, AppError> {
        loop {
            match self.erasing.erase_some(project, self.clock.now()).await? {
                Erased::More => self.pacer.wait(PAUSE).await,
                Erased::Done => return Ok(true),
                Erased::Kept => return Ok(false),
            }
        }
    }
}

#[cfg(test)]
#[path = "erase_ended_tests.rs"]
mod tests;
