//! What the managed runs changed: their member's machine tells it after each commit, and that member
//! alone reads the lines. To everybody else, an admin included, they do not exist; how many files and
//! lines a run changed is on its item's card for all to see.

use std::sync::Arc;

use yw_domain::event::{EventKind, RunMoved};
use yw_domain::run::RunKey;
use yw_domain::run::changes::RunChanges;

use super::run_steps::own_run;
use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, Store};
use crate::work::Work;

/// Keeps the latest of what each run changed.
pub struct RunChangesKept {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl RunChangesKept {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Keeps what the caller's run changed, in place of what was told before. The project hears of
    /// it when the counts are others than before, as they are on the item's card.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for a run nobody reported
    /// and for another member's, in the same words; [`AppError::ProjectMoved`] or
    /// [`AppError::ProjectEnds`] when the project takes no changes; [`AppError::Store`] when the
    /// store fails.
    pub async fn tell(
        &self,
        actor: &Actor,
        run: RunKey,
        changes: &RunChanges,
    ) -> Result<(), AppError> {
        actor.require_person()?;
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let kept = own_run(&mut work, actor, run).await?;
        work.save_run_changes(actor.project, &kept.run, changes)
            .await?;
        if kept.changed.map(|before| before.tally) != Some(changes.tally()) {
            let moved = EventKind::RunMoved(RunMoved::of(&kept));
            work.record(self.clock.now(), moved).await?;
        }
        work.commit(&*self.notifier).await
    }

    /// What the caller's run changed; `None` when nothing is kept of it.
    ///
    /// # Errors
    /// [`AppError::NotFound`] for a run nobody reported and for another member's, in the same
    /// words; [`AppError::Store`] when the store fails.
    pub async fn read(&self, actor: &Actor, run: RunKey) -> Result<Option<RunChanges>, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let kept = own_run(&mut work, actor, run).await?;
        Ok(work.run_changes(actor.project, &kept.run).await?)
    }
}
