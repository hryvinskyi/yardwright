//! The rows the store keeps of the steps managed runs did.

use async_trait::async_trait;

use yw_domain::ids::ProjectId;
use yw_domain::run::sessions::SessionNumber;
use yw_domain::run::step::{RunStep, StepId};
use yw_domain::run::{HelperWord, RunKey};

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

/// The steps of the managed runs of the project's members.
#[async_trait]
pub trait RunStepRows: Send {
    /// Adds steps of a run that is kept, each once.
    async fn add_run_steps(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        steps: &[RunStep],
    ) -> StoreResult<()>;
    /// Up to `most` steps of a run, by their numbers: those of the session `session`, or of every one. A
    /// step that names no session is of the first.
    async fn run_steps(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        whose: &StepsOf,
        session: Option<SessionNumber>,
        page: StepPage,
        most: u32,
    ) -> StoreResult<Vec<RunStep>>;
    /// What the steps of a run say of its helpers, in the order of the steps: those that
    /// [`Self::run_steps`] reads of `session`.
    async fn run_helper_words(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        session: Option<SessionNumber>,
    ) -> StoreResult<Vec<HelperWord>>;
}
