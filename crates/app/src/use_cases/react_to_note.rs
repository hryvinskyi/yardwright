//! A member reacting to a note, or taking a reaction back.

use std::sync::Arc;

use yw_domain::ids::{ItemId, NoteId};
use yw_domain::item::Reaction;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, Store};
use crate::records::GivenReaction;
use crate::use_cases::lookups::existing_note;
use crate::work::Work;

/// What a member says of a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReactToNoteInput {
    /// The item the note is on.
    pub item: ItemId,
    /// The note.
    pub note: NoteId,
    /// The reaction.
    pub reaction: Reaction,
    /// Whether it is given rather than taken back.
    pub given: bool,
}

/// Gives a note a member's reaction or takes it back, whoever wrote the note. A reaction already
/// given, and one that is not there to take back, changes nothing.
pub struct ReactToNote {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl ReactToNote {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Gives the reaction or takes it back, and answers whether that changed anything.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when the item has no such
    /// note; [`AppError::Store`] when the store fails.
    pub async fn execute(&self, actor: &Actor, input: ReactToNoteInput) -> Result<bool, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let stored = existing_note(&mut work, input.item, input.note).await?;
        let reaction = GivenReaction {
            note: input.note,
            by: actor.member,
            reaction: input.reaction,
            at: now,
        };
        let changed = if input.given {
            work.react(actor.project, &reaction).await?
        } else {
            work.take_reaction_back(actor.project, &reaction).await?
        };
        if !changed {
            return Ok(false);
        }
        let event = stored
            .note
            .reacted(actor.member, input.reaction, input.given);
        work.record(now, event).await?;
        work.commit(&*self.notifier).await?;
        Ok(true)
    }
}
