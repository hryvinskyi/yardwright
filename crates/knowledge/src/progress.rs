//! How far the index has come with the notes of each project.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use yw_app::ports::StoreResult;
use yw_app::use_cases::OpenKnowledge;
use yw_domain::ids::{ProjectId, VersionId};
use yw_note_index::Digest;

use crate::sections::rules_of;

/// How far the index has come, for those who ask it. Nothing of it outlives the service: one that has just begun
/// holds every note against the index again.
#[derive(Debug, Default)]
pub(crate) struct Progress {
    projects: Mutex<BTreeMap<ProjectId, Come>>,
}

/// How far the index has come with one project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Come {
    /// By which the notes were worked out.
    pub(crate) rules: Digest,
    pub(crate) reach: Reach,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Each note is being held against the index, and so many are. What was changed since this version may have
    /// been looked at before.
    Comparing { compared: u64, began_at: VersionId },
    /// It has every change up to this version.
    Through(VersionId),
}

impl Progress {
    pub(crate) fn set(&self, project: ProjectId, come: Come) {
        self.locked().insert(project, come);
    }

    pub(crate) fn forget(&self, project: ProjectId) {
        self.locked().remove(&project);
    }

    /// How many notes of the project the index may not have as they are now.
    pub(crate) async fn unseen(&self, open: &mut OpenKnowledge) -> StoreResult<u64> {
        let come = self.locked().get(&open.project()).copied();
        let rules = rules_of(open.settings());
        let Some(come) = come.filter(|come| come.rules == rules) else {
            return open.note_count_after(VersionId(0)).await;
        };
        match come.reach {
            Reach::Comparing { compared, began_at } => {
                let all = open.note_count_after(VersionId(0)).await?;
                let changed = open.note_count_after(began_at).await?;
                Ok(all.min(all.saturating_sub(compared) + changed))
            }
            Reach::Through(version) => open.note_count_after(version).await,
        }
    }

    fn locked(&self) -> MutexGuard<'_, BTreeMap<ProjectId, Come>> {
        self.projects.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
