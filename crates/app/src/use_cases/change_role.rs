//! Changing the role of a person in a project.

use std::sync::Arc;

use yw_domain::event::{EventKind, MemberRoleChanged};
use yw_domain::handle::Handle;
use yw_domain::ids::MemberId;
use yw_domain::member::{PersonRole, Role, RoleChange, decide_role};

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::{AppError, MembershipRefused};
use crate::ports::{Clock, EventNotifier, Store};
use crate::records::MemberRecord;
use crate::use_cases::lookups::present_member_by_handle;
use crate::work::Work;

/// How many admins the transaction's project has beside this member.
pub(crate) async fn other_admins(work: &mut Work, member: MemberId) -> Result<usize, AppError> {
    let project = work.project_id();
    let members = work.members(project).await?;
    let is_another =
        |one: &&MemberRecord| one.id != member && one.is_present() && one.role.is_admin();
    Ok(members.iter().filter(is_another).count())
}

/// Whose role changes, and to what.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeRoleInput {
    /// The person.
    pub member: Handle,
    /// The role whoever asks saw them have.
    pub was: Role,
    /// The role they are to have.
    pub to: PersonRole,
}

/// A person whose role is what was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedRole {
    /// The member, as they are now.
    pub member: MemberRecord,
    /// How many of their open invitations were withdrawn, because only an admin invites.
    pub invitations_withdrawn: u64,
}

/// Makes a member an admin or an admin a member, for an admin of the project, themself included. The
/// project keeps an admin. Whoever is no admin any more keeps their token and their browser sessions, and
/// their open invitations are withdrawn (`member_role_changed`).
pub struct ChangeRole {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl ChangeRole {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Changes the role; the one they have already changes nothing.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless `by` is an admin; [`AppError::NotFound`] when the project has no
    /// such member, or removed them; [`AppError::Membership`] for an integration, for a role that
    /// changed since it was seen, and for the only admin; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        by: &Actor,
        input: ChangeRoleInput,
    ) -> Result<ChangedRole, AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_administering(&*self.store, by).await?;
        let project = work.project_id();
        let member = present_member_by_handle(&mut work, &input.member).await?;
        let others = other_admins(&mut work, member.id).await?;
        let change = decide_role(member.role, input.was, input.to, others)
            .map_err(MembershipRefused::from)?;
        let Some(RoleChange { from, to }) = change else {
            return Ok(ChangedRole {
                member,
                invitations_withdrawn: 0,
            });
        };
        work.set_member_role(project, member.id, to).await?;
        let invitations_withdrawn = match to {
            PersonRole::Admin => 0,
            PersonRole::Member => {
                work.withdraw_invitations_of(project, member.id, now)
                    .await?
            }
        };
        let changed = MemberRoleChanged {
            member: member.id,
            from,
            to,
            by: by.member,
        };
        work.record(now, EventKind::MemberRoleChanged(changed))
            .await?;
        work.commit(&*self.notifier).await?;
        Ok(ChangedRole {
            member: MemberRecord {
                role: to.into(),
                ..member
            },
            invitations_withdrawn,
        })
    }
}

#[cfg(test)]
#[path = "change_role_tests.rs"]
mod tests;
