//! The outside tracker: the members' tokens for it and what is written to it.

use reqwest::Method;
use reqwest::header::{CONTENT_TYPE, HeaderValue};

use super::Client;
use crate::api::{
    TrackerActionAnswer, TrackerCommentRequest, TrackerLabelRequest, TrackerSecret,
    TrackerStatusAnswer, TrackerTokenAnswer, TrackerTokenCleared, TrackerTokens,
};
use crate::error::ClientError;

impl Client {
    /// `PUT /v1/tracker/token`: stores the caller's GitHub token, sent as plain text, once GitHub
    /// says whose it is.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no tracker tokens; [`ClientError`].
    pub async fn set_tracker_token(
        &self,
        token: &TrackerSecret,
    ) -> Result<TrackerTokenAnswer, ClientError> {
        let request = self
            .request(Method::PUT, "/v1/tracker/token")
            .header(CONTENT_TYPE, HeaderValue::from_static("text/plain"))
            .body(token.expose().to_owned());
        self.newer_route(self.send(request).await)
    }

    /// `GET /v1/tracker/token`: where the caller's GitHub token stands.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no tracker tokens; [`ClientError`].
    pub async fn tracker_token(&self) -> Result<TrackerTokenAnswer, ClientError> {
        let request = self.request(Method::GET, "/v1/tracker/token");
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `DELETE /v1/tracker/token`: deletes the caller's GitHub token.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no tracker tokens; [`ClientError`].
    pub async fn clear_tracker_token(&self) -> Result<TrackerTokenCleared, ClientError> {
        let request = self.request(Method::DELETE, "/v1/tracker/token");
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `GET /v1/tracker/tokens`: where every person's GitHub token stands, for an admin.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that keeps no tracker tokens; [`ClientError`].
    pub async fn tracker_tokens(&self) -> Result<TrackerTokens, ClientError> {
        let request = self.request(Method::GET, "/v1/tracker/tokens");
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `GET /v1/tracker/status`: where the project's writes to the tracker stand.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that writes to no tracker; [`ClientError`].
    pub async fn tracker_status(&self) -> Result<TrackerStatusAnswer, ClientError> {
        let request = self.request(Method::GET, "/v1/tracker/status");
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `POST /v1/tracker/comments`: files a comment on an issue or a pull request under a key,
    /// posted in the caller's name once however often it is filed; sent again when its answer is
    /// lost, since the key makes that safe.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that files no such comment; [`ClientError`].
    pub async fn file_tracker_comment(
        &self,
        comment: &TrackerCommentRequest,
    ) -> Result<TrackerActionAnswer, ClientError> {
        let request = self
            .request(Method::POST, "/v1/tracker/comments")
            .json(comment);
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `POST /v1/tracker/labels`: queues a verified event's issue label once per item and run.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server without a label queue route; [`ClientError`]
    /// when the request could not be accepted.
    pub async fn file_tracker_label(
        &self,
        label: &TrackerLabelRequest,
    ) -> Result<TrackerActionAnswer, ClientError> {
        let request = self.request(Method::POST, "/v1/tracker/labels").json(label);
        self.newer_route(self.send_repeatable(request).await)
    }

    /// `POST /v1/admin/tracker/actions/{id}/retry`: queues a blocked or failed write again, for
    /// its author or an admin.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that writes to no tracker; [`ClientError`].
    pub async fn retry_tracker_action(&self, id: u64) -> Result<TrackerActionAnswer, ClientError> {
        let request = self.request(
            Method::POST,
            &format!("/v1/admin/tracker/actions/{id}/retry"),
        );
        self.newer_route(self.send(request).await)
    }

    /// `POST /v1/admin/tracker/actions/{id}/cancel`: drops a write that has not been made, for
    /// its author or an admin.
    ///
    /// # Errors
    /// [`ClientError::ServerTooOld`] from a server that writes to no tracker; [`ClientError`].
    pub async fn cancel_tracker_action(&self, id: u64) -> Result<TrackerActionAnswer, ClientError> {
        let request = self.request(
            Method::POST,
            &format!("/v1/admin/tracker/actions/{id}/cancel"),
        );
        self.newer_route(self.send(request).await)
    }
}
