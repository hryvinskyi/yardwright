//! The invitations of the in-memory store.

use std::collections::BTreeMap;

use async_trait::async_trait;
use time::OffsetDateTime;

use yw_domain::ids::{InvitationId, MemberId, ProjectId};
use yw_domain::invitation::{Invitation, InvitationEnd};

use super::MemoryTx;
use crate::ports::{InvitationRows, StoreError, StoreResult};
use crate::records::InProject;
use crate::token::TokenHash;

/// Each invitation with the hash of its secret, by its project and its id.
pub(super) type InvitationState = BTreeMap<(ProjectId, InvitationId), (TokenHash, Invitation)>;

fn close(invitation: &mut Invitation, end: InvitationEnd) {
    invitation.end = Some(end);
    erase_address(invitation);
}

fn erase_address(invitation: &mut Invitation) {
    if let Some(mailed) = &mut invitation.mailed {
        mailed.to = None;
    }
}

impl MemoryTx {
    fn invitations_of(&self, project: ProjectId) -> impl Iterator<Item = &Invitation> {
        let all = self.work.invitations.iter();
        all.filter(move |((of, _), _)| *of == project)
            .map(|(_, (_, invitation))| invitation)
    }
}

#[async_trait]
impl InvitationRows for MemoryTx {
    async fn insert_invitation(
        &mut self,
        project: ProjectId,
        invitation: &Invitation,
        secret: &TokenHash,
    ) -> StoreResult<()> {
        let key = (project, invitation.id);
        let kept = &mut self.work.invitations;
        if kept.contains_key(&key) || kept.values().any(|(of, _)| of == secret) {
            return Err(StoreError::Duplicate);
        }
        kept.insert(key, (secret.clone(), invitation.clone()));
        Ok(())
    }

    async fn invitation_by_secret(
        &mut self,
        secret: &TokenHash,
    ) -> StoreResult<Option<InProject<Invitation>>> {
        let mut all = self.work.invitations.iter();
        let found = all.find(|(_, (of, _))| of == secret);
        Ok(found.map(|((project, _), (_, invitation))| InProject {
            project: *project,
            record: invitation.clone(),
        }))
    }

    async fn invitation(
        &mut self,
        project: ProjectId,
        id: InvitationId,
    ) -> StoreResult<Option<Invitation>> {
        let kept = self.work.invitations.get(&(project, id));
        Ok(kept.map(|(_, invitation)| invitation.clone()))
    }

    async fn invitations(&mut self, project: ProjectId) -> StoreResult<Vec<Invitation>> {
        let mut invitations: Vec<Invitation> = self.invitations_of(project).cloned().collect();
        invitations.sort_by_key(|invitation| (invitation.made_at, invitation.id));
        invitations.reverse();
        Ok(invitations)
    }

    async fn end_invitation(
        &mut self,
        project: ProjectId,
        id: InvitationId,
        end: &InvitationEnd,
    ) -> StoreResult<()> {
        if let Some((_, invitation)) = self.work.invitations.get_mut(&(project, id))
            && invitation.end.is_none()
        {
            close(invitation, *end);
        }
        Ok(())
    }

    async fn withdraw_invitations_of(
        &mut self,
        project: ProjectId,
        member: MemberId,
        at: OffsetDateTime,
    ) -> StoreResult<u64> {
        let mut withdrawn = 0;
        for ((of, _), (_, invitation)) in &mut self.work.invitations {
            if *of == project && invitation.by == member && invitation.is_open(at) {
                close(invitation, InvitationEnd::Withdrawn { at });
                withdrawn += 1;
            }
        }
        Ok(withdrawn)
    }

    async fn open_invitations(
        &mut self,
        project: ProjectId,
        now: OffsetDateTime,
    ) -> StoreResult<usize> {
        let all = self.invitations_of(project);
        Ok(all.filter(|invitation| invitation.is_open(now)).count())
    }

    async fn mailed_invitations_since(
        &mut self,
        project: ProjectId,
        since: OffsetDateTime,
    ) -> StoreResult<usize> {
        let sent = (self.invitations_of(project)).filter_map(|kept| kept.mailed.as_ref());
        Ok(sent.filter(|mailed| mailed.at >= since).count())
    }

    async fn clear_old_invitations(
        &mut self,
        project: ProjectId,
        now: OffsetDateTime,
    ) -> StoreResult<u64> {
        let mut removed = 0;
        self.work.invitations.retain(|(of, _), (_, invitation)| {
            if *of != project {
                return true;
            }
            if now >= invitation.expires_at {
                erase_address(invitation);
            }
            let old = now >= invitation.closed_at() + Invitation::KEPT;
            removed += u64::from(old);
            !old
        });
        Ok(removed)
    }
}
