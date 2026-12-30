//! Checking what was sent, piece by piece, and publishing what is found whole.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};
use time::Duration;

use yw_app::Actor;
use yw_code_model::digest::Digest;
use yw_code_model::publication::{
    ArchiveError, Checked, Faults, Moment, Pointer, Publication, PublicationId, PublicationState,
    Published, Refusal, StateRefused,
};
use yw_domain::ids::ProjectId;
use yw_domain::repo::RepoId;

use crate::blocking::{Lane, done};
use crate::budget::Deadline;
use crate::dependencies::Dependencies;
use crate::error::CodeError;
use crate::project::{ProjectView, member_of};
use crate::publishing::Step;

/// How long one piece of a check takes. It ends well before the time of a request does.
const PIECE: Duration = Duration::seconds(2);

/// Where the publication of a snapshot stands after one more piece of work on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PublishState {
    /// It is being checked. Asking again goes on with the check, or tells what it came to.
    Checking,
    /// It is published.
    Published {
        /// The number it got among the generations of its target.
        generation: u64,
        /// Where the target stands now.
        pointer: Pointer,
        /// Whether the same snapshot was published as this target before.
        was_there: bool,
    },
    /// It was turned down for good.
    Refused {
        /// Why.
        reason: Refusal,
        /// What is missing or does not hold.
        faults: Faults,
    },
}

/// The publications that a piece of work is under way for.
#[derive(Debug, Clone, Default)]
pub(crate) struct Checks(Arc<Mutex<BTreeSet<PublicationId>>>);

/// The word that a piece of work is under way, for as long as it lives.
struct UnderWay {
    checks: Checks,
    id: PublicationId,
}

impl Checks {
    /// Begins a piece of work for a publication; none while another one is under way.
    fn begin(&self, id: &PublicationId) -> Option<UnderWay> {
        let mut under_way = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        under_way.insert(id.clone()).then(|| UnderWay {
            checks: self.clone(),
            id: id.clone(),
        })
    }
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        let under_way = self.checks.0.lock();
        let mut under_way = under_way.unwrap_or_else(PoisonError::into_inner);
        under_way.remove(&self.id);
    }
}

/// Has a snapshot checked and publishes it. A check that takes long is done in pieces, one with each
/// request.
pub struct Publish {
    deps: Dependencies,
}

impl Publish {
    /// Builds the use case from its ports.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// Does the next piece of the check, or publishes. It can be asked again at any time.
    ///
    /// # Errors
    /// [`CodeError`] when the caller may not publish the target now, there is no such publication of
    /// theirs, or it was given up; [`ArchiveError::Moved`] when the target was published again
    /// meanwhile.
    pub async fn execute(
        &self,
        actor: &Actor,
        repo: &RepoId,
        publication: Digest,
    ) -> Result<PublishState, CodeError> {
        let step = Step::begin(&self.deps, actor, repo).await?;
        let now = step.now;
        let blocking = &*self.deps.blocking;
        let found = done(blocking, Lane::Read, move || step.find(publication)).await?;
        match found.state {
            PublicationState::Receiving | PublicationState::Checking => {
                let state = piece(&self.deps, &found.id, now).await?;
                Ok(state.unwrap_or(PublishState::Checking))
            }
            // The archive tells where the target stands.
            PublicationState::Published { .. }
            | PublicationState::Refused {
                reason: Refusal::Moved,
            } => {
                let archive = self.deps.archive.clone();
                let publish = move || Ok(archive.publish(&found.id, now)?.into());
                done(blocking, Lane::Write, publish).await
            }
            PublicationState::Refused { reason } => Ok(PublishState::Refused {
                reason,
                faults: found.faults,
            }),
            PublicationState::Abandoned | PublicationState::Other => {
                Err(ArchiveError::State(StateRefused::Ended).into())
            }
        }
    }
}

/// Does a piece of work for an open publication; none while another one is under way.
async fn piece(
    deps: &Dependencies,
    id: &PublicationId,
    now: Moment,
) -> Result<Option<PublishState>, CodeError> {
    let Some(under_way) = deps.checks.begin(id) else {
        return Ok(None);
    };
    let (archive, clock) = (deps.archive.clone(), deps.clock.clone());
    let work = move || {
        let id = &under_way.id;
        let checked = archive.check(id, &Deadline::after(clock, PIECE))?;
        Ok(Some(match checked {
            Checked::Whole => archive.publish(id, now)?.into(),
            Checked::Stopped(_) => PublishState::Checking,
            Checked::Refused { reason, faults } => PublishState::Refused { reason, faults },
        }))
    };
    done(&*deps.blocking, Lane::Write, work).await
}

impl From<Published> for PublishState {
    fn from(published: Published) -> Self {
        Self::Published {
            generation: published.generation,
            pointer: published.pointer,
            was_there: published.was_there,
        }
    }
}

/// Goes on with the checks that nobody asks for any more, as after the server was started again.
pub struct ResumeChecks {
    deps: Dependencies,
}

impl ResumeChecks {
    /// Builds the use case from its ports.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// Does one piece for each publication that is being checked and whose publisher still has the
    /// right to publish it. Answers how many are not done yet.
    ///
    /// # Errors
    /// [`CodeError`] of the first project or publication that failed, after all the others had their
    /// turn.
    pub async fn execute(&self) -> Result<usize, CodeError> {
        let projects = self.deps.store.read().await?.live_project_ids().await?;
        let (mut left, mut failed) = (0, None);
        for project in projects {
            match self.resume(project).await {
                Ok(open) => left += open,
                Err(error) => failed = failed.or(Some(error)),
            }
        }
        failed.map_or(Ok(left), Err)
    }

    async fn resume(&self, project: ProjectId) -> Result<usize, CodeError> {
        let view = ProjectView::now(&self.deps, project).await?;
        let now = view.moment();
        let deps = self.deps.clone();
        let open = move || checking(&deps, &view);
        let open = done(&*self.deps.blocking, Lane::Read, open).await?;
        let (mut left, mut failed) = (0, None);
        for publication in open {
            match piece(&self.deps, &publication.id, now).await {
                Ok(None | Some(PublishState::Checking)) => left += 1,
                Ok(Some(PublishState::Published { .. } | PublishState::Refused { .. })) => {}
                // Another publication was faster, which ends this one.
                Err(CodeError::Archive(ArchiveError::Moved { .. })) => {}
                Err(error) => failed = failed.or(Some(error)),
            }
        }
        failed.map_or(Ok(left), Err)
    }
}

/// The publications of a project that are being checked, without those whose publisher lost the right.
fn checking(deps: &Dependencies, view: &ProjectView) -> Result<Vec<Publication>, CodeError> {
    let mut open = Vec::new();
    for spec in view.settings.repos() {
        let Some(shelf) = view.shelf_of(&spec.id) else {
            continue;
        };
        for publication in deps.archive.publications(&shelf)? {
            let publisher = member_of(&publication.by);
            let access = publisher.and_then(|member| view.access(member).ok());
            let may = access.is_some_and(|access| access.publishes(&spec.id, &publication.target));
            if may && publication.state == PublicationState::Checking {
                open.push(publication);
            }
        }
    }
    Ok(open)
}
