//! The holds set on work items.

use async_trait::async_trait;

use yw_domain::ids::{HoldId, ItemId, MemberId, ProjectId};
use yw_domain::item::Hold;

use super::store::StoreResult;
use crate::records::SourceKey;

/// Holds on work items, and the source keys of those a script set.
#[async_trait]
pub trait HoldRows: Send {
    /// The items holding a hold that waits for `item`, ordered by id, each once.
    async fn items_waiting_for(
        &mut self,
        project: ProjectId,
        item: ItemId,
    ) -> StoreResult<Vec<ItemId>>;
    /// The items holding any hold, ordered by id, each once.
    async fn held_items(&mut self, project: ProjectId) -> StoreResult<Vec<ItemId>>;
    /// Every hold of the project with its item: by item id, each item's holds in the order they
    /// were set.
    async fn all_holds(&mut self, project: ProjectId) -> StoreResult<Vec<(ItemId, Hold)>>;
    /// The hold stored under a source key, with its item.
    async fn hold_by_source_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<(ItemId, Hold)>>;
    /// Gives a stored hold its source key; [`StoreError::Duplicate`](super::StoreError::Duplicate)
    /// when another hold of the project has it.
    async fn set_hold_source_key(
        &mut self,
        project: ProjectId,
        hold: HoldId,
        key: &SourceKey,
    ) -> StoreResult<()>;
    /// This member's active holds with a matching key prefix, newest first.
    async fn keyed_holds_by_member(
        &mut self,
        project: ProjectId,
        member: MemberId,
        prefix: &str,
    ) -> StoreResult<Vec<(ItemId, Hold, String)>>;
    /// The active holds this member made on the item without a source key.
    async fn unkeyed_holds_by_member(
        &mut self,
        project: ProjectId,
        item: ItemId,
        member: MemberId,
    ) -> StoreResult<Vec<Hold>>;
}
