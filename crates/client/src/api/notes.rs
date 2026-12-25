//! What a member does with a note after it was written.

use serde::{Deserialize, Serialize};

use yw_domain::handle::Handle;

use super::MadeNote;

/// A reaction to a note, with who gave it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemReaction {
    /// Its name, which a newer server may add to.
    pub reaction: String,
    /// The members who gave it, in the order they did.
    pub by: Vec<Handle>,
}

/// `PATCH /v1/items/{id}/notes/{note}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChangeNoteRequest {
    /// What it is to say.
    pub text: String,
    /// The text it was changed from: a note that says something else by now stays as it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only_from: Option<String>,
}

/// The answer of changing a note.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedNote {
    /// The note as it is now.
    pub note: MadeNote,
    /// Whether it said something else before.
    pub changed: bool,
}

/// The answer of deleting a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoteRemoved {
    /// Whether there was such a note.
    pub removed: bool,
}

/// The answer of giving a reaction or taking it back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reacted {
    /// Whether the member's reaction is there now.
    pub given: bool,
    /// Whether it was otherwise before.
    pub changed: bool,
}
