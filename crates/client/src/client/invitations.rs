//! The invitations into the caller's project.

use reqwest::Method;

use yw_domain::ids::InvitationId;

use super::Client;
use crate::api::{InvitationWithdrawn, Invitations, Invited, NewInvitation};
use crate::error::ClientError;

impl Client {
    /// `POST /v1/admin/invitations`: makes an invitation, and has its link mailed when it names an
    /// address.
    ///
    /// # Errors
    /// `forbidden` unless the caller is an admin; `invitations_full` and `invitations_limited`;
    /// `mail_off` for an address on a server that sends no mail; [`ClientError::ServerTooOld`] from a
    /// server without invitations; [`ClientError`].
    pub async fn invite(&self, new: &NewInvitation) -> Result<Invited, ClientError> {
        let request = self.request(Method::POST, "/v1/admin/invitations");
        self.newer_route(self.send(request.json(new)).await)
    }

    /// The link somebody joins by with an invitation just made. What follows the `#` stays in their
    /// browser.
    pub fn join_link(&self, invited: &Invited) -> String {
        let secret = invited.secret.expose();
        self.server.route(&format!("/ui/join#{secret}"))
    }

    /// `GET /v1/admin/invitations`: the project's invitations, newest first.
    ///
    /// # Errors
    /// `forbidden` unless the caller is an admin; [`ClientError::ServerTooOld`] from a server without
    /// invitations; [`ClientError`].
    pub async fn invitations(&self) -> Result<Invitations, ClientError> {
        let request = self.request(Method::GET, "/v1/admin/invitations");
        self.newer_route(self.send(request).await)
    }

    /// `DELETE /v1/admin/invitations/{id}`: withdraws an invitation, so that nobody joins with it.
    ///
    /// # Errors
    /// `forbidden` unless the caller is an admin; `not_found` for one the project has not;
    /// [`ClientError::ServerTooOld`] from a server without invitations; [`ClientError`].
    pub async fn withdraw_invitation(
        &self,
        id: InvitationId,
    ) -> Result<InvitationWithdrawn, ClientError> {
        let request = self.request(Method::DELETE, &format!("/v1/admin/invitations/{id}"));
        self.newer_route(self.send_repeatable(request).await)
    }
}
