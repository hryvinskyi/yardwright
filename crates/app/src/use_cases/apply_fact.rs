//! A deployment lifting the holds it meets.

use std::collections::BTreeSet;
use std::sync::Arc;

use time::OffsetDateTime;

use yw_domain::commit::CommitSha;
use yw_domain::event::EventKind;
use yw_domain::ids::{HoldId, ItemId, ProjectId};
use yw_domain::item::{DeploymentContents, Environment, Fact};
use yw_domain::repo::RepoId;

use crate::dependencies::Dependencies;
use crate::error::AppError;
use crate::ports::{Clock, EventNotifier, Store};
use crate::work::Work;

/// A deployment, with what it carries worked out before it is applied: whoever reads the
/// repository's history answers which commits the deployed one contains and which items' merged
/// work it carries. Nothing is asked of the repository while holds are lifted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeploymentFact {
    /// The repository deployed.
    pub repo: RepoId,
    /// Where it was deployed.
    pub environment: Environment,
    /// The commit deployed.
    pub commit: CommitSha,
    /// The commits, of those holds wait for, that the deployed commit contains.
    pub contains: BTreeSet<CommitSha>,
    /// The items whose merged work the deployment carries.
    pub reached: BTreeSet<ItemId>,
}

impl DeploymentContents for DeploymentFact {
    fn contains(&self, commit: &CommitSha) -> bool {
        self.contains.contains(commit)
    }

    fn reached(&self, item: ItemId) -> bool {
        self.reached.contains(&item)
    }
}

/// The holds a deployment lifted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FactApplied {
    /// Each hold lifted, with its item, in item order.
    pub lifted: Vec<(ItemId, HoldId)>,
}

/// Lifts, in one project, every hold a deployment meets: a commit waited for that the deployment
/// contains, or another item's work deployed to the environment waited for. A hold that needs a
/// person is met by no deployment.
pub struct ApplyFact {
    store: Arc<dyn Store>,
    clock: Arc<dyn Clock>,
    notifier: Arc<dyn EventNotifier>,
}

impl ApplyFact {
    /// Builds the use case.
    pub fn new(deps: &Dependencies) -> Self {
        Self {
            store: deps.store.clone(),
            clock: deps.clock.clone(),
            notifier: deps.notifier.clone(),
        }
    }

    /// Applies the deployment.
    ///
    /// # Errors
    /// [`AppError::Store`] when the store fails.
    pub async fn execute(
        &self,
        project: ProjectId,
        deployment: DeploymentFact,
    ) -> Result<FactApplied, AppError> {
        let now = self.clock.now();
        let mut work = Work::begin_unattended(&*self.store, project).await?;
        let applied = lift_by_deployment(&mut work, project, &deployment, now).await?;
        work.commit(&*self.notifier).await?;
        Ok(applied)
    }
}

/// Lifts, in `work`, every hold of `project` that `deployment` meets, at `now`.
///
/// # Errors
/// [`AppError::Store`] when the store fails.
pub(crate) async fn lift_by_deployment(
    work: &mut Work,
    project: ProjectId,
    deployment: &DeploymentFact,
    now: OffsetDateTime,
) -> Result<FactApplied, AppError> {
    let mut applied = FactApplied::default();
    for id in work.held_items(project).await? {
        let mut item = work.aggregate(id).await?;
        let events = item.apply_fact(&Fact::Deployed {
            repo: deployment.repo.clone(),
            environment: deployment.environment.clone(),
            commit: deployment.commit.clone(),
            contents: deployment,
        });
        applied.lifted.extend(events.iter().filter_map(|event| {
            let EventKind::HoldLifted(lifted) = event else {
                return None;
            };
            Some((lifted.item, lifted.hold))
        }));
        if !events.is_empty() {
            work.save_item(&item, now, events).await?;
        }
    }
    Ok(applied)
}
