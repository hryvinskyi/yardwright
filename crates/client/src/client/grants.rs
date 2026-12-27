//! Grants: letting another member edit in an area, and asking for that.

use reqwest::Method;

use yw_domain::ids::GrantId;

use super::Client;
use crate::api::{GrantAskRequest, GrantAsked, GrantRequest, Granted, Revoked};
use crate::error::ClientError;

impl Client {
    /// `POST /v1/grants`: lets another member edit inside an area the caller holds.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn grant(&self, grant: &GrantRequest) -> Result<Granted, ClientError> {
        self.send(self.request(Method::POST, "/v1/grants").json(grant))
            .await
    }

    /// `DELETE /v1/grants/{id}`: withdraws a grant, as its grantor or an admin.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn revoke_grant(&self, id: GrantId) -> Result<Revoked, ClientError> {
        self.send(self.request(Method::DELETE, &format!("/v1/grants/{id}")))
            .await
    }

    /// `POST /v1/grant-requests`: asks whoever holds an area for a grant there, for the caller's
    /// live claim on an item.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn ask_grant(&self, ask: &GrantAskRequest) -> Result<GrantAsked, ClientError> {
        self.send(self.request(Method::POST, "/v1/grant-requests").json(ask))
            .await
    }
}
