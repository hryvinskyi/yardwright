//! The project's members, the caller among them, and their tokens.

use reqwest::Method;
use serde::Deserialize;

use yw_domain::handle::Handle;

use super::{Client, Empty, percent_encode_segment};
use crate::api::{Enrolled, Me, Member, MemberRemoved, NewMember, TokenRevoked};
use crate::error::ClientError;

#[derive(Deserialize)]
struct MembersAnswer {
    members: Vec<Member>,
}

impl Client {
    /// `GET /v1/me`: the caller, their project, its repositories and settings.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn me(&self) -> Result<Me, ClientError> {
        self.send(self.request(Method::GET, "/v1/me")).await
    }

    /// `GET /v1/members`: the project's members, ordered by handle.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn members(&self) -> Result<Vec<Member>, ClientError> {
        let answer: MembersAnswer = self.send(self.request(Method::GET, "/v1/members")).await?;
        Ok(answer.members)
    }

    /// `POST /v1/admin/members`: adds a member and answers their first token.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn add_member(&self, member: &NewMember) -> Result<Enrolled, ClientError> {
        self.send(self.request(Method::POST, "/v1/admin/members").json(member))
            .await
    }

    /// `POST /v1/admin/members/{handle}/tokens`: revokes every token of a member and issues one.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn rotate_token(&self, handle: &Handle) -> Result<Enrolled, ClientError> {
        self.send(
            self.request(Method::POST, &format!("/v1/admin/members/{handle}/tokens"))
                .json(&Empty {}),
        )
        .await
    }

    /// `DELETE /v1/admin/members/{handle}`: removes a member from the project, releasing what they
    /// held.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn remove_member(&self, handle: &Handle) -> Result<MemberRemoved, ClientError> {
        self.send(self.request(Method::DELETE, &format!("/v1/admin/members/{handle}")))
            .await
    }

    /// `DELETE /v1/admin/tokens/{prefix}`: revokes one token by its prefix.
    ///
    /// # Errors
    /// [`ClientError`].
    pub async fn revoke_token(&self, prefix: &str) -> Result<TokenRevoked, ClientError> {
        let segment = percent_encode_segment(prefix);
        self.send_repeatable(self.request(Method::DELETE, &format!("/v1/admin/tokens/{segment}")))
            .await
    }
}
