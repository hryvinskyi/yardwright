//! The invitations into a project, as its admins manage them.

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use yw_domain::handle::Handle;
use yw_domain::ids::InvitationId;
use yw_domain::member::PersonRole;
use yw_domain::notify::MailAddress;

use crate::token::Token;

/// `POST /v1/admin/invitations`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NewInvitation {
    /// The role of whoever joins with it.
    pub role: PersonRole,
    /// The address its link goes to by mail.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub email: Option<MailAddress>,
}

/// Where an invitation stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvitationState {
    /// One person can still join with it.
    Open,
    /// Somebody joined with it.
    Used,
    /// An admin withdrew it.
    Withdrawn,
    /// Its time ran out.
    Expired,
}

/// An invitation, without the secret of its link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invitation {
    /// Its number.
    pub id: InvitationId,
    /// The role of whoever joins with it.
    pub role: PersonRole,
    /// The admin who made it; `None` for the server's operator.
    pub by: Option<Handle>,
    /// Where it stands.
    pub state: InvitationState,
    /// When it was made.
    #[serde(with = "time::serde::rfc3339")]
    pub made_at: OffsetDateTime,
    /// Until when somebody can join with it, unless it ends sooner.
    #[serde(with = "time::serde::rfc3339")]
    pub expires_at: OffsetDateTime,
    /// Since when nobody can.
    #[serde(with = "time::serde::rfc3339::option")]
    pub ended_at: Option<OffsetDateTime>,
    /// The member who joined with it.
    pub used_by: Option<Handle>,
    /// The address it was mailed to, which the server keeps only while it is open.
    pub mailed_to: Option<String>,
}

/// What became of the mail of an invitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvitationMail {
    /// The mail server took it.
    Sent,
    /// It was not sent.
    NotSent(NotMailed),
}

/// Why the mail of an invitation was not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotMailed {
    /// The mail server knows no such address.
    UnknownAddress,
    /// The mail server refused it.
    Refused,
    /// The mail server did not answer, or the reason is one this client does not know.
    #[serde(other)]
    Unavailable,
}

/// An invitation just made; the secret of its link is shown in this answer only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invited {
    /// The invitation.
    pub invitation: Invitation,
    /// The secret of its link.
    pub secret: Token,
    /// What became of its mail; `None` when it was to go to no address.
    pub mail: Option<InvitationMail>,
}

/// `GET /v1/admin/invitations`: the project's invitations, newest first, those of the last 30 days that
/// are open no more included.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invitations {
    /// The invitations.
    pub invitations: Vec<Invitation>,
}

/// `DELETE /v1/admin/invitations/{id}`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvitationWithdrawn {
    /// The invitation as it is then: one that was open no more stays as it ended.
    pub invitation: Invitation,
}
