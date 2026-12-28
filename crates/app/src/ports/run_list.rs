//! The managed runs as the list of them needs them: little of each, since a project keeps them all.

use std::collections::{BTreeMap, BTreeSet};

use async_trait::async_trait;

use yw_domain::ids::{MemberId, ProjectId};
use yw_domain::run::RunKey;
use yw_domain::run::listing::{NamedItem, RunBrief, RunLine};

use super::store::StoreResult;

/// The runs of the project's members, read to be listed.
#[async_trait]
pub trait RunListRows: Send {
    /// Every run of `member`, or of everybody when there is none, in no order. The items they work on
    /// are not read, and neither are the notes about them.
    async fn run_lines(
        &mut self,
        project: ProjectId,
        member: Option<MemberId>,
    ) -> StoreResult<Vec<RunLine>>;
    /// What each run of `member`, or of everybody when there is none, works on, the item it was started
    /// for first.
    async fn items_of_run_lines(
        &mut self,
        project: ProjectId,
        member: Option<MemberId>,
    ) -> StoreResult<BTreeMap<RunKey, Vec<NamedItem>>>;
    /// What each of `runs` tells of itself in the list; one the project does not have is left out.
    async fn run_briefs(
        &mut self,
        project: ProjectId,
        runs: &BTreeSet<RunKey>,
    ) -> StoreResult<BTreeMap<RunKey, RunBrief>>;
}
