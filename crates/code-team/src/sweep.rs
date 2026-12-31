//! Letting go of what nobody needs any more.

use std::collections::BTreeMap;

use time::Duration;

use yw_code_model::publication::{Moment, Retention, ShelfRetention, Swept};

use crate::blocking::{Lane, done};
use crate::dependencies::Dependencies;
use crate::error::CodeError;
use crate::project::ProjectView;

/// How long a branch is kept that nobody publishes to and no live claim records.
pub const BRANCH_KEPT: Duration = Duration::days(30);

/// Cleans the archive.
pub struct SweepSnapshots {
    deps: Dependencies,
}

impl SweepSnapshots {
    /// Builds the use case from its ports.
    pub fn new(deps: &Dependencies) -> Self {
        Self { deps: deps.clone() }
    }

    /// Lets go of what the settings of no project keep. A project that another server serves now keeps
    /// what it has here.
    ///
    /// # Errors
    /// [`CodeError`] when the records of a project cannot be read, and nothing is let go then, or when
    /// the archive cannot be written.
    pub async fn execute(&self) -> Result<Swept, CodeError> {
        // Read before the projects are: the archive spares a shelf that is not among them when it was
        // used at this moment or later, as that of a project which appears meanwhile.
        let at = self.deps.clock.now();
        let mut tx = self.deps.store.read().await?;
        let mut shelves = BTreeMap::new();
        for project in tx.project_ids().await? {
            let view = ProjectView::read(&mut *tx, &self.deps.hot_rules, project, at).await?;
            let Some(view) = view else {
                continue;
            };
            for spec in view.settings.repos() {
                if let Some(shelf) = view.shelf_of(&spec.id) {
                    let kept = ShelfRetention {
                        generations: spec.code.keep,
                        main: view.default_branch(&spec.id)?.name.to_string(),
                        branches: view.live_branches(&spec.id),
                    };
                    shelves.insert(shelf, kept);
                }
            }
        }
        drop(tx);
        let policy = Retention {
            shelves,
            branch_seconds: BRANCH_KEPT.unsigned_abs().as_secs(),
        };
        let now = Moment(at.unix_timestamp());
        let archive = self.deps.archive.clone();
        let sweep = move || Ok(archive.sweep(&policy, now)?);
        done(&*self.deps.blocking, Lane::Sweep, sweep).await
    }
}
