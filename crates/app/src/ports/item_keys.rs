//! What names a work item outside yw.

use async_trait::async_trait;

use yw_domain::ids::{ItemId, ProjectId};
use yw_domain::item::ExternalRef;

use super::store::StoreResult;
use crate::records::SourceKey;

/// The import key an item was made with, and its reference in an outside tracker.
#[async_trait]
pub trait ItemKeyRows: Send {
    /// The item an import key was given to.
    async fn item_by_import_key(
        &mut self,
        project: ProjectId,
        key: &SourceKey,
    ) -> StoreResult<Option<ItemId>>;
    /// Gives an item the key the scripted write that made it carried;
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate) when another item of the project has
    /// it.
    async fn set_item_import_key(
        &mut self,
        project: ProjectId,
        id: ItemId,
        key: &SourceKey,
    ) -> StoreResult<()>;
    /// Gives an item its reference in an outside tracker in place of the one it had;
    /// [`StoreError::Duplicate`](super::StoreError::Duplicate) when another item of the project has
    /// it.
    async fn set_item_ref(
        &mut self,
        project: ProjectId,
        id: ItemId,
        reference: &ExternalRef,
    ) -> StoreResult<()>;
}
