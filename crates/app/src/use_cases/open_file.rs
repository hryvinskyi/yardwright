//! One file of an item, and what it holds.

use std::sync::Arc;

use yw_domain::ids::{FileId, ItemId};
use yw_domain::item::AttachedFile;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing};
use crate::ports::Store;
use crate::work::Work;

/// Reads a file of an item for whoever reads the item, and a draft for its author alone.
pub struct OpenFile {
    store: Arc<dyn Store>,
}

impl OpenFile {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
        }
    }

    /// The file, without what it holds.
    ///
    /// # Errors
    /// [`AppError::NotFound`] for a file the item does not have, and for another member's draft;
    /// [`AppError::Store`] when the store fails.
    pub async fn find(
        &self,
        actor: &Actor,
        item: ItemId,
        file: FileId,
    ) -> Result<AttachedFile, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        shown(&mut work, actor, item, file).await
    }

    /// What the file holds.
    ///
    /// # Errors
    /// As [`OpenFile::find`].
    pub async fn execute(
        &self,
        actor: &Actor,
        item: ItemId,
        file: FileId,
    ) -> Result<Vec<u8>, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        shown(&mut work, actor, item, file).await?;
        work.file_content(actor.project, file)
            .await?
            .ok_or(AppError::NotFound(Missing::File(file)))
    }
}

/// The file of this id on the item, when the member is told of it.
async fn shown(
    work: &mut Work,
    actor: &Actor,
    item: ItemId,
    id: FileId,
) -> Result<AttachedFile, AppError> {
    work.file(actor.project, id)
        .await?
        .filter(|file| file.item == item && file.is_shown_to(actor.member))
        .ok_or(AppError::NotFound(Missing::File(id)))
}
