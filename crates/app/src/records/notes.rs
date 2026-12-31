//! Notes on items and the reactions to them, as the store keeps them.

use time::OffsetDateTime;

use yw_domain::ids::{MemberId, NoteId};
use yw_domain::item::{Note, NoteOrigin, Reaction};

use crate::run_note_text;
use crate::source_key::SourceKey;

/// A stored note and the key of the write it belongs to, if any.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredNote {
    /// What was written.
    pub note: Note,
    /// The note's idempotence key.
    pub source_key: Option<SourceKey>,
}

impl StoredNote {
    /// How the note got into the project, as its key tells. A note without one was
    /// written by hand, unless its words are those of a run's question or answer, which an older
    /// client recorded.
    pub fn origin(&self) -> NoteOrigin {
        match &self.source_key {
            Some(key) => key.origin(),
            None if run_note_text::is_of_a_run(self.note.text.as_str()) => NoteOrigin::ByKey,
            None => NoteOrigin::ByHand,
        }
    }
}

/// A reaction a member gave to a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GivenReaction {
    /// The note.
    pub note: NoteId,
    /// Who gave it.
    pub by: MemberId,
    /// The reaction.
    pub reaction: Reaction,
    /// When.
    pub at: OffsetDateTime,
}
