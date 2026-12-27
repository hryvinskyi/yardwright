//! The rows the store keeps of the managed runs members' machines report.

use std::collections::BTreeSet;

use async_trait::async_trait;

use yw_domain::ids::{ItemId, MemberId, ProjectId};
use yw_domain::retention::StepsPast;
use yw_domain::run::changes::RunChanges;
use yw_domain::run::step::{RunStep, StepId};
use yw_domain::run::words::KeptWords;
use yw_domain::run::{HelperWord, KeptRun, RunKey};

use super::store::StoreResult;

/// Whose steps of a run are read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepsOf {
    /// The run's own agent's, and the run's own notes between them.
    Agent,
    /// Those of a helper, with the ones that say it was started and how it ended.
    Helper(StepId),
}

/// Which steps are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepPage {
    /// The latest ones.
    Last,
    /// The latest ones before this number.
    Before(u64),
    /// The first ones after this number.
    After(u64),
}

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
    /// Adds steps of a run that is kept, each once.
    async fn add_run_steps(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        steps: &[RunStep],
    ) -> StoreResult<()>;
    /// Up to `most` steps of a run, by their numbers.
    async fn run_steps(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        whose: &StepsOf,
        page: StepPage,
        most: u32,
    ) -> StoreResult<Vec<RunStep>>;
    /// What the steps of a run say of its helpers, in the order of the steps.
    async fn run_helper_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<Vec<HelperWord>>;
    /// What was said last to a run that is kept.
    async fn run_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<Option<KeptWords>>;
    /// Keeps what was said to a run that is kept, in place of what was said before.
    async fn save_run_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        words: &KeptWords,
    ) -> StoreResult<()>;
    /// Deletes what was said to a run, if anything was.
    async fn delete_run_words(&mut self, project: ProjectId, run: &RunKey) -> StoreResult<()>;
    /// What a run changed, as its machine last told it.
    async fn run_changes(
        &mut self,
        project: ProjectId,
        run: &RunKey,
    ) -> StoreResult<Option<RunChanges>>;
    /// Keeps what a run that is kept changed, in place of what was told before.
    async fn save_run_changes(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        changes: &RunChanges,
    ) -> StoreResult<()>;
    /// Deletes the steps of up to `most` runs past their date, with what they changed, what was said
    /// to them and what their pictures hold; how many runs lost anything. Of such a picture it stays
    /// known that it was kept. What was said to a run that never ended stays until it is as old as the
    /// silence `past` names.
    async fn delete_old_run_steps(
        &mut self,
        project: ProjectId,
        past: &StepsPast,
        most: u32,
    ) -> StoreResult<u64>;
    /// Deletes what `member` alone may read of their runs: the steps, what the runs changed, what was
    /// said to them, and each story that is not shared, with its pictures.
    async fn delete_run_steps_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()>;
}
