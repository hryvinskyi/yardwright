//! Joining a project with the link of an invitation.

use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::event::{EventKind, MemberJoined};
use yw_domain::handle::Handle;
use yw_domain::ids::MemberId;
use yw_domain::invitation::{Invitation, InvitationEnd};
use yw_domain::member::{DisplayName, PersonRole, SENT_AGAIN_WITHIN};
use yw_domain::project::{ProjectLook, ProjectSlug};

use crate::dependencies::Dependencies;
use crate::error::{AppError, MembershipRefused, SignInRefused};
use crate::ports::{Clock, EventNotifier, Store, TokenHasher, Tx};
use crate::records::InProject;
use crate::token::{SecretToken, TokenHash};
use crate::use_cases::authenticate::is_there;
use crate::use_cases::enrolment::Enrolment;
use crate::use_cases::{CreatedMember, Inviter, NewMember};
use crate::work::Work;

/// What an open invitation shows whoever has its link, before they join.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownInvitation {
    /// The slug of the project it leads into.
    pub project: ProjectSlug,
    /// How that project looks.
    pub look: ProjectLook,
    /// The admin who made it.
    pub by: Inviter,
    /// The role of whoever joins with it.
    pub role: PersonRole,
    /// Since when nobody joins with it any more.
    pub expires_at: OffsetDateTime,
}

/// Somebody who joins. They name no tracker login, because they could name another person's.
#[derive(Debug)]
pub struct JoinInput {
    /// What the others address them by.
    pub handle: Handle,
    /// What the others see them as.
    pub display_name: DisplayName,
    /// A secret of the page they join from, so that the same request sent again is known as theirs.
    pub key: SecretToken,
    /// The member who is signed in in the browser they join from, and did not agree to be signed out.
    pub stays_signed_in: Option<InProject<MemberId>>,
}

/// Makes whoever has the link of an open invitation a member of its project, once, and issues their
/// token (`member_joined`). The link is all they show: every link that lets nobody join is refused
/// alike, whatever became of it.
pub struct JoinProject {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    hasher: Arc<dyn TokenHasher>,
    notifier: Arc<dyn EventNotifier>,
    enrolment: Enrolment,
}

impl JoinProject {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            hasher: deps.hasher.clone(),
            notifier: deps.notifier.clone(),
            enrolment: Enrolment::new(deps),
        }
    }

    /// What the invitation of this secret leads into. Looking changes nothing.
    ///
    /// # Errors
    /// [`AppError::Membership`] when nobody joins with the secret; [`AppError::ProjectMoved`] or
    /// [`AppError::ProjectEnds`] when the project of an open invitation takes no changes;
    /// [`AppError::Store`] when the store fails.
    pub async fn look(&self, secret: &str) -> Result<ShownInvitation, AppError> {
        let now = self.clock.now();
        let mut tx = self.store.read().await?;
        let found = self.invitation(&mut *tx, secret, now).await?;
        let invitation = found.record;
        if !invitation.is_open(now) {
            return Err(gone());
        }
        let mut work = Work::adopt(tx, found.project);
        work.require_here().await?;
        let project = work.project(found.project).await?.ok_or_else(gone)?;
        Ok(ShownInvitation {
            project: project.slug,
            look: project.look,
            by: Inviter::of(&mut work, &invitation).await?,
            role: invitation.role,
            expires_at: invitation.expires_at,
        })
    }

    /// Joins with the invitation of this secret.
    ///
    /// Whoever sent the request and never read its answer cannot know whether they joined, and the
    /// token in it is kept nowhere. So the same key sent again soon after they joined replaces that
    /// token with a new one, as long as nobody replaced or revoked it since. That request may have signed
    /// their browser in: whoever joined with the invitation is asked nothing for their own session.
    ///
    /// # Errors
    /// [`AppError::Membership`] when nobody joins with the secret; [`AppError::SignIn`] when somebody else
    /// stays signed in where they join from, and [`AppError::Duplicate`] when the handle is taken in the
    /// project; both of these leave the invitation open. [`AppError::ProjectMoved`] or [`AppError::ProjectEnds`] when the
    /// project takes no changes; [`AppError::Store`] when the store fails.
    pub async fn join(&self, secret: &str, input: JoinInput) -> Result<CreatedMember, AppError> {
        let now = self.clock.now();
        let key = self.hasher.hash(&input.key);
        let mut tx = self.store.begin().await?;
        let found = self.invitation(&mut *tx, secret, now).await?;
        let work = Work::adopt(tx, found.project);
        let invitation = found.record;
        match invitation.end {
            None if invitation.is_open(now) => {
                if input.stays_signed_in.is_some() {
                    return Err(SignInRefused::SignedInAlready.into());
                }
                let new = NewMember {
                    handle: input.handle,
                    display_name: input.display_name,
                    external_login: None,
                };
                self.first(work, &invitation, new, key, now).await
            }
            Some(InvitationEnd::Used { at, member }) if now - at <= SENT_AGAIN_WITHIN => {
                self.again(work, member, input.stays_signed_in, key, now)
                    .await
            }
            None | Some(InvitationEnd::Used { .. } | InvitationEnd::Withdrawn { .. }) => {
                Err(gone())
            }
        }
    }

    /// The invitation of this secret, open or not, into a project that is there at `now`.
    async fn invitation(
        &self,
        tx: &mut dyn Tx,
        secret: &str,
        now: OffsetDateTime,
    ) -> Result<InProject<Invitation>, AppError> {
        let secret = SecretToken::parse(secret).map_err(|_| gone())?;
        let found = tx.invitation_by_secret(&self.hasher.hash(&secret)).await?;
        let found = found.ok_or_else(gone)?;
        if is_there(tx, found.project, now).await? {
            Ok(found)
        } else {
            Err(gone())
        }
    }

    /// Makes `new` a member with the open invitation, which nobody joins with again.
    async fn first(
        &self,
        mut work: Work,
        invitation: &Invitation,
        new: NewMember,
        key: TokenHash,
        now: OffsetDateTime,
    ) -> Result<CreatedMember, AppError> {
        work.require_here().await?;
        let project = work.project_id();
        let role = invitation.role.into();
        let member = self.enrolment.add_member(&mut work, new, role, now).await?;
        let token = self
            .enrolment
            .issue_token(&mut work, member.id, Some(key), now)
            .await?;
        let used = InvitationEnd::Used {
            at: now,
            member: member.id,
        };
        work.end_invitation(project, invitation.id, &used).await?;
        let joined = MemberJoined {
            member: member.id,
            role,
            invited_by: Some(invitation.by),
        };
        work.record(now, EventKind::MemberJoined(joined)).await?;
        work.commit(&*self.notifier).await?;
        Ok(CreatedMember { member, token })
    }

    /// Replaces the token `member` was given for the request of this key, while it works.
    async fn again(
        &self,
        mut work: Work,
        member: MemberId,
        stays_signed_in: Option<InProject<MemberId>>,
        key: TokenHash,
        now: OffsetDateTime,
    ) -> Result<CreatedMember, AppError> {
        let project = work.project_id();
        let member = work.member(project, member).await?.ok_or_else(gone)?;
        let token = self
            .enrolment
            .replace_lost_token(&mut work, member.id, key, now)
            .await?
            .ok_or_else(gone)?;
        let is_theirs =
            |held: InProject<MemberId>| held.project == project && held.record == member.id;
        if !stays_signed_in.is_none_or(is_theirs) {
            return Err(SignInRefused::SignedInAlready.into());
        }
        work.commit_quietly().await?;
        Ok(CreatedMember { member, token })
    }
}

/// The one answer to every link that lets nobody join.
fn gone() -> AppError {
    MembershipRefused::InvitationGone.into()
}

#[cfg(test)]
#[path = "join_project_tests.rs"]
mod tests;
