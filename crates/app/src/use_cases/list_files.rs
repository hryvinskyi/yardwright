//! The files of an item.

use std::sync::Arc;

use yw_domain::ids::ItemId;
use yw_domain::run::order::ItemDigest;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing};
use crate::evidence::digest_of_item;
use crate::named::{NamedFile, Names};
use crate::ports::Store;
use crate::work::Work;

/// The files of an item, as one reading of it found them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilesListed {
    /// Every file of the item and of the notes on it, in the order they were attached. A draft is
    /// left out.
    pub files: Vec<NamedFile>,
    /// The digest of what the item says to do, its own files among it.
    pub digest: ItemDigest,
}

/// Lists the files of an item, for whoever reads the item.
pub struct ListFiles {
    store: Arc<dyn Store>,
}

impl ListFiles {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
        }
    }

    /// The files.
    ///
    /// # Errors
    /// [`AppError::NotFound`] for an item the project does not have; [`AppError::Store`] when the
    /// store fails.
    pub async fn execute(&self, actor: &Actor, item: ItemId) -> Result<FilesListed, AppError> {
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let state = work.item_state(actor.project, item).await?;
        let state = state.ok_or(AppError::NotFound(Missing::Item(item)))?;
        let files = work.files_of(actor.project, item).await?;
        let digest = digest_of_item(&state, &files)?;
        let names = Names::load(&mut work).await?;
        let files: Result<_, _> = files.into_iter().map(|file| names.file(file)).collect();
        Ok(FilesListed {
            files: files?,
            digest,
        })
    }
}
