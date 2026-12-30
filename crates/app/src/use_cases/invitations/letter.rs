//! The mail an invitation goes out in.

use std::sync::Arc;

use time::{OffsetDateTime, UtcOffset};

use yw_domain::invitation::Invitation;
use yw_domain::member::PersonRole;
use yw_domain::notify::MailAddress;

use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{FailureReason, Letter, Mailer, StoreError};
use crate::public_url::PublicUrl;
use crate::token::SecretToken;
use crate::work::Work;

use super::{Mailing, NotMailed};

/// What a server that sends mail sends an invitation with.
pub(super) struct Post {
    mailer: Arc<dyn Mailer>,
    base: PublicUrl,
}

impl Post {
    /// `None` when the server sends no mail.
    pub(super) fn of(deps: &Dependencies) -> Option<Self> {
        Some(Self {
            mailer: deps.mailer.clone()?,
            base: deps.public_url.clone()?,
        })
    }

    /// The mail that takes the invitation of the transaction's project `to` this address.
    pub(super) async fn letter(
        &self,
        work: &mut Work,
        invitation: &Invitation,
        to: MailAddress,
        secret: &SecretToken,
    ) -> Result<Letter, AppError> {
        let id = work.project_id();
        let project = work.project(id).await?.ok_or_else(|| {
            AppError::Store(StoreError::Corrupt {
                what: format!("an invitation leads into project {id}, which does not exist"),
            })
        })?;
        let project = project.look.shown(&project.slug);
        let inviter = match invitation.by {
            Some(admin) => work.member(id, admin).await?,
            None => None,
        };
        let (subject, opening) = match inviter {
            Some(admin) => (
                format!("{} invites you to {project} on yw", admin.display_name),
                format!("{} ({}) invites you", admin.display_name, admin.handle),
            ),
            None => (
                format!("You are invited to {project} on yw"),
                "You are invited".to_owned(),
            ),
        };
        let role = match invitation.role {
            PersonRole::Admin => "an admin",
            PersonRole::Member => "a member",
        };
        // The secret stands behind the #, which a browser sends to no server.
        let link = self.base.join(&format!("/ui/join#{}", secret.expose()));
        let until = to_the_minute(invitation.expires_at);
        Ok(Letter {
            to,
            subject,
            body: format!(
                "{opening} to the project {project} on yw, as {role}.\n\n\
                 Open this link to join:\n{link}\n\n\
                 It lets one person join, until {until}. Whoever opens it first can use it, \
                 so pass it on to nobody.\n\
                 If you do not know this project, ignore this mail.\n"
            ),
        })
    }

    /// Sends the letter, once.
    pub(super) async fn send(&self, letter: &Letter) -> Mailing {
        match self.mailer.send(letter).await {
            Ok(()) => Mailing::Sent,
            Err(failure) => {
                tracing::warn!(reason = %failure.reason, "the mail of an invitation was not sent");
                Mailing::NotSent(NotMailed::because(failure.reason))
            }
        }
    }
}

impl NotMailed {
    /// What the person who invites is told of the mail server's answer.
    const fn because(reason: FailureReason) -> Self {
        match reason {
            FailureReason::UnknownAddress => Self::UnknownAddress,
            FailureReason::Smtp5xx
            | FailureReason::Http4xx
            | FailureReason::Refused
            | FailureReason::Credentials => Self::Refused,
            FailureReason::Smtp4xx
            | FailureReason::Http429
            | FailureReason::Http5xx
            | FailureReason::Timeout => Self::Unavailable,
        }
    }
}

/// The time in UTC as a person reads it: `2026-03-09 14:40 UTC`.
fn to_the_minute(at: OffsetDateTime) -> String {
    let at = at.to_offset(UtcOffset::UTC);
    format!("{} {:02}:{:02} UTC", at.date(), at.hour(), at.minute())
}
