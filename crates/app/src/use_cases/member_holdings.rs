//! What a member holds in a project, which goes with them.

use std::sync::Arc;

use yw_domain::handle::Handle;
use yw_domain::invitation::Invitation;
use yw_domain::run::OpenRun;
use yw_domain::slot::SlotName;

use crate::authority::AdminAuthority;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, Store};
use crate::use_cases::lookups::present_member_by_handle;
use crate::use_cases::run_claim::open_runs;
use crate::work::Work;

/// What the removal of a member releases, stops and deletes. What only the member themself reads is
/// counted, never named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holdings {
    /// How many work items they hold.
    pub items: usize,
    /// The slots they hold.
    pub slots: Vec<SlotName>,
    /// How many worktrees of their pools are taken.
    pub worktrees: usize,
    /// How many of their runs are at work.
    pub runs_at_work: usize,
    /// How many texts they saved.
    pub saved_texts: usize,
    /// How many of their invitations are open.
    pub invitations: usize,
}

/// Tells an admin of the project, or the operator of the service, what a member holds.
pub struct MemberHoldings {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
}

impl MemberHoldings {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
        }
    }

    /// What the member of this handle holds now.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless `by` may administer the project; [`AppError::NotFound`] when the
    /// project has no such member, or removed them; [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        by: &impl AdminAuthority,
        member: &Handle,
    ) -> Result<Holdings, AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_reading_administered(&*self.store, by).await?;
        let project = work.project_id();
        let member = present_member_by_handle(&mut work, member).await?.id;
        let claims = work.claims(project).await?;
        let board = work.slot_board(project).await?;
        let held = board.holds.into_iter().filter(|hold| hold.member == member);
        let pools = work.worktree_pools(project).await?;
        let theirs = pools.iter().filter(|pool| pool.key().member == member);
        let runs = open_runs(&mut work, member).await?;
        let at_work = |open: &&OpenRun| open.run.is_at_work(open.claim.as_ref(), now);
        let invitations = work.invitations(project).await?;
        let open = |one: &&Invitation| one.by == member && one.is_open(now);
        Ok(Holdings {
            items: claims.iter().filter(|claim| claim.member == member).count(),
            slots: held.map(|hold| hold.slot).collect(),
            worktrees: theirs.map(|pool| pool.holds().len()).sum(),
            runs_at_work: runs.iter().filter(at_work).count(),
            saved_texts: work.saved_texts(project, member).await?.len(),
            invitations: invitations.iter().filter(open).count(),
        })
    }
}

#[cfg(test)]
#[path = "member_holdings_tests.rs"]
mod tests;
