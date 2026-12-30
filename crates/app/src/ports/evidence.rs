//! The evidence given on work items.

use async_trait::async_trait;

use yw_domain::ids::{ItemId, ProjectId};

use super::store::StoreResult;
use crate::records::GivenEvidence;

/// Evidence that the work on an item is done.
#[async_trait]
pub trait EvidenceRows: Send {
    /// Keeps evidence given on an item; [`StoreError::Duplicate`](super::StoreError::Duplicate)
    /// when the item already holds evidence of that digest.
    async fn insert_evidence(
        &mut self,
        project: ProjectId,
        evidence: &GivenEvidence,
    ) -> StoreResult<()>;
    /// Records a person's attestation of evidence already held under the same text digest.
    async fn attest_evidence(
        &mut self,
        project: ProjectId,
        evidence: &GivenEvidence,
    ) -> StoreResult<()>;
    /// The evidence given on an item, in the order it was given (by time, then as it was kept).
    async fn evidence_given(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<GivenEvidence>>;
}
