//! The author of a note changing what it says.

use std::sync::Arc;

use yw_domain::ids::{ItemId, NoteId};
use yw_domain::item::{Note, NoteText};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, Store};
use crate::use_cases::lookups::existing_note;
use crate::work::Work;

/// What a note is to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeNoteInput {
    /// The item the note is on.
    pub item: ItemId,
    /// The note.
    pub note: NoteId,
    /// What it is to say.
    pub text: NoteText,
    /// The text its author changed it from. A note that says something else by now is left as it is;
    /// `None` changes it whatever it says.
    pub only_from: Option<NoteText>,
}

/// A note after its author asked for a change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedNote {
    /// The note as it is now.
    pub note: Note,
    /// Whether the change was made; the note said so already when it was not.
    pub changed: bool,
}

/// Changes what a note says, for its author alone. The text it had is kept nowhere: the item's
/// history says who changed it and when.
pub struct ChangeNote {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl ChangeNote {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Changes the note.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::NotFound`] when the item has no such
    /// note; [`AppError::Note`] for a note of another member, for one that stays as it is, and for
    /// one that no longer says what the change was made from; [`AppError::Store`] when the store
    /// fails.
    pub async fn execute(
        &self,
        actor: &Actor,
        input: ChangeNoteInput,
    ) -> Result<ChangedNote, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_for(&*self.store, actor).await?;
        let stored = existing_note(&mut work, input.item, input.note).await?;
        let origin = stored.origin();
        let mut note = stored.note;
        let made = note.change(
            actor.member,
            origin,
            input.only_from.as_ref(),
            input.text,
            now,
        )?;
        let Some(event) = made else {
            return Ok(ChangedNote {
                note,
                changed: false,
            });
        };
        work.save_note(actor.project, &note).await?;
        work.record(now, event).await?;
        work.commit(&*self.notifier).await?;
        Ok(ChangedNote {
            note,
            changed: true,
        })
    }
}
