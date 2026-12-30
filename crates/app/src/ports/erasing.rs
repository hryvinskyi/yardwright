//! Erasing a project whose time ran out, a part at a time.

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::ProjectId;

use super::store::StoreResult;

/// How far the erasing of a project is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Erased {
    /// A part went, and more is left.
    More,
    /// Nothing of the project is left.
    Done,
    /// Nothing was erased: the project is not to be deleted, or has time left.
    Kept,
}

/// Erases projects. A project can hold more than one transaction may delete while others wait to
/// write, so it goes in parts, each a short transaction of its own.
#[async_trait]
pub trait ProjectErasing: Send + Sync {
    /// Erases the next part of the project. The first one marks since when it is being erased, and
    /// the project's own row goes with the last, so a project whose erasing was interrupted is gone
    /// on with by asking again.
    ///
    /// # Errors
    /// [`StoreError`] when the store fails, or holds rows it cannot tell the project of. Nothing of
    /// this part was erased then.
    ///
    /// [`StoreError`]: super::StoreError
    async fn erase_some(&self, project: ProjectId, now: OffsetDateTime) -> StoreResult<Erased>;
}
