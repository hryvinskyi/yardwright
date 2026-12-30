//! What is lost with a project.

use std::sync::Arc;

use yw_domain::run::OpenRun;

use crate::authority::AdminAuthority;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, Store};
use crate::records::MemberRecord;
use crate::use_cases::run_claim::open_runs;
use crate::work::Work;

/// What goes with a project, in numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtStake {
    /// How many people are in it.
    pub people: usize,
    /// How many work items it has, finished ones included.
    pub items: u64,
    /// How many runs are at work in it.
    pub runs_at_work: usize,
    /// How many writes to the outside tracker were not made yet. None of them is made once the project
    /// is to be deleted.
    pub unsent_writes: u64,
}

/// Tells an admin of a project, or the operator of the service, what goes with it.
pub struct EndingFacts {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
}

impl EndingFacts {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
        }
    }

    /// What goes with the project now.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] unless `by` may administer the project; [`AppError::Store`] when the store
    /// fails.
    pub async fn execute(&self, by: &impl AdminAuthority) -> Result<AtStake, AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_reading_administered(&*self.store, by).await?;
        let project = work.project_id();
        let mut members = work.members(project).await?;
        members.retain(MemberRecord::is_present);
        let mut runs_at_work = 0;
        for member in &members {
            let runs = open_runs(&mut work, member.id).await?;
            let at_work = |open: &&OpenRun| open.run.is_at_work(open.claim.as_ref(), now);
            runs_at_work += runs.iter().filter(at_work).count();
        }
        let writes = work.tracker_action_counts(project).await?;
        let unsent = writes.iter().filter(|(state, _)| !state.is_finished());
        Ok(AtStake {
            people: members.iter().filter(|one| one.role.is_person()).count(),
            items: work.count_items(project).await?,
            runs_at_work,
            unsent_writes: unsent.map(|(_, count)| count).sum(),
        })
    }
}

#[cfg(test)]
#[path = "ending_facts_tests.rs"]
mod tests;
