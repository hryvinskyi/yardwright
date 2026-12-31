//! The steps members took to their first run, of the in-memory store.

use std::collections::BTreeSet;

use async_trait::async_trait;

use yw_domain::first_steps::FirstStep;
use yw_domain::ids::{MemberId, ProjectId};

use super::MemoryTx;
use crate::ports::{FirstStepRows, StoreResult};

/// The steps taken, by who took them.
pub(super) type FirstStepState = BTreeSet<(ProjectId, MemberId, FirstStep)>;

#[async_trait]
impl FirstStepRows for MemoryTx {
    async fn first_steps(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<BTreeSet<FirstStep>> {
        let taken = self.work.first_steps.iter();
        Ok(taken
            .filter(|(of, by, _)| (*of, *by) == (project, member))
            .map(|(_, _, step)| *step)
            .collect())
    }

    async fn save_first_steps(
        &mut self,
        project: ProjectId,
        member: MemberId,
        steps: &BTreeSet<FirstStep>,
    ) -> StoreResult<()> {
        let taken = steps.iter().map(|step| (project, member, *step));
        self.work.first_steps.extend(taken);
        Ok(())
    }

    async fn delete_first_steps_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()> {
        let is_theirs = |of: &ProjectId, by: &MemberId| (*of, *by) == (project, member);
        self.work
            .first_steps
            .retain(|(of, by, _)| !is_theirs(of, by));
        Ok(())
    }
}
