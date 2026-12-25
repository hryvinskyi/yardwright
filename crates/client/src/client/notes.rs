//! What a member does with a note after it was written.

use reqwest::Method;

use yw_domain::ids::{ItemId, NoteId};
use yw_domain::item::Reaction;

use super::Client;
use crate::api::{ChangeNoteRequest, ChangedNote, NoteRemoved, Reacted};
use crate::error::ClientError;

impl Client {
    /// `PATCH /v1/items/{id}/notes/{note}`: changes what the member's own note says. Sent again, it
    /// changes nothing more.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that changes no note; `forbidden` for another
    /// member's note; `note_stays` for one that is also in the tracker or that a program recorded;
    /// `note_edited_meanwhile` for one that no longer says `only_from`; [`ClientError`].
    pub async fn change_note(
        &self,
        item: ItemId,
        note: NoteId,
        change: &ChangeNoteRequest,
    ) -> Result<ChangedNote, ClientError> {
        let path = format!("/v1/items/{item}/notes/{note}");
        let request = self.request(Method::PATCH, &path).json(change);
        self.newer_route(self.send(request).await)
    }

    /// `DELETE /v1/items/{id}/notes/{note}`: deletes the member's own note.
    ///
    /// # Errors
    /// As [`Client::change_note`].
    pub async fn remove_note(
        &self,
        item: ItemId,
        note: NoteId,
    ) -> Result<NoteRemoved, ClientError> {
        let path = format!("/v1/items/{item}/notes/{note}");
        let request = self.request(Method::DELETE, &path);
        self.newer_route(self.send(request).await)
    }

    /// `PUT` or `DELETE /v1/items/{id}/notes/{note}/reactions/{reaction}`: gives a note the member's
    /// reaction, or takes it back.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that knows no reactions; [`ClientError`].
    pub async fn react(
        &self,
        item: ItemId,
        note: NoteId,
        reaction: Reaction,
        given: bool,
    ) -> Result<Reacted, ClientError> {
        let method = if given { Method::PUT } else { Method::DELETE };
        let reaction = reaction.as_str();
        let path = format!("/v1/items/{item}/notes/{note}/reactions/{reaction}");
        self.newer_route(self.send(self.request(method, &path)).await)
    }
}
