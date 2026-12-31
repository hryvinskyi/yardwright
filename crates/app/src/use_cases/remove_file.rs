//! A member removing a file.

use std::sync::Arc;

use yw_domain::ids::{FileId, ItemId};
use yw_domain::item::{AttachedFile, FilePlace};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing};
use crate::ports::{Clock, EventNotifier, Store};
use crate::use_cases::lookups::existing_item;
use crate::work::Work;

/// Removes a file of an item, or of a note on it, for the member who attached it and for an admin;
/// and a draft for its author. What it held is kept nowhere: the item's history says what it was
/// called, who removed it and when. Removing a file that is gone changes nothing.
pub struct RemoveFile {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl RemoveFile {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Removes the file, and answers whether there was one. Another member's draft is answered as
    /// one that is gone.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an item the project
    /// does not have, or a file of another item; [`AppError::File`] for a file another member
    /// attached, unless an admin removes it; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        item: ItemId,
        file: FileId,
    ) -> Result<bool, AppError> {
        self.remove(actor, item, file, |_| true).await
    }

    /// Takes back a file that the caller sent for a note not written yet, and answers whether it was
    /// waiting for one. A file that a note took stays: its author may not know that the note was
    /// written, when the answer to it was lost.
    ///
    /// # Errors
    /// As [`RemoveFile::execute`].
    pub async fn execute_draft(
        &self,
        actor: &Actor,
        item: ItemId,
        file: FileId,
    ) -> Result<bool, AppError> {
        let waits = |file: &AttachedFile| file.place == FilePlace::Draft;
        self.remove(actor, item, file, waits).await
    }

    /// Removes the file if it `may_go`.
    async fn remove(
        &self,
        actor: &Actor,
        item: ItemId,
        file: FileId,
        may_go: impl Fn(&AttachedFile) -> bool + Send,
    ) -> Result<bool, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        existing_item(&mut work, item).await?;
        let stored = work.file(actor.project, file).await?;
        let there = stored.filter(|file| file.is_shown_to(actor.member) && may_go(file));
        let Some(stored) = there else {
            return Ok(false);
        };
        if stored.item != item {
            return Err(AppError::NotFound(Missing::File(file)));
        }
        let removed = stored.remove(actor.member, actor.role.is_admin())?;
        work.delete_file(actor.project, file).await?;
        if let Some(removed) = removed {
            work.record(now, removed).await?;
        }
        work.commit(&*self.notifier).await?;
        Ok(true)
    }
}
