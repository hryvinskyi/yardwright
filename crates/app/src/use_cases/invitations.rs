//! Inviting people into a project: a link that makes whoever opens it first a member.

mod letter;

use std::sync::Arc;

use time::Duration;

use yw_domain::event::{EventKind, InvitationMade, InvitationWithdrawn};
use yw_domain::handle::Handle;
use yw_domain::ids::InvitationId;
use yw_domain::invitation::{Invitation, InvitationEnd, may_invite};
use yw_domain::member::{DisplayName, PersonRole};
use yw_domain::notify::MailAddress;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, MembershipRefused, Missing};
use crate::named::{NamedInvitation, Names};
use crate::ports::{Clock, EventNotifier, IdGen, Store, StoreError, TokenGenerator, TokenHasher};
use crate::token::SecretToken;
use crate::work::Work;

use letter::Post;
pub use letter::UnsentMail;

/// How far back the mails of a project are counted.
const HOUR: Duration = Duration::hours(1);

/// The invitation to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteInput {
    /// The role of whoever joins with it.
    pub role: PersonRole,
    /// Where to send it by mail, when it is to go by mail too.
    pub mail_to: Option<MailAddress>,
}

/// The invitation made.
#[derive(Debug)]
pub struct MadeInvitation {
    /// The invitation.
    pub invitation: NamedInvitation,
    /// The secret of its link. It is shown once; only its hash is kept.
    pub secret: SecretToken,
    /// Its mail, which nobody sent yet; `None` when it was to go to no address.
    pub mail: Option<UnsentMail>,
}

/// The admin who invites, as whoever is invited is told of them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inviter {
    /// Their handle.
    pub handle: Handle,
    /// Their name.
    pub name: DisplayName,
}

impl Inviter {
    /// Who made this invitation into the transaction's project.
    pub(crate) async fn of(work: &mut Work, invitation: &Invitation) -> Result<Self, AppError> {
        let project = work.project_id();
        let admin = work.member(project, invitation.by).await?.ok_or_else(|| {
            AppError::Store(StoreError::Corrupt {
                what: format!(
                    "invitation {} is of member {}, who does not exist",
                    invitation.id, invitation.by
                ),
            })
        })?;
        Ok(Self {
            handle: admin.handle,
            name: admin.display_name,
        })
    }
}

/// What became of the mail that carries an invitation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mailing {
    /// The mail server took it.
    Sent,
    /// It was not sent, and is not tried again: the link is known to whoever made the invitation.
    NotSent(NotMailed),
}

/// Why a mail was not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotMailed {
    /// The mail server knows no such address.
    UnknownAddress,
    /// The mail server refused the mail, or refused to send for this server.
    Refused,
    /// The mail server could not be reached, or takes no mail for now.
    Unavailable,
}

/// The invitations of a project, for its admins (`invitation_made`, `invitation_withdrawn`).
pub struct Invitations {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGen>,
    tokens: Arc<dyn TokenGenerator>,
    hasher: Arc<dyn TokenHasher>,
    notifier: Arc<dyn EventNotifier>,
    post: Option<Post>,
}

impl Invitations {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            ids: deps.ids.clone(),
            tokens: deps.tokens.clone(),
            hasher: deps.hasher.clone(),
            notifier: deps.notifier.clone(),
            post: Post::of(deps),
        }
    }

    /// Whether an invitation can go out by mail from this server.
    pub fn sends_mail(&self) -> bool {
        self.post.is_some()
    }

    /// Makes an invitation into the project of the admin `by` and, when it names an address, writes its
    /// mail. Whoever asked sends that ([`UnsentMail::send`]): the invitation stands whatever becomes of
    /// it, and so does the secret, which is in this answer only.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless `by` is an admin; [`AppError::Membership`] when the project has as
    /// many open invitations as it may, or sent as many by mail, and for an address on a server that
    /// sends no mail; [`AppError::Store`] when the store fails.
    pub async fn make(&self, by: &Actor, input: InviteInput) -> Result<MadeInvitation, AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_administering(&*self.store, by).await?;
        let project = work.project_id();
        let post = match (&self.post, input.mail_to) {
            (Some(post), Some(to)) => Some((post, to)),
            (None, Some(_)) => return Err(MembershipRefused::MailOff.into()),
            (Some(_) | None, None) => None,
        };
        let open = work.open_invitations(project, now).await?;
        let mailed = work.mailed_invitations_since(project, now - HOUR).await?;
        may_invite(open, mailed, post.is_some()).map_err(MembershipRefused::from)?;

        let invitation = Invitation::new(
            InvitationId(self.ids.next()),
            input.role,
            by.member,
            post.as_ref().map(|(_, to)| to.clone()),
            now,
        );
        let secret = self.tokens.generate();
        work.insert_invitation(project, &invitation, &self.hasher.hash(&secret))
            .await?;
        let made = InvitationMade {
            role: invitation.role,
            by: invitation.by,
        };
        work.record(now, EventKind::InvitationMade(made)).await?;
        let mail = match post {
            Some((post, to)) => Some(post.mail(&mut work, &invitation, to, &secret).await?),
            None => None,
        };
        let invitation = Names::load(&mut work).await?.invitation(invitation)?;
        work.commit(&*self.notifier).await?;
        Ok(MadeInvitation {
            invitation,
            secret,
            mail,
        })
    }

    /// Every invitation on record, those no longer open included, newest first.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless `by` is an admin; [`AppError::Store`] when the store fails.
    pub async fn list(&self, by: &Actor) -> Result<Vec<NamedInvitation>, AppError> {
        let mut work = Work::begin_reading_administered(&*self.store, by).await?;
        let project = work.project_id();
        let names = Names::load(&mut work).await?;
        let invitations = work.invitations(project).await?;
        invitations
            .into_iter()
            .map(|invitation| names.invitation(invitation))
            .collect()
    }

    /// Withdraws an invitation, answering it as it is then: one that is not open any more stays as it
    /// ended.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless `by` is an admin; [`AppError::NotFound`] when the project has no
    /// such invitation; [`AppError::Store`] when the store fails.
    pub async fn withdraw(
        &self,
        by: &Actor,
        id: InvitationId,
    ) -> Result<NamedInvitation, AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_administering(&*self.store, by).await?;
        let project = work.project_id();
        let names = Names::load(&mut work).await?;
        let invitation = work
            .invitation(project, id)
            .await?
            .ok_or(AppError::NotFound(Missing::Invitation(id)))?;
        if !invitation.is_open(now) {
            return names.invitation(invitation);
        }
        let end = InvitationEnd::Withdrawn { at: now };
        work.end_invitation(project, id, &end).await?;
        let withdrawn = InvitationWithdrawn { by: by.member };
        work.record(now, EventKind::InvitationWithdrawn(withdrawn))
            .await?;
        let invitation = work.invitation(project, id).await?.unwrap_or(invitation);
        work.commit(&*self.notifier).await?;
        names.invitation(invitation)
    }
}

#[cfg(test)]
mod tests;
