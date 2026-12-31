//! How far members are on the way to their first run.

use std::collections::BTreeSet;
use std::sync::Arc;

use yw_domain::first_steps::{FirstStep, Unready};
use yw_domain::session::HostName;

use crate::actor::Actor;
use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, Store};
use crate::work::Work;

/// How far a member is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WayToFirstRun {
    /// The steps they took.
    pub taken: BTreeSet<FirstStep>,
    /// A machine of theirs that listens now with no agent ready there, and why; `None` when none
    /// does, and once an agent was ready.
    pub unready: Option<(HostName, Unready)>,
}

impl WayToFirstRun {
    /// Whether the way is not at its end yet: a run with a pull request, whichever steps led there.
    pub fn goes_on(&self) -> bool {
        !self.taken.contains(&FirstStep::PullRequest)
    }
}

/// Follows the members on the way to their first run.
pub struct FirstSteps {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
}

impl FirstSteps {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
        }
    }

    /// How far the caller is.
    ///
    /// # Errors
    /// [`AppError::Forbidden`] for an integration; [`AppError::Unauthorized`] when the caller is no
    /// longer a member; [`AppError::Store`] when the store fails.
    pub async fn read(&self, actor: &Actor) -> Result<WayToFirstRun, AppError> {
        actor.require_person()?;
        let now = self.clock.now();
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let taken = work.first_steps(actor.project, actor.member).await?;
        let unready = if taken.contains(&FirstStep::AgentReady) {
            None
        } else {
            let listeners = work.run_listeners_of(actor.project, actor.member).await?;
            let mut listening = listeners.into_iter().filter(|one| one.is_listening(now));
            listening.find_map(|one| Unready::of(&one).map(|why| (one.machine.host, why)))
        };
        Ok(WayToFirstRun { taken, unready })
    }

    /// Notes that a client of the caller signed in. An integration has no first run, so nothing is
    /// noted of it, nor in a project that takes no changes.
    ///
    /// # Errors
    /// [`AppError::Unauthorized`] when the caller is no longer a member; [`AppError::Store`] when the
    /// store fails.
    pub async fn client_signed_in(&self, actor: &Actor) -> Result<(), AppError> {
        if !actor.role.is_person() {
            return Ok(());
        }
        let (project, member) = (actor.project, actor.member);
        let steps = BTreeSet::from([FirstStep::SignedIn]);
        let mut work = Work::begin_reading_for(&*self.store, actor).await?;
        let taken = work.first_steps(project, member).await?;
        if taken.is_superset(&steps) || !work.takes_changes().await? {
            return Ok(());
        }
        drop(work);
        let mut work = Work::begin_for(&*self.store, actor).await?;
        work.save_first_steps(project, member, &steps).await?;
        work.commit_reading_quietly().await
    }
}

#[cfg(test)]
#[path = "first_steps_tests.rs"]
mod tests;
