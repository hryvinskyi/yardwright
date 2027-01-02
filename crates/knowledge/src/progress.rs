//! How far the index has come with the notes of each project.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use yw_app::ports::StoreResult;
use yw_app::use_cases::OpenKnowledge;
use yw_domain::ids::{ProjectId, VersionId};

/// How far the index has come, for those who ask it. Nothing of it outlives the service: one that has just begun
/// holds every note against the index again.
#[derive(Debug, Default)]
pub(crate) struct Progress {
    projects: Mutex<BTreeMap<ProjectId, Come>>,
}

/// How far the index has come with one project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Come {
    /// Each note is being held against it, and so many are.
    Comparing { compared: u64 },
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
        match come {
            None => open.note_count_after(VersionId(0)).await,
            Some(Come::Comparing { compared }) => {
                let all = open.note_count_after(VersionId(0)).await?;
                Ok(all.saturating_sub(compared))
            }
            Some(Come::Through(version)) => open.note_count_after(version).await,
        }
    }

    fn locked(&self) -> MutexGuard<'_, BTreeMap<ProjectId, Come>> {
        self.projects.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
