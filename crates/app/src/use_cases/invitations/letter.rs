//! The mail an invitation goes out in.

use std::fmt;
use std::sync::Arc;

use yw_domain::invitation::Invitation;
use yw_domain::member::PersonRole;
use yw_domain::notify::{MailAddress, SendFailureKind};

use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Letter, Mailer, StoreError};
use crate::public_url::PublicUrl;
use crate::token::SecretToken;
use crate::utc_text::utc_minute;
use crate::work::Work;

use super::{Inviter, Mailing, NotMailed};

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
    pub(super) async fn mail(
        &self,
        work: &mut Work,
        invitation: &Invitation,
        to: MailAddress,
        secret: &SecretToken,
    ) -> Result<UnsentMail, AppError> {
        let id = work.project_id();
        let project = work.project(id).await?.ok_or_else(|| {
            AppError::Store(StoreError::Corrupt {
                what: format!("an invitation leads into project {id}, which does not exist"),
            })
        })?;
        let project = project.look.shown(&project.slug);
        let Inviter { handle, name } = Inviter::of(work, invitation).await?;
        let role = match invitation.role {
            PersonRole::Admin => "an admin",
            PersonRole::Member => "a member",
        };
        // The secret stands behind the #, which a browser sends to no server.
        let link = self.base.join(&format!("/ui/join#{}", secret.expose()));
        let until = utc_minute(invitation.expires_at);
        let letter = Letter {
            to,
            subject: format!("{name} invites you to {project} on yw"),
            body: format!(
                "{name} ({handle}) invites you to the project {project} on yw, as {role}.\n\n\
                 Open this link to join:\n{link}\n\n\
                 It lets one person join, until {until}. Whoever opens it first can use it, \
                 so pass it on to nobody.\n\
                 If you do not know this project, ignore this mail.\n"
            ),
        };
        Ok(UnsentMail {
            mailer: self.mailer.clone(),
            letter,
        })
    }
}

/// The mail of an invitation, written and not sent. It carries the secret of the link, so `Debug` shows
/// nothing of it.
pub struct UnsentMail {
    mailer: Arc<dyn Mailer>,
    letter: Letter,
}

impl fmt::Debug for UnsentMail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("UnsentMail").field(&self.letter).finish()
    }
}

impl UnsentMail {
    /// Sends it, once. The mail server is waited for as long as the [`Mailer`] waits.
    pub async fn send(self) -> Mailing {
        match self.mailer.send(&self.letter).await {
            Ok(()) => Mailing::Sent,
            Err(failure) => {
                tracing::warn!(reason = %failure.reason, "the mail of an invitation was not sent");
                Mailing::NotSent(NotMailed::because(failure.kind))
            }
        }
    }
}

impl NotMailed {
    /// What the person who invites is told of the mail server's answer.
    const fn because(kind: SendFailureKind) -> Self {
        match kind {
            SendFailureKind::AddressGone => Self::UnknownAddress,
            SendFailureKind::Permanent => Self::Refused,
            SendFailureKind::Transient => Self::Unavailable,
        }
    }
}
