//! The rows the store keeps of what members keep of their managed runs.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;

use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::run::RunKey;
use yw_domain::run::marks::RunMarks;

use super::store::StoreResult;

/// What the members who run the project's runs keep of them.
#[async_trait]
pub trait RunMarkRows: Send {
    /// What is kept of each of `runs`; one nobody marked is left out.
    async fn run_marks(
        &mut self,
        project: ProjectId,
        runs: &BTreeSet<RunKey>,
    ) -> StoreResult<BTreeMap<RunKey, RunMarks>>;
    /// Keeps the marks of a run, in place of those before. For a run the project does not have it fails
    /// the commit.
    async fn save_run_marks(
        &mut self,
        project: ProjectId,
        run: &RunKey,
        marks: &RunMarks,
    ) -> StoreResult<()>;
    /// Deletes what only `member` read of what they keep of their runs: their notes, and the names they
    /// gave to sessions. The rest stays.
    async fn delete_run_notes_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()>;
}
