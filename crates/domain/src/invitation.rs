//! Invitations into a project: a link that makes the person who opens it a member, once.

use thiserror::Error;
use time::{Duration, OffsetDateTime};

use crate::ids::{InvitationId, MemberId};
use crate::member::PersonRole;
use crate::notify::MailAddress;

/// The most invitations of a project that are sent by mail in an hour.
const MOST_MAILS: usize = 20;

/// An invitation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invitation {
    /// Its number.
    pub id: InvitationId,
    /// The role of whoever joins with it.
    pub role: PersonRole,
    /// The admin who made it; `None` when the service's operator did it from the server's command
    /// line.
    pub by: Option<MemberId>,
    /// When it was made.
    pub made_at: OffsetDateTime,
    /// Since when nobody joins with it any more.
    pub expires_at: OffsetDateTime,
    /// That it was sent by mail, when it was.
    pub mailed: Option<Mailed>,
    /// How it ended before its time ran out, once it did.
    pub end: Option<InvitationEnd>,
}

/// An invitation that was sent by mail. The time stays when the address is erased: how many were sent
/// is counted by it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mailed {
    /// When.
    pub at: OffsetDateTime,
    /// Where to; `None` once the invitation is no longer open.
    pub to: Option<MailAddress>,
}

/// How an invitation ended before its time ran out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvitationEnd {
    /// Somebody joined with it.
    Used {
        /// When.
        at: OffsetDateTime,
        /// The member they became.
        member: MemberId,
    },
    /// It was taken back.
    Withdrawn {
        /// When.
        at: OffsetDateTime,
    },
}

/// Why no invitation is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum InvitationRefused {
    /// The project has as many open ones as it may.
    #[error(
        "a project has at most {} open invitations: withdraw one that nobody needs first",
        Invitation::MOST_OPEN
    )]
    Full,
    /// As many as may be were sent by mail within the last hour.
    #[error(
        "at most {MOST_MAILS} invitations of a project go out by mail in an hour: leave the address \
         out, and give the link to the person yourself"
    )]
    MailsLimited,
}

impl InvitationEnd {
    /// When it ended.
    const fn at(self) -> OffsetDateTime {
        match self {
            Self::Used { at, .. } | Self::Withdrawn { at } => at,
        }
    }
}

impl Invitation {
    /// How long somebody can join with it.
    pub const LASTS: Duration = Duration::days(7);

    /// How many of a project may be open at once.
    pub const MOST_OPEN: usize = 50;

    /// How long one that is no longer open stays on record.
    pub const KEPT: Duration = Duration::days(30);

    /// An invitation made `now`, which goes `mail_to` that address when there is one.
    pub fn new(
        id: InvitationId,
        role: PersonRole,
        by: Option<MemberId>,
        mail_to: Option<MailAddress>,
        now: OffsetDateTime,
    ) -> Self {
        Self {
            id,
            role,
            by,
            made_at: now,
            expires_at: now + Self::LASTS,
            mailed: mail_to.map(|to| Mailed {
                at: now,
                to: Some(to),
            }),
            end: None,
        }
    }

    /// Whether somebody can join with it.
    pub fn is_open(&self, now: OffsetDateTime) -> bool {
        self.end.is_none() && now < self.expires_at
    }

    /// Whether it has been closed for so long that its record goes.
    pub fn is_old(&self, now: OffsetDateTime) -> bool {
        let closed_at = self.end.map_or(self.expires_at, InvitationEnd::at);
        now >= closed_at + Self::KEPT
    }
}

/// Whether a project that has `open` invitations, and sent `mailed_in_the_last_hour` of them by mail,
/// makes another one, `by_mail` or not.
///
/// # Errors
/// [`InvitationRefused`] with what is in the way.
pub const fn may_invite(
    open: usize,
    mailed_in_the_last_hour: usize,
    by_mail: bool,
) -> Result<(), InvitationRefused> {
    if open >= Invitation::MOST_OPEN {
        Err(InvitationRefused::Full)
    } else if by_mail && mailed_in_the_last_hour >= MOST_MAILS {
        Err(InvitationRefused::MailsLimited)
    } else {
        Ok(())
    }
}

#[cfg(test)]
#[path = "invitation_tests.rs"]
mod tests;
