//! Why somebody does not join a project, is not invited into it, or keeps their role in it.

use thiserror::Error;

use yw_domain::handle::Handle;
use yw_domain::invitation::InvitationRefused;
use yw_domain::member::RoleRefused;

/// Why the people of a project stay as they are.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MembershipRefused {
    /// The member keeps their role.
    #[error(transparent)]
    Role(#[from] RoleRefused),
    /// The operator asked to remove the only admin.
    #[error(
        "'{member}' is the only admin of this project; add another one first, with yw-server admin member add <handle> --project <project> --name <name> --role admin"
    )]
    OnlyAdmin {
        /// The admin.
        member: Handle,
    },
    /// No invitation is made.
    #[error(transparent)]
    Invitation(#[from] InvitationRefused),
    /// The invitation was to go by mail, which this server does not send.
    #[error(
        "this server sends no mail: leave the address out, and give the link to the person yourself"
    )]
    MailOff,
    /// Nobody joins with the link. Every cause reads the same.
    #[error(
        "this link lets nobody join: it was used or withdrawn, its time ran out, or a part of it is missing; ask whoever sent it for a new one"
    )]
    InvitationGone,
    /// Joining signs the browser in as the new member, and whoever is signed in there did not agree to
    /// be signed out.
    #[error(
        "this browser is signed in already, and joining would sign it out; agree to that first, or open the link in another browser"
    )]
    SignedInAlready,
}

impl MembershipRefused {
    /// The cause in a stable `snake_case` form.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Role(refused) => match refused {
                RoleRefused::Fixed => "role_fixed",
                RoleRefused::ChangedMeanwhile { .. } => "role_changed_meanwhile",
                RoleRefused::LastAdmin => "last_admin",
            },
            Self::OnlyAdmin { .. } => "last_admin",
            Self::Invitation(refused) => match refused {
                InvitationRefused::Full => "invitations_full",
                InvitationRefused::MailsLimited => "invitations_limited",
            },
            Self::MailOff => "mail_off",
            Self::InvitationGone => "invitation_gone",
            Self::SignedInAlready => "signed_in_already",
        }
    }
}
