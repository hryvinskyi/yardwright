//! The author of a note deleting it.

use std::sync::Arc;

use yw_domain::ids::{ItemId, NoteId};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, Missing};
use crate::ports::{Clock, EventNotifier, Store};
use crate::use_cases::lookups::existing_item;
use crate::work::Work;

/// Deletes a note with the reactions to it and its files, for its author alone. What it said is kept nowhere: the
/// item's history says who deleted it and when. Deleting a note that is gone changes nothing.
pub struct RemoveNote {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl RemoveNote {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Deletes the note of the item, and answers whether there was one.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] for an item the project
    /// does not have, or a note of another item; [`AppError::Note`] for a note of another member and
    /// for one that stays as it is; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        item: ItemId,
        note: NoteId,
    ) -> Result<bool, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        existing_item(&mut work, item).await?;
        let Some(stored) = work.note(actor.project, note).await? else {
            return Ok(false);
        };
        if stored.note.item != item {
            return Err(AppError::NotFound(Missing::Note(note)));
        }
        let removed = stored.note.remove(actor.member, stored.origin())?;
        work.delete_note(actor.project, note).await?;
        work.record(now, removed).await?;
        work.commit(&*self.notifier).await?;
        Ok(true)
    }
}
