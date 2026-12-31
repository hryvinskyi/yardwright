//! The rows the store keeps of the steps members took to their first run.

use std::collections::BTreeSet;

use async_trait::async_trait;

use yw_domain::first_steps::FirstStep;
use yw_domain::ids::{MemberId, ProjectId};

use super::store::StoreResult;

/// The steps each member took to their first run.
#[async_trait]
pub trait FirstStepRows: Send {
    /// Those the member took.
    async fn first_steps(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<BTreeSet<FirstStep>>;
    /// Keeps that the member took `steps`, beside those they took before.
    async fn save_first_steps(
        &mut self,
        project: ProjectId,
        member: MemberId,
        steps: &BTreeSet<FirstStep>,
    ) -> StoreResult<()>;
    /// Deletes every step of the member.
    async fn delete_first_steps_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
    ) -> StoreResult<()>;
}
