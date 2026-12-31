//! The rows the store keeps of the managed runs members' machines report.

use std::collections::BTreeSet;

use async_trait::async_trait;

use yw_domain::ids::{ItemId, MemberId, ProjectId};
use yw_domain::retention::StepsPast;
use yw_domain::run::{KeptRun, RunKey};

use super::store::StoreResult;

/// The managed runs of the project's members, as their machines last reported them.
#[async_trait]
pub trait RunRows: Send {
    /// The run of that key, whoever runs it.
    async fn reported_run(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<Option<KeptRun>>;
    /// Stores the run whole, its items included, in place of what was kept under its key. A run
    /// that names a missing member or item fails the commit.
    async fn save_reported_run(&mut self, project: ProjectId, run: &KeptRun) -> StoreResult<()>;
    /// Every run that works or worked on one of `items`, the one started last first, each once.
    async fn runs_on_items(
        &mut self,
        project: ProjectId,
        items: &BTreeSet<ItemId>,
    ) -> StoreResult<Vec<KeptRun>>;
    /// Every run of `member` that is not over, the one started last first.
    async fn open_runs_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<Vec<KeptRun>>;
    /// Deletes the steps of up to `most` runs past their date, with what they changed, what was said
    /// to them and what their pictures hold; how many runs lost anything. Of such a picture it stays
    /// known that it was kept. What was said to a run that never ended stays until it is as old as the
    /// silence `past` names, with its pictures, and so does a picture that no words name yet. A run with
    /// nothing else left counts as one that lost nothing.
    async fn delete_old_run_steps(
        &mut self,
        project: ProjectId,
        past: &StepsPast,
        most: u32,
    ) -> StoreResult<u64>;
    /// Deletes what `member` alone may read of their runs: the steps, what the runs changed and took,
    /// their sessions, what they were started with, how their pull requests went apart from them, what was
    /// said to them with every picture added for that, and each story that is not shared, with its pictures.
    /// Why a run stopped stays with how it ended.
    async fn delete_run_steps_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()>;
}
