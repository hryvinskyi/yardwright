//! The channels outside the sessions that a member is told through.

use reqwest::Method;

use yw_domain::notify::ChannelKind;

use super::Client;
use crate::api::{ConfirmAnswer, ConfirmChannel, NotifyChannels, SetChannel, SetChannelAnswer};
use crate::error::ClientError;

impl Client {
    /// `GET /v1/me/notify`: the caller's outside channels, one line for each kind.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that has no outside channels; [`ClientError`].
    pub async fn notify_channels(&self) -> Result<NotifyChannels, ClientError> {
        let request = self.request(Method::GET, "/v1/me/notify");
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `PUT /v1/me/notify/{kind}`: sets the caller's channel of the kind and has its code
    /// handed out.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that has no outside channels; [`ClientError`].
    pub async fn set_channel(
        &self,
        kind: ChannelKind,
        channel: &SetChannel,
    ) -> Result<SetChannelAnswer, ClientError> {
        let request = self
            .request(Method::PUT, &format!("/v1/me/notify/{}", kind.key()))
            .json(channel);
        self.newer_route(self.send(request).await)
    }

    /// `POST /v1/me/notify/confirm`: confirms the caller's pending channel whose code this is.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that has no outside channels; [`ClientError`].
    pub async fn confirm_channel(
        &self,
        confirm: &ConfirmChannel,
    ) -> Result<ConfirmAnswer, ClientError> {
        let request = self
            .request(Method::POST, "/v1/me/notify/confirm")
            .json(confirm);
        self.newer_route(self.send(request).await)
    }

    /// `DELETE /v1/me/notify/{kind}`: removes the caller's channel of the kind, if they have
    /// one; the server answers no content.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that has no outside channels; [`ClientError`].
    pub async fn remove_channel(&self, kind: ChannelKind) -> Result<(), ClientError> {
        let request = self.request(Method::DELETE, &format!("/v1/me/notify/{}", kind.key()));
        self.newer_route(self.send_repeatable(request).await)
    }
}
