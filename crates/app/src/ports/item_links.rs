//! The links between work items.

use async_trait::async_trait;

use yw_domain::ids::{ItemId, ProjectId};
use yw_domain::item::Link;

use super::store::StoreResult;

/// Links between work items.
#[async_trait]
pub trait ItemLinkRows: Send {
    /// Stores a link unless one of the same kind between the same two items is stored; a
    /// `differs` link is one link whichever way it was given. Answers whether it was stored.
    async fn insert_link(&mut self, project: ProjectId, link: &Link) -> StoreResult<bool>;
    /// Deletes the stored link of this kind from the one item to the other. One of another kind,
    /// and one the other way round, stay.
    async fn delete_link(&mut self, project: ProjectId, link: &Link) -> StoreResult<()>;
    /// Every link from or to an item, in the order they were stored.
    async fn links_of(&mut self, project: ProjectId, item: ItemId) -> StoreResult<Vec<Link>>;
}
