//! The rows the store keeps of what reached members while they worked.

use async_trait::async_trait;
use yw_domain::delivery::{Delivery, DeliverySubject};
use yw_domain::ids::{MemberId, ProjectId};

use super::store::StoreResult;

/// What reached a member while they worked, one delivery per member and subject.
#[async_trait]
pub trait DeliveryRows: Send {
    /// Stores a delivery. A second one of the same subject to the same member fails with
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate), whichever session claims it.
    async fn insert_delivery(&mut self, project: ProjectId, delivery: &Delivery)
    -> StoreResult<()>;
    /// The member's delivery of the subject, if one was claimed.
    async fn delivery(
        &mut self,
        project: ProjectId,
        member: MemberId,
        subject: &DeliverySubject,
    ) -> StoreResult<Option<Delivery>>;
    /// The member's deliveries of any of these subjects, in the order of `subjects`.
    async fn deliveries(
        &mut self,
        project: ProjectId,
        member: MemberId,
        subjects: &[DeliverySubject],
    ) -> StoreResult<Vec<Delivery>>;
}
